#!/usr/bin/env python3
"""Text an input method hands over whole (Chinese, an emoji picker) reaches whatever has the keyboard, once.

Usage: gate_whole_text.py [--app WINDOW] [--fault NAME] [--only WT1,WT2] [--keep]

A window in a private headless sway, with an input method of the gate's own (editor/input_method.py). In each place the
gate types "a", lets the input method compose something, hands over TEXT (accented, Chinese and an emoji outside the
first Unicode plane) and types "b c". The place must then hold exactly "a" + TEXT + "b c": nothing lost, nothing twice,
in this order.

Checks, expected results fixed before the run:
  WT1  fields    Open file (Ctrl+Shift+O), the palette (Ctrl+Shift+P), the find bar (Ctrl+Shift+F) and the help
                 question (Ctrl+Shift+H): the text the field shows, by the control record; the command input under the
                 pane stays empty meanwhile
  WT2  settings  a text field of Settings (an agent's Resume command), entered: the settings file holds it
  WT3  secret    the password question of ssh for a connection: ssh gets exactly it, and no other file of the run, the
                 control record included, holds any three characters of TEXT in a row
  WT4  pane      the command input shows it once, and a program that reads the pane's terminal byte by byte gets it once
  WT5  editor    a file open in the code editor: saved with Ctrl+S, the file on disk holds it once

Planted fault (BOLTTY_CONTROL_FAULT): whole-text-lost fails WT1, WT2 and WT3; the pane and the editor have a way of
their own, so WT4 and WT5 pass with it.

Prints "PASS WTn name" or "FAIL WTn name: why" per check, then "gate-whole-text: PASS" (exit 0) or
"gate-whole-text: FAIL ..." (exit 1).
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
import time
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from gate_window_drag import WaylandDragRig
from windows_kit import Suite, WindowHandle, make_parser, need, until, wait

TEXT = "caf\u00e9\u4e2d\u6587\U0001f44d"
WHOLE = f"a{TEXT}b c"
NAMES = {"WT1": "fields", "WT2": "settings", "WT3": "secret", "WT4": "pane", "WT5": "editor"}
FAULTS = {"whole-text-lost": ("WT1", "WT2", "WT3")}
FIELDS = {"Open file": "o", "the palette": "p", "the find bar": "f", "the help question": "h"}
READER = """import os, sys, tty
log = os.open(sys.argv[1], os.O_WRONLY | os.O_CREAT | os.O_APPEND, 0o600)
tty.setraw(0)
while data := os.read(0, 4096):
    os.write(log, data)
