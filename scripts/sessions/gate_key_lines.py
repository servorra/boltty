#!/usr/bin/env python3
"""Key lines gate: a private key entered line by line at a prompt leaves no line of it in what the server hands on or keeps.

Usage: gate_key_lines.py --server PROGRAM [--only KL1,KL2] [--jobs N] [--keep]

A shell runs each line as a command and answers with the line in it ("...: command not found"), so the key stands on the
terminal twice: as typed and in the answer. Each check has a private session server (gate_kept_output.Suite) and a bash
into which a made-up key is typed, one line per prompt (BEGIN, 64 letters, a short last line, END), and then
`printf 'kl-%d\n' 42`. None of the places below holds a line of the key; each holds "kl-42", so it was looked at late enough.

  KL1  agent-output   get_output of the shell from its first byte, as an agent reads it
  KL2  log-files      with `log` commands_and_output, every file below the logs folder
  KL3  saved-output   with restore_save_seconds 5, after a clean stop: every file of the restore folder
  KL4  any-file       after KL3's stop: every file below the server's HOME, state and runtime folders but the shell's own
                      .bash_history; the history file is one of them
  KL5  shown-again    after KL3's stop and a new start: the pane's screen and scrollback as the owner reads them
  KL6  fish           KL1 in fish, which colours the line as it is typed. The codes inside the BEGIN line hide it from the
                      masker, but fish also writes each command into the window's title, plain, and that shows it
  KL7  fish-no-title  an open point, not a result to keep: KL6 with an empty fish_title. An agent's get_output holds the
                      key's lines. While that is so it says OPEN and counts as neither passed nor failed; once it is not, it
                      fails, to be given KL6's result

In KL1, KL6 and KL7 the terminal's control sequences are left out before looking, as they may stand between two letters.

There is no planted fault: builds that mask each command's output by itself, up to 2.7.2, fail KL2 and KL4, where the
shell's answers are kept as blocks. The other three read the terminal's stream, which was masked as a whole before.

Prints "PASS KLn name", "FAIL KLn name: why" or "OPEN KLn name: what" per check, then "gate-key-lines: PASS" (exit 0) or "gate-key-lines: FAIL ..."
(exit 1).
"""

from __future__ import annotations

import re
import shutil
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from gate_handover import error_of
from gate_kept_output import Checks, Pane, Suite, run_gate
from gate_restore_agents import Rig
from pane_gate_kit import Expect, need, wait

GATE = "gate-key-lines"
FIRST, LAST = "GATEKEYBODY", "GATEKEYLAST"
KEY_LINES = (
    "-----BEGIN OPENSSH PRIVATE KEY-----",
    (FIRST + "Ab3" * 20)[:64],
    # The plus keeps a shell from taking the line for an assignment, which it would not answer.
    f"{LAST}+123456789abc==",
    "-----END OPENSSH PRIVATE KEY-----",
)
DONE = "kl-42"
CONTROL = re.compile(r"\x1b(?:\[[0-?]*[ -/]*[@-~]|[\]P][^\x07\x1b]*(?:\x07|\x1b\\)|[()][0-9A-Z]|[=>78])")


def agent_output(pane: Pane) -> str:
    """The whole get_output of the pane's shell, as an agent reads it, without the terminal's control sequences."""
    text, offset = "", 0
    while True:
        reply = pane.read(False, offset, 65_536)
        need(error_of(reply) is None, f"get_output as an agent: {error_of(reply)}")
        page = reply["result"]
        text += page["data"]
        offset = page["next_offset"]
        if not page["data"]:
            return CONTROL.sub("", text)


def key_entered(h: Rig) -> Pane:
    """A shell in which the key has been typed line by line, each line answered."""
    assert h.owner
    pane = Pane(h, h.owner.call(3, "shell_defaults")["argv"])
    h.live(pane.tab)
    for line in KEY_LINES:
        h.type(pane.tab, line + "\r")
        time.sleep(0.7)
    h.type(pane.tab, "printf 'kl-%d\\n' 42\r")
    need(wait(lambda: DONE in "\n".join(h.text(pane.tab)), 10), "the shell did not run the last command")
    time.sleep(1)
    return pane


