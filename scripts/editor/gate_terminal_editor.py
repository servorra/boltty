#!/usr/bin/env python3
"""The editor in a terminal (`boltty-cli edit`) keeps the user's files: gate for what it writes, and what it must not.

Usage: gate_terminal_editor.py [--cli PATH | --app PATH] [--only TE1,TE2,...] [--fault TEn|NAME] [--keep]

--app takes the window's path and uses the boltty-cli beside it. Every check runs the real program on an 80x24
pseudoterminal, with files, HOME and configuration of its own; no display and no session server are used.

Expected results, from docs/design-m9.md, docs/cli.md ("edit") and docs/shortcuts.md ("Text-mode editor"):
  TE1  save-and-review   scripts/gate-m9.py passes: undo, one hunk accepted, one rejected, saved to exact bytes.
  TE2  changed-outside   Another program writes the file while it is open with an edit. Ctrl+S writes nothing: the
                         file holds the other program's bytes, the last row says so, the edit is still on screen, and
                         Ctrl+Q asks.
  TE3  quit-asks         With an unsaved edit Ctrl+Q asks "Discard unsaved edits and quit? y/N". n keeps the editor
                         and the edit; y ends it with exit 0 and the file as it was.
  TE4  ctrl-c-asks       The same with Ctrl+C.
  TE5  ended-by-signal   SIGTERM with an unsaved edit: the file as it was, exit not 0, "unsaved edits were not
                         written", and the terminal's settings, screen and cursor given back.
  TE6  link-and-rights   A file of mode 0640 opened through a symbolic link: the link stays a link, its target has the
                         new text and mode 0640.
  TE7  save-refused      In a folder that cannot be written Ctrl+S changes nothing and says why; the edit stays. Once
                         the folder can be written again, Ctrl+S saves it.
  TE11 refused-changed   As TE7, but another program writes the file before the second Ctrl+S: that writes nothing, the
                         file holds the other program's bytes and the edit stays.
  TE12 folder-unsynced   In a folder that can be written but not read, the new file is put in place and only the folder
                         cannot be synced: Ctrl+S says saved and the file holds the edit, and so does the next one.
  TE8  line-ends         "one\\r\\ntwo", without a last line end, gets X typed and Enter pressed at its start: exactly
                         "X\\r\\none\\r\\ntwo".
  TE9  not-text          A file that is not UTF-8 and a file with a NUL are refused with exit 1, unchanged.
  TE10 pasted-lines      Three lines pasted (bracketed paste, line ends sent as the carriage returns terminals send)
                         are three lines in the file, ended as the file's own lines are.
After every check the file's folder holds nothing but the check's own files.

--fault TEn alters what check n reads after the run, as an editor without that care would have left it; the check must
then fail. It proves the comparison, not the program. --fault NAME runs a program built with control-faults with a
planted fault (BOLTTY_EDIT_FAULT) on the checks it must fail: save-error-latches TE7 and TE12, paste-keeps-cr TE10.

Prints "PASS id name" or "FAIL id name: why" per check, then "gate-terminal-editor: PASS" (exit 0) or FAIL (exit 1).
"""

import argparse
import fcntl
import os
import pty
import re
import select
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import termios
import time
from collections.abc import Callable
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
ROWS, COLUMNS = 24, 80
WAIT_S = 10.0
QUESTION = "Discard unsaved edits and quit? y/N"
CTRL_C, CTRL_Q, CTRL_S = b"\x03", b"\x11", b"\x13"
PROGRAM_FAULTS = {"save-error-latches": ["TE7", "TE12"], "paste-keeps-cr": ["TE10"]}


class Wrong(Exception):
    """A result other than the expected one."""


def expect(what: str, expected: object, observed: object) -> None:
    if expected != observed:
        raise Wrong(f"{what}: expected {expected!r}, observed {observed!r}")