"""


class Rig(WaylandDragRig):
    """One window, a keyboard that stays plugged in and the input method."""

    def __init__(self, suite: Suite, check: str) -> None:
        agent = {"name": "Gate agent", "command": "gate-agent"}
        super().__init__(suite.check_folder(check), suite.app, {"agents": [agent]}, suite.args.fault)
        from input_method import InputMethod, Keyboard

        self.cli = suite.cli
        self.keyboard = Keyboard(self.runtime / self.env["WAYLAND_DISPLAY"])
        self.method = InputMethod(self.runtime / self.env["WAYLAND_DISPLAY"])
        self.window = self.launch("a", 0, 0)
        self.swaymsg(f"[pid={self.window.process.pid}] focus")
        time.sleep(0.5)

    def type(self, text: str) -> None:
        self.keyboard.type(text)
        time.sleep(0.3)

    def press(self, key: str, *held: str) -> None:
        self.keyboard.press(key, *held)
        time.sleep(0.4)

    def whole(self) -> None:
        """Types "a", composes, hands over TEXT and types "b c"."""
        self.type("a")
        self.method.compose("zhong")
        need(self.method.hand_over(TEXT) or self.fault, "no window asks the input method for text")
        time.sleep(0.4)
        self.type("b c")
        time.sleep(0.6)

    def close(self) -> None:
        self.method.close()
        self.keyboard.close()
        super().close()


@contextmanager
def rig_of(suite: Suite, check: str) -> Iterator[Rig]:
    with Rig(suite, check) as rig:
        yield rig


def strings(value: Any) -> Iterator[str]:
    if isinstance(value, str):
        yield value
    elif isinstance(value, dict | list):
        for inner in value.values() if isinstance(value, dict) else value:
            yield from strings(inner)


def field_text(window: WindowHandle, mark: int) -> str | None:
    """What the open field holds, by the record since line `mark`: the newest text from the typed "a" to the typed "c".
    The palette also has the text within a row of its own, which begins otherwise."""
    for line in reversed(window.records()[mark:]):
        for text in strings(line):
            if text.startswith("a") and text.endswith("b c"):
                return text
    return None


def command_input(window: WindowHandle) -> str:
    return str((window.landmark("command-input") or {}).get("text") or "")


def check_fields(suite: Suite) -> None:
    with rig_of(suite, "WT1") as rig:
        wrong = []
        for name, key in FIELDS.items():
            mark = len(rig.window.records())
            rig.press(key, "ctrl", "shift")
            rig.whole()
            wait(lambda mark=mark: field_text(rig.window, mark) == WHOLE, 2)
            shown = field_text(rig.window, mark)
            if shown != WHOLE:
                wrong.append(f"{name} shows {shown!r}")
            rig.press("Escape")
            time.sleep(0.4)
        if command_input(rig.window):
            wrong.append(f"the command input got {command_input(rig.window)!r}")
        need(not wrong, f"want {WHOLE!r}: {'; '.join(wrong)}")


def check_settings(suite: Suite) -> None:
    with rig_of(suite, "WT2") as rig:
        rig.press(",", "ctrl")
        page = until(
            lambda: next((c for c in rig.window.controls("settings") if c.get("label") == "Agents"), None),
            "Settings opens",
            5,
        )
        x, y, width, height = page["box"]
        rig.pointer.move(x + width // 2, y + height // 2)
        rig.pointer.click()
        until(lambda: (rig.window.screen("settings") or {}).get("page") == "Agents", "the Agents page opens", 5)

        def in_field() -> bool:
            now = rig.window.screen("settings") or {}
            here = next((c for c in now.get("controls", []) if c.get("id") == now.get("focus")), {})
            return here.get("kind") == "field" and here.get("group") == "row:agents.0.resume_command"

        for _ in range(80):
            if in_field():
                break
            rig.press("Tab")
        need(in_field(), "Tab never reached the Resume command")
        rig.whole()
        rig.press("Return")

        def saved() -> str | None:
            return json.loads(rig.config_path.read_text(encoding="utf-8"))["agents"][0].get("resume_command")

        wait(lambda: saved() == WHOLE, 3)
        need(saved() == WHOLE, f"the settings file holds {saved()!r}, want {WHOLE!r}")


def check_secret(suite: Suite) -> None:
    with rig_of(suite, "WT3") as rig:
        answer = rig.work / "answer"
        programs = rig.work / "ssh-bin"
        programs.mkdir()
        ssh = programs / "ssh"
        ssh.write_text(f'#!/bin/bash\n"$SSH_ASKPASS" "user@gate password: " > {answer}\nexit 255\n', encoding="utf-8")
        ssh.chmod(0o755)
        record = rig.work / "controls-connect.jsonl"
        env = {**rig.env, "BOLTTY_CONTROL_RECORD": str(record)}
        env["PATH"] = f"{programs}:{Path(suite.app).parent}:/usr/bin:/bin"
        with (rig.work / "connect.err").open("wb") as err:
            client = subprocess.Popen([str(rig.cli), "connect", "gate"], env=env, stdout=err, stderr=err)
        rig.procs.append(client)
        asks = WindowHandle(env, record, client, "", rig.owner)
        until(lambda: any("ssh-dialog" in strings(line) for line in asks.records()), "ssh's question shows", 25)
        time.sleep(1.5)
        rig.whole()
        rig.press("Return")
        wait(answer.exists, 5)
        time.sleep(1)
        got = answer.read_text(encoding="utf-8").rstrip("\n") if answer.exists() else None
        need(got == WHOLE, "ssh got no answer" if got is None else f"ssh got {len(got)} characters, want {len(WHOLE)}")
        pieces = [TEXT[at : at + 3] for at in range(len(TEXT) - 2)]
        forms = [form for piece in pieces for form in (piece.encode(), json.dumps(piece)[1:-1].encode())]
        spread = [
            str(path.relative_to(rig.work))
            for path in rig.work.rglob("*")
            if path.is_file() and path != answer and any(form in path.read_bytes() for form in forms)
        ]
        need(not spread, f"other files hold the secret: {spread}")


def check_pane(suite: Suite) -> None:
    with rig_of(suite, "WT4") as rig:
        rig.whole()
        got = command_input(rig.window)
        need(got == WHOLE, f"the command input shows {got!r}, want {WHOLE!r}")
        rig.keyboard.press("u", "ctrl")
        until(lambda: not command_input(rig.window), "Ctrl+U empties the command input", 3)
        script, log = rig.home / "reader.py", rig.home / "read"
        script.write_text(READER, encoding="utf-8")
        rig.type("python3 reader.py read")
        rig.press("Return")
        until(log.exists, "the program starts", 10)
        time.sleep(1)
        rig.whole()
        read = log.read_bytes().decode(errors="replace")
        need(read == WHOLE, f"the program read {read!r}, want {WHOLE!r}")


def check_editor(suite: Suite) -> None:
    with rig_of(suite, "WT5") as rig:
        file = rig.home / "notes.txt"
        file.write_text("", encoding="utf-8")
        rig.press("o", "ctrl", "shift")
        rig.type("notes.txt")
        time.sleep(0.6)
        rig.press("Return")
        line = until(lambda: rig.window.landmark("editor-text"), "the editor opens the file", 10)
        time.sleep(0.8)
        x, y, width, height = line["box"]
        rig.pointer.move(x + width // 2, y + height // 2)
        rig.pointer.click()
        time.sleep(0.4)
        rig.whole()
        rig.press("s", "ctrl")
        wait(lambda: file.read_text(encoding="utf-8").strip("\n") == WHOLE, 4)
        saved = file.read_text(encoding="utf-8")
        need(saved.strip("\n") == WHOLE, f"the file holds {saved!r}, want {WHOLE!r}")


CHECKS: dict[str, Callable[[Suite], None]] = {
    "WT1": check_fields,
    "WT2": check_settings,
    "WT3": check_secret,
    "WT4": check_pane,
    "WT5": check_editor,
}


def main() -> int:
    args = make_parser("Gate for text an input method hands over whole", tuple(CHECKS)).parse_args()
    if args.fault and args.fault not in FAULTS:
        print(f"FAIL: unknown fault {args.fault!r}; known faults: {', '.join(FAULTS)}", flush=True)
        return 1
    # A short name: ssh makes sockets below a window's runtime folder, whose path may hold 49 bytes for that (WT3).
    if "BOLTTY_WHOLE_TEXT_WORK" not in os.environ:
        os.environ["BOLTTY_WHOLE_TEXT_WORK"] = tempfile.mkdtemp(prefix="wt-")
    suite = Suite("gate-whole-text", "BOLTTY_WHOLE_TEXT_WORK", tuple(CHECKS), NAMES, FAULTS, args)
    for number, check in CHECKS.items():
        suite.run_check(number, lambda check=check: check(suite))
    return suite.finish()


if __name__ == "__main__":
    sys.exit(main())