def look(expect: Expect, where: str, text: str) -> None:
    """`text` holds the last command's output and no line of the key; the first letters of the two lines are enough."""
    expect.that(DONE in text, f"{where}: {DONE} is not there")
    held = [part for part in (FIRST, LAST) if part in text]
    expect.that(not held, f"{where} holds the lines that begin with {' and '.join(held)}")


def files_of(folders: list[Path]) -> dict[Path, str]:
    paths = (path for folder in folders for path in folder.rglob("*"))
    return {
        path: path.read_bytes().decode("utf-8", "replace")
        for path in paths
        if path.is_file() and path.name != ".bash_history"
    }


def look_at_files(expect: Expect, where: str, files: dict[Path, str]) -> None:
    look(expect, where, "\n".join(files.values()))
    for path, text in files.items():
        if FIRST in text or LAST in text:
            expect.that(False, f"in {path.name}")


def kl1(suite: Suite, expect: Expect) -> None:
    with suite.server() as h:
        look(expect, "an agent's get_output", agent_output(key_entered(h)))


def kl2(suite: Suite, expect: Expect) -> None:
    with suite.server({"log": "commands_and_output"}) as h:
        key_entered(h)
        h.stop()
        look_at_files(expect, "the logs", files_of([h.state / "boltty/logs"]))


def kl3(suite: Suite, expect: Expect) -> None:
    with suite.server({"restore_save_seconds": 5}) as h:
        key_entered(h)
        h.stop()
        look_at_files(expect, "the restore folder", files_of([h.restore_folder]))


def kl4(suite: Suite, expect: Expect) -> None:
    with suite.server({"restore_save_seconds": 5, "log": "commands_and_output"}) as h:
        key_entered(h)
        h.stop()
        files = files_of([h.home, h.state, h.runtime])
        need(any(path.name.startswith("history.sqlite") for path in files), "no history file among them")
        look_at_files(expect, "the server's files", files)


def kl5(suite: Suite, expect: Expect) -> None:
    with suite.server({"restore_save_seconds": 5}) as h:
        key_entered(h)
        h.stop()
        h.reboot()
        assert h.owner
        tab = need(wait(lambda: h.panes(), 15), "no pane came back")[0]
        need(wait(lambda: DONE in "\n".join(h.text(tab)), 10), "the saved lines did not come back")
        look(expect, "the pane after a restart", "\n".join(h.text(tab)))


def in_fish(suite: Suite, config: str) -> str:
    """What an agent reads of a fish with `config` into which the key was typed."""
    fish = need(shutil.which("fish"), "fish is not installed")
    with suite.server(None, {"SHELL": fish}) as h:
        assert h.owner
        folder = h.config_home / "fish"
        folder.mkdir(exist_ok=True)
        (folder / "config.fish").write_text(config, encoding="utf-8")
        return agent_output(key_entered(h))


def kl6(suite: Suite, expect: Expect) -> None:
    look(expect, "an agent's get_output of fish", in_fish(suite, ""))


def kl7(suite: Suite, expect: Expect) -> None:
    text = in_fish(suite, "function fish_title; end\n")
    if expect.that(
        FIRST in text, "the key's lines are masked now: the open point is closed, give this check KL6's result"
    ):
        expect.open = "an agent can read the key's lines in a fish without a window title"


CHECKS: Checks = {
    "KL1": ("agent-output", kl1),
    "KL2": ("log-files", kl2),
    "KL3": ("saved-output", kl3),
    "KL4": ("any-file", kl4),
    "KL5": ("shown-again", kl5),
    "KL6": ("fish", kl6),
    "KL7": ("fish-no-title", kl7),
}

if __name__ == "__main__":
    sys.exit(run_gate(GATE, __file__, CHECKS, (), {}))