class Editor:
    """`boltty-cli edit` on a pseudoterminal, with the screen it has drawn."""

    TOKEN = re.compile(rb"\x1b\[([?0-9;]*)([A-Za-z])|\x1b[^\[]|[\x00-\x1a\x1c-\x1f]|[^\x00-\x1f\x1b]+")

    def __init__(self, cli: Path, home: Path, fault: str | None, *args: str) -> None:
        self.master, self.slave = pty.openpty()
        fcntl.ioctl(self.slave, termios.TIOCSWINSZ, struct.pack("HHHH", ROWS, COLUMNS, 0, 0))
        self.settings = termios.tcgetattr(self.slave)
        env = {"PATH": "/usr/bin:/bin", "HOME": str(home), "TERM": "xterm-256color", "LANG": "C.UTF-8"}
        if fault in PROGRAM_FAULTS:
            env["BOLTTY_EDIT_FAULT"] = fault
        self.proc = subprocess.Popen(
            [str(cli), "edit", *args],
            stdin=self.slave,
            stdout=self.slave,
            stderr=self.slave,
            env=env,
            start_new_session=True,
        )
        self.output = bytearray()

    def pump(self, seconds: float = 0.05) -> None:
        if select.select([self.master], [], [], seconds)[0]:
            self.output += os.read(self.master, 65536)

    def screen(self) -> list[str]:
        """The rows as drawn: the editor only places the cursor, sets colours, clears and prints."""
        rows = [[" "] * COLUMNS for _ in range(ROWS)]
        row = column = 0
        for token in self.TOKEN.finditer(bytes(self.output)):
            if token[2] == b"H":
                place = [int(n or 1) for n in (token[1] or b"1;1").split(b";")]
                row, column = place[0] - 1, place[-1] - 1
            elif token[2] == b"J":
                rows = [[" "] * COLUMNS for _ in range(ROWS)]
            elif token[2] is None and token[0][0] >= 0x20:
                for char in token[0].decode("utf-8", "replace"):
                    if row < ROWS and column < COLUMNS:
                        rows[row][column] = char
                    column += 1
        return ["".join(cells).rstrip() for cells in rows]

    def until(self, what: str, true: Callable[[], bool]) -> None:
        end = time.monotonic() + WAIT_S
        while not true():
            if time.monotonic() > end:
                raise Wrong(f"no {what} in {WAIT_S:.0f} s; last row {self.screen()[-1]!r}")
            self.pump()

    def shows(self, text: str) -> None:
        self.until(f"{text!r} on the screen", lambda: any(text in row for row in self.screen()))

    def says(self, *words: str) -> None:
        self.until(f"last row with one of {words}", lambda: any(word in self.screen()[-1] for word in words))

    def ready(self) -> "Editor":
        self.says("F1 help")
        return self

    def send(self, keys: bytes) -> None:
        os.write(self.master, keys)

    def ended(self) -> int:
        self.until("end of the editor", lambda: self.proc.poll() is not None)
        self.pump(0.2)
        return self.proc.returncode

    def close(self) -> None:
        if self.proc.poll() is None:
            self.proc.kill()
        self.proc.wait()
        os.close(self.master)
        os.close(self.slave)


class Gate:
    def __init__(self, cli: Path, work: Path, fault: str | None) -> None:
        self.cli, self.work, self.fault = cli, work, fault
        self.home = work / "home"
        self.home.mkdir()
        self.editors: list[Editor] = []

    def folder(self, name: str) -> Path:
        path = self.work / name
        path.mkdir()
        return path

    def edit(self, *args: str) -> Editor:
        self.editors.append(Editor(self.cli, self.home, self.fault, *args))
        return self.editors[-1]

    def read(self, check: str, path: Path, spoiled: bytes) -> bytes:
        """The file's bytes, or under this check's fault what a careless editor would have left."""
        return spoiled if self.fault == check else path.read_bytes()

    def alone(self, folder: Path, *names: str) -> None:
        expect("files in the folder", sorted(names), sorted(p.name for p in folder.iterdir()))

    def te1(self) -> None:
        env = {"PATH": "/usr/bin:/bin", "HOME": str(self.home), "LANG": "C.UTF-8", "BOLTTY_GATE_TMP": str(self.work)}
        if self.fault == "TE1":
            env["BOLTTY_GATE_FAULT"] = "tui"
        command = [sys.executable, "-B", str(REPO / "scripts/gate-m9.py"), str(self.cli)]
        run = subprocess.run(command, env=env, capture_output=True, text=True, timeout=60, check=False)
        expect("gate-m9.py's exit and words", (0, ""), (run.returncode, run.stderr.strip()))

    def te2(self) -> None:
        folder = self.folder("te2")
        path = folder / "notes.txt"
        path.write_bytes(b"alpha\nbravo\n")
        editor = self.edit(str(path)).ready()
        editor.send(b"X")
        editor.shows("Xalpha")
        path.write_bytes(b"ALPHA\nbravo\n")
        editor.send(CTRL_S)
        editor.says("conflict", "changed")
        expect("the other program's text", b"ALPHA\nbravo\n", self.read("TE2", path, b"Xalpha\nbravo\n"))
        editor.shows("Xalpha")
        editor.send(CTRL_Q)
        editor.says(QUESTION)
        self.alone(folder, "notes.txt")

    def asks(self, check: str, key: bytes) -> None:
        folder = self.folder(check.lower())
        path = folder / "notes.txt"
        path.write_bytes(b"alpha\n")
        editor = self.edit(str(path)).ready()
        editor.send(b"X")
        editor.shows("Xalpha")
        editor.send(key)
        editor.says(QUESTION)
        editor.send(b"n")
        editor.says("quit cancelled")
        editor.shows("Xalpha")
        editor.send(key)
        editor.says(QUESTION)
        editor.send(b"y")
        expect("exit", 0, editor.ended())
        expect("the file", b"alpha\n", self.read(check, path, b"Xalpha\n"))
        self.alone(folder, "notes.txt")

    def te3(self) -> None:
        self.asks("TE3", CTRL_Q)

    def te4(self) -> None:
        self.asks("TE4", CTRL_C)

    def te5(self) -> None:
        folder = self.folder("te5")
        path = folder / "notes.txt"
        path.write_bytes(b"alpha\n")
        editor = self.edit(str(path)).ready()
        editor.send(b"X")
        editor.shows("Xalpha")
        editor.proc.send_signal(signal.SIGTERM)
        expect("exit is 0", False, editor.ended() == 0)
        expect("the file", b"alpha\n", self.read("TE5", path, b""))
        expect("its last words", True, b"unsaved edits were not written" in editor.output)
        expect("terminal settings given back", True, termios.tcgetattr(editor.slave) == editor.settings)
        for what, code in (("screen", b"\x1b[?1049l"), ("cursor", b"\x1b[?25h"), ("paste mode", b"\x1b[?2004l")):
            expect(f"{what} given back", True, code in editor.output)
        self.alone(folder, "notes.txt")

    def te6(self) -> None:
        folder = self.folder("te6")
        path, link = folder / "real.txt", folder / "link.txt"
        path.write_bytes(b"alpha\n")
        path.chmod(0o640)
        link.symlink_to("real.txt")
        editor = self.edit(str(link)).ready()
        editor.send(b"X" + CTRL_S)
        editor.says("saved")
        if self.fault == "TE6":
            link.unlink()
            link.write_bytes(b"Xalpha\n")
        expect("the link", True, link.is_symlink())
        expect("the target", b"Xalpha\n", path.read_bytes())
        expect("its mode", "0o640", oct(path.stat().st_mode & 0o7777))
        self.alone(folder, "link.txt", "real.txt")

    def te7(self) -> None:
        folder = self.folder("te7")
        path = folder / "notes.txt"
        path.write_bytes(b"alpha\n")
        editor = self.edit(str(path)).ready()
        folder.chmod(0o500)
        try:
            editor.send(b"X" + CTRL_S)
            editor.says("denied")
            expect("the file", b"alpha\n", self.read("TE7", path, b""))
            editor.shows("Xalpha")
        finally:
            folder.chmod(0o700)
        editor.send(CTRL_S)
        editor.says("saved")
        expect("the file after the second save", b"Xalpha\n", path.read_bytes())
        self.alone(folder, "notes.txt")

    def te11(self) -> None:
        folder = self.folder("te11")
        path = folder / "notes.txt"
        path.write_bytes(b"alpha\n")
        editor = self.edit(str(path)).ready()
        folder.chmod(0o500)
        try:
            editor.send(b"X" + CTRL_S)
            editor.says("denied")
        finally:
            folder.chmod(0o700)
        path.write_bytes(b"other\n")
        editor.send(CTRL_S)
        editor.says("conflict", "changed")
        expect("the other program's text", b"other\n", self.read("TE11", path, b"Xalpha\n"))
        editor.shows("Xalpha")
        self.alone(folder, "notes.txt")

    def te12(self) -> None:
        folder = self.folder("te12")
        path = folder / "notes.txt"
        path.write_bytes(b"alpha\n")
        editor = self.edit(str(path)).ready()
        folder.chmod(0o300)
        try:
            for typed, line in ((b"X", "Xalpha"), (b"Y", "XYalpha")):
                editor.send(typed)
                editor.shows(line)
                editor.says("modified")
                editor.send(CTRL_S)
                editor.says("saved")
                expect("the file", f"{line}\n".encode(), self.read("TE12", path, b"alpha\n"))
        finally:
            folder.chmod(0o700)
        self.alone(folder, "notes.txt")

    def te8(self) -> None:
        folder = self.folder("te8")
        path = folder / "dos.txt"
        path.write_bytes(b"one\r\ntwo")
        editor = self.edit(str(path)).ready()
        editor.send(b"X\r" + CTRL_S)
        editor.says("saved")
        expect("the file", b"X\r\none\r\ntwo", self.read("TE8", path, b"X\none\ntwo\n"))
        self.alone(folder, "dos.txt")

    def te9(self) -> None:
        folder = self.folder("te9")
        for name, content, words in (
            ("latin.txt", b"caf\xe9\n", b"not valid UTF-8"),
            ("binary.dat", b"a\x00b\n", b"binary"),
        ):
            path = folder / name
            path.write_bytes(content)
            editor = self.edit(str(path))
            expect(f"exit for {name}", 1, editor.ended())
            expect(f"reason for {name}", True, words in editor.output)
            expect(name, content, self.read("TE9", path, content.replace(b"\xe9", b"\xef\xbf\xbd") + b"\n"))
        self.alone(folder, "binary.dat", "latin.txt")

    def te10(self) -> None:
        folder = self.folder("te10")
        for name, end in (("unix.txt", b"\n"), ("dos.txt", b"\r\n")):
            path = folder / name
            path.write_bytes(b"last" + end)
            editor = self.edit(str(path)).ready()
            editor.send(b"\x1b[200~one\rtwo\rthree\r\x1b[201~")
            editor.shows("three")
            editor.send(CTRL_S)
            editor.says("saved")
            wanted = b"".join(line + end for line in (b"one", b"two", b"three", b"last"))
            expect(name, wanted, self.read("TE10", path, b"one\rtwo\rthree\rlast" + end))
        self.alone(folder, "dos.txt", "unix.txt")


CHECKS = {
    "TE1": ("save-and-review", Gate.te1),
    "TE2": ("changed-outside", Gate.te2),
    "TE3": ("quit-asks", Gate.te3),
    "TE4": ("ctrl-c-asks", Gate.te4),
    "TE5": ("ended-by-signal", Gate.te5),
    "TE6": ("link-and-rights", Gate.te6),
    "TE7": ("save-refused", Gate.te7),
    "TE11": ("refused-changed", Gate.te11),
    "TE12": ("folder-unsynced", Gate.te12),
    "TE8": ("line-ends", Gate.te8),
    "TE9": ("not-text", Gate.te9),
    "TE10": ("pasted-lines", Gate.te10),
}


def main() -> int:
    parser = argparse.ArgumentParser(description="Gate for boltty-cli edit; see the text at the top of this file.")
    parser.add_argument("--cli", type=Path)
    parser.add_argument("--app", type=Path)
    parser.add_argument("--only", default="")
    parser.add_argument("--fault", choices=[*CHECKS, *PROGRAM_FAULTS])
    parser.add_argument("--keep", action="store_true")
    args = parser.parse_args()
    cli = args.cli or (args.app.with_name("boltty-cli") if args.app else REPO / "target/release/boltty-cli")
    if not cli.is_file():
        parser.error(f"no program at {cli}")
    chosen = [name for name in args.only.split(",") if name] or PROGRAM_FAULTS.get(args.fault, list(CHECKS))
    if unknown := set(chosen) - set(CHECKS):
        parser.error(f"unknown checks: {', '.join(sorted(unknown))}")
    if os.geteuid() == 0:
        parser.error("TE7 needs a user that is not root")
    work = Path(tempfile.mkdtemp(prefix="terminal-editor-", dir=os.environ.get("BOLTTY_GATE_TMP")))
    gate, failed = Gate(cli.resolve(), work, args.fault), False
    try:
        for name in chosen:
            label, check = CHECKS[name]
            try:
                check(gate)
                print(f"PASS {name} {label}", flush=True)
            except (Wrong, OSError, subprocess.TimeoutExpired) as error:
                failed = True
                print(f"FAIL {name} {label}: {error}", flush=True)
    finally:
        for editor in gate.editors:
            editor.close()
        if args.keep:
            print(f"kept: {work}")
        else:
            shutil.rmtree(work)
    print(f"gate-terminal-editor: {'FAIL' if failed else 'PASS'}")
    return int(failed)


if __name__ == "__main__":
    sys.exit(main())
