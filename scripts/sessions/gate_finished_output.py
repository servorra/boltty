#!/usr/bin/env python3
"""Finished output gate: a pane keeps `finished_output_mib` of its finished commands' output, its shell
`shell_output_mib`, and both settings hold for open panes at once.

Usage: gate_finished_output.py --server PROGRAM [--old-server PROGRAM] [--fault NAME] [--only FO1,FO2] [--jobs N] [--keep]

Each check has a private session server (gate_kept_output.Suite). A command of 9 MiB keeps its newest 8 MiB twice, as
printed and masked: 16 MiB, so four of them are the default 64 MiB exactly. "Whole" is: its newest 8 MiB (all of a
shorter one) read back byte for byte, or, where a check says "ends", its first and last kept page. "Gone" is: get_output
from 0 answers output_evicted, "the output of command ID is no longer kept: a pane keeps N MiB of its finished commands".
Both are looked at as the owner and as an agent.

  FO1   oldest-go         six commands of 9 MiB: the last 4 whole, the first 2 gone; all six exit codes are right; at the
                          end of a gone one an empty page with eof true and the right total_bytes
  FO2   small-ones-stay   1,000 commands of 10 bytes: all read back
  FO3   running-is-free   four finished commands of 9 MiB and one that printed 9 MiB and still runs: all four whole; when
                          it ends the first is gone and the other four are whole
  FO4   keyring-awaited   six commands of 7 MiB while the keyring is silent: the owner reads all from 0, an agent gets
                          secrets_pending. The keyring answers: within 30 s the first 2 are gone (14 MiB each, four are 56
                          and five 70), the last 4 whole
  FO5   update-keeps      FO1, then an update: the same answers and exit codes (ends)
  FO6   update-trims      six commands of 9 MiB on a server of --old-server, which keeps all, then the update to this one:
                          the first 2 gone, the last 4 whole (ends)
  FO7   runs-not-limited  six runs of 9 MiB in one session of `boltty-cli run`: run_output gives the newest 8 MiB of
                          each, byte for byte; the same after an update
  FO8   attached          with 16 MiB, a gone command attached to a question to Ask and to an agent's prompt: each is
                          refused with the sentence above; a kept one is not
  FO9   memory            100 commands of 9 MiB in one pane: 2 s after the last the server's resident memory is at most
                          100 MiB above what it was before them (64 of output, at most 21 of events, the scrollback).
                          While they run the scrollback waits up to a second to be packed, about 22 MiB more, so the
                          looks after every fifth only stop a server that keeps everything, at 200 MiB
  FO10  finished-live     no limit (0) and six commands of 9 MiB: all whole. The file then says 64: within 3 s the first 2
                          are gone; 32: the first 4; 0: nothing comes back, the sentence ends at "kept", and one more
                          command leaves the last 3 whole (ends)
  FO11  shell-live        shell_output_mib 2 and 3,000,000 letters from the shell: 2,097,152 bytes kept. 1: within 3 s
                          1,048,576. 8: nothing comes back, and after 2,000,000 letters more all since then is there
  FO12  update-as-set     shell_output_mib 8 and finished_output_mib 0: the shell's 3,000,000 letters and six commands of
                          9 MiB are all there, also after an update (ends)
  FO13  refused           in the file, shell_output_mib 0, 9, 1.5 and "2" and finished_output_mib 1, 15, 4097, 16.5 and
                          "64" each put the setting's sentence on the server's standard error; 1, 8 and 0, 16, 4096 do not
  FO14  one-for-all       a named server whose own entry says shell_output_mib 4, the top level 2: 2,097,152 bytes kept
  FO15  given-back        40 commands of 9 MiB, 2 s later the file says 16 instead of 64: within 3 s the server's
                          resident memory falls by at least 40 MiB (48 MiB of output go: three commands of 16).
                          With a few commands an allocator that keeps freed memory still gives it back

FO6 runs only with --old-server, a boltty-server from before the change that can be updated (2.7.1).

Planted faults (BOLTTY_CONTROL_FAULT on the server), and the checks each must fail:
  finished-output-kept          nothing is let go of                       FO1 FO3 FO4 FO5 FO6 FO8 FO9 FO10
  newest-output-goes-first      the newest finished one goes               FO1
  running-output-counts         a running command takes room               FO3
  gone-output-reads-empty       gone output reads as printed nothing       FO1 FO8
  runs-cut-too                  runs are limited as well                   FO7
  runs-forgotten-on-update      an update forgets which panes hold runs    FO7
  kept-limits-default-on-update an update limits before the settings       FO12
  kept-limits-not-live          open panes keep the old limit              FO10 FO11
  kept-range-unchecked          the file takes any size                    FO13
  session-setting-ignored       the defaults, whatever the file says       FO11 FO14
  kept-memory-held              the memory is not given back               FO9
  freed-output-kept             it stays with the allocator                FO15

Prints "PASS FOn name" or "FAIL FOn name: why" per check, then "gate-finished-output: PASS" (exit 0) or
"gate-finished-output: FAIL ..." (exit 1).
"""

from __future__ import annotations

import base64
import sys
import time
from collections.abc import Iterator
from pathlib import Path
from typing import Any, NamedTuple

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from gate_handover import error_of, raw_call
from gate_kept_output import (
    LETTERS,
    SHELL_KEEPS,
    Checks,
    Suite,
    printing,
    resident,
    run_gate,
    shell_pane,
    silent_keyring,
    update_to,
)
from gate_restore_agents import Rig
from pane_gate_kit import Conn, Expect, need, wait

GATE = "gate-finished-output"
MIB = 1 << 20
FULL, KEPT = 9 * MIB, 8 * MIB
PAGE = 65_536
LINE = 16
LETTER = str.maketrans("0123456789", "abcdefghij")
SHELL_REFUSED = "shell_output_mib must be an integer between 1 and 8"
FINISHED_REFUSED = "finished_output_mib must be 0 (no limit) or an integer between 16 and 4096"


def text_of(number: int, size: int) -> bytes:
    """What command `number` prints, as its terminal passes it on: `size` bytes in lines that are all different."""
    need(size % LINE == 0, f"{size} is no whole number of lines")
    head = f"{chr(ord('a') + number % 26)}: "
    return "".join(f"{head}{at:011d}\r\n".translate(LETTER) for at in range(size // LINE)).encode()


class Command(NamedTuple):
    id: str
    text: bytes
    code: int


class Pane:
    """A tab in which commands run one after another, read by the owner and by an agent."""

    def __init__(self, h: Rig) -> None:
        self.h = h
        self.connect()
        self.tab = self.owner.call(1, "open_tab", rows=24, cols=80, allow_agent=True)["tab_id"]
        self.commands: list[Command] = []

    def connect(self) -> None:
        """The connections, again after an update."""
        assert self.h.owner
        self.owner = self.h.owner
        self.agent = Conn(self.h.sock)
        self.agent.call(4, "hello", client_name="gate-reader")

    def start(self, size: int, then: str = "") -> Command:
        """Starts a command that prints `size` bytes, runs `then` and exits with a code of its own."""
        number = len(self.commands)
        text = text_of(number, size)
        file = self.h.folder / f"text-{self.tab}-{number}"
        file.write_bytes(text.replace(b"\r\n", b"\n"))
        code = 10 + number % 100
        script = f"cat '{file}'; {then + '; ' if then else ''}exit {code}"
        reply = self.owner.call(1, "run", tab_id=self.tab, argv=["/bin/sh", "-c", script], cwd=str(self.h.home))
        self.commands.append(Command(reply["command_id"], text, code))
        return self.commands[-1]

    def end(self, command: Command) -> None:
        asked = {"tab_id": self.tab, "command_id": command.id, "timeout_ms": 20_000}
        need(any(self.owner.call(1, "wait", **asked)["done"] for _ in range(3)), f"{command.id} did not end in 60 s")

    def printed(self, count: int, size: int = FULL) -> Pane:
        for _ in range(count):
            self.end(self.start(size))
        return self

    def output(self, command: Command, trusted: bool, offset: int, limit: int = PAGE) -> dict[str, Any]:
        asked = {"tab_id": self.tab, "command_id": command.id, "offset": offset, "limit": limit, "encoding": "base64"}
        return raw_call(self.owner if trusted else self.agent, 1, "get_output", **asked)

    def state(self, command: Command, trusted: bool, limit: int, ends: bool) -> str:
        """Whole, gone (with the sentence that names `limit`) or what is wrong."""
        first = max(0, len(command.text) - KEPT)
        error = error_of(self.output(command, trusted, 0, 1))
        if error == ("output_evicted", sentence(command, limit)):
            return "gone"
        if error != (("output_evicted", f"earliest available offset: {first}") if first else None):
            return f"from 0: {error}"
        last = max(first, len(command.text) - PAGE)
        for offset in sorted({first, last}) if ends else range(first, len(command.text), PAGE):
            reply = self.output(command, trusted, offset)
            if error := error_of(reply):
                return f"from {offset}: {error}"
            page = reply["result"]
            if base64.b64decode(page["data"]) != command.text[offset : offset + PAGE]:
                return f"from {offset}: other bytes"
            if page["total_bytes"] != len(command.text):
                return f"total_bytes {page['total_bytes']}"
        return "whole"

    def states(self, limit: int = 64, ends: bool = True, trusted: bool = True) -> list[str]:
        return [self.state(command, trusted, limit, ends) for command in self.commands]

    def codes(self) -> list[int]:
        return [
            self.owner.call(1, "get_exit_code", tab_id=self.tab, command_id=command.id)["exit_code"]
            for command in self.commands
        ]


def sentence(command: Command, limit: int) -> str:
    kept = f": a pane keeps {limit} MiB of its finished commands" if limit else ""
    return f"the output of command {command.id} is no longer kept{kept}"


def oldest(gone: int, whole: int) -> list[str]:
    return ["gone"] * gone + ["whole"] * whole


def both(expect: Expect, label: str, pane: Pane, want: list[str], limit: int = 64, ends: bool = True) -> None:
    for trusted, who in ((True, "the owner"), (False, "an agent")):
        expect.equal(f"{label}, {who}", pane.states(limit, ends, trusted), want)


def codes_right(expect: Expect, label: str, pane: Pane) -> None:
    expect.equal(f"{label}: exit codes", pane.codes(), [command.code for command in pane.commands])


def fo1(suite: Suite, expect: Expect) -> None:
    with suite.server() as h:
        pane = Pane(h).printed(6)
        both(expect, "six of 9 MiB", pane, oldest(2, 4), ends=False)
        codes_right(expect, "six of 9 MiB", pane)
        reply = pane.output(pane.commands[0], True, FULL)
        page = reply.get("result") or {}
        got = (error_of(reply), page.get("data"), page.get("eof"), page.get("total_bytes"))
        expect.equal("the end of a gone one", got, (None, "", True, FULL))


def fo2(suite: Suite, expect: Expect) -> None:
    with suite.server() as h:
        assert h.owner
        tab = h.owner.call(1, "open_tab", rows=24, cols=80, allow_agent=True)["tab_id"]
        ids = []
        for number in range(1000):
            argv = ["printf", "%010d", str(number)]
            ids.append(h.owner.call(1, "run", tab_id=tab, argv=argv, cwd=str(h.home))["command_id"])
            done = h.owner.call(1, "wait", tab_id=tab, command_id=ids[-1], timeout_ms=20_000)["done"]
            need(done, f"command {number} did not end")
        wrong = []
        for number, command in enumerate(ids):
            asked = {"tab_id": tab, "command_id": command, "offset": 0, "limit": 100, "encoding": "utf8"}
            reply = raw_call(h.owner, 1, "get_output", **asked)
            if (reply.get("result") or {}).get("data") != f"{number:010d}":
                wrong.append(f"{number}: {str(reply)[:120]}")
        expect.that(not wrong, f"{len(wrong)} of 1,000 do not read back, the first: {wrong[:1]}")


def fo3(suite: Suite, expect: Expect) -> None:
    with suite.server() as h:
        pane = Pane(h).printed(4)
        go = h.folder / "go"
        running = pane.start(FULL, f"while [ ! -e '{go}' ]; do sleep 0.05; done")
        kept_from = FULL - KEPT
        need(
            wait(lambda: error_of(pane.output(running, True, FULL - 1, 1)) is None, 30),
            "the fifth command did not print 9 MiB in 30 s",
        )
        time.sleep(0.5)
        expect.equal("while the fifth runs", pane.states()[:4], oldest(0, 4))
        expect.equal("the running one", error_of(pane.output(running, True, kept_from)), None)
        go.touch()
        pane.end(running)
        both(expect, "after its end", pane, oldest(1, 4))


def fo4(suite: Suite, expect: Expect) -> None:
    with silent_keyring(suite) as (h, keyring):
        pane = Pane(h).printed(6, 7 * MIB)
        expect.equal("the owner meanwhile", pane.states(), oldest(0, 6))
        waiting = [(error_of(pane.output(command, False, 0)) or [None])[0] for command in pane.commands]
        expect.equal("an agent meanwhile", waiting, ["secrets_pending"] * 6)
        keyring.wake()
        wait(lambda: pane.states(trusted=False) == oldest(2, 4), 30, 0.5)
        both(expect, "once the keyring answered", pane, oldest(2, 4), ends=False)


def update_keeps(suite: Suite, expect: Expect, source: Path, before: list[str]) -> None:
    with suite.server_of(source) as h:
        pane = Pane(h).printed(6)
        expect.equal("before the update", pane.states(), before)
        update_to(h, suite.server_program)
        pane.connect()
        wait(lambda: pane.states() == oldest(2, 4), 10, 0.5)
        both(expect, "after the update", pane, oldest(2, 4))
        codes_right(expect, "after the update", pane)


def fo5(suite: Suite, expect: Expect) -> None:
    update_keeps(suite, expect, suite.server_program, oldest(2, 4))


def fo6(suite: Suite, expect: Expect) -> None:
    assert suite.old
    update_keeps(suite, expect, suite.old, oldest(0, 6))


def run_pages(h: Rig, run: str) -> Iterator[dict[str, Any]]:
    """The pages of the run's output that the server still has."""
    assert h.owner
    offset = 0
    while True:
        page = h.owner.call(3, "run_output", session="job", run=run, offset=offset, limit=MIB)
        page["bytes"] = base64.b64decode(page["data"])
        yield page
        offset = page["offset"] + len(page["bytes"])
        if offset >= page["total"] or not page["bytes"]:
            return


def fo7(suite: Suite, expect: Expect) -> None:
    with suite.server_of(suite.server_program) as h:
        assert h.owner
        runs: list[tuple[str, bytes]] = []
        for number in range(6):
            text = text_of(number, FULL)
            file = h.folder / f"run-{number}"
            file.write_bytes(text.replace(b"\r\n", b"\n"))
            argv = ["cat", str(file)]
            run = h.owner.call(3, "run_start", session="job", new=number == 0, cwd=str(h.home), argv=argv)["run"]
            ended = {"session": "job", "run": run, "timeout_ms": 20_000}
            need(any(h.owner.call(3, "run_wait", **ended)["done"] for _ in range(3)), f"run {number} did not end")
            runs.append((run, text))
        for when in ("before the update", "after the update"):
            for number, (run, text) in enumerate(runs):
                pages = list(run_pages(h, run))
                span = (pages[0]["start"], pages[0]["total"])
                expect.equal(f"{when}, run {number}: start and total", span, (FULL - KEPT, FULL))
                same = b"".join(page["bytes"] for page in pages) == text[FULL - KEPT :]
                expect.that(same, f"{when}, run {number}: its newest 8 MiB are not what it printed")
            if when == "before the update":
                update_to(h, suite.server_program)


def fo8(suite: Suite, expect: Expect) -> None:
    with suite.server({"post_ai": False, "finished_output_mib": 16}) as h:
        # Nothing listens there: whether a question is taken is known before a model is asked.
        model = {"name": "local/gate", "kind": "local", "server": "lmstudio", "protocol": "openai", "model": "gate"}
        model["url"] = "http://127.0.0.1:9/v1"
        assert h.owner
        chosen = {"ai_default": model["name"], "ai_ask_model": None, "ai_panel_model": None}
        h.owner.call(4, "ai_models_set", ai_models=[model], **chosen)
        pane = Pane(h).printed(1, LINE).printed(1).printed(1, LINE)
        expect.equal("a small one, a full one, a small one", pane.states(16), ["gone", "gone", "whole"])
        gone, _, kept = pane.commands
        refused = ("output_evicted", sentence(gone, 16))

        def asked(command: Command) -> tuple[str, str] | None:
            question = {"tab_id": pane.tab, "feature": "ask", "text": "why", "branch": None, "model": None}
            return error_of(raw_call(pane.owner, 4, "ai_ask", attach=command.id, **question))

        def prompted(command: Command) -> tuple[str, str] | None:
            blocks = [{"tab_id": pane.tab, "command_id": command.id}]
            return error_of(raw_call(pane.owner, 4, "agent_prompt", tab_id=pane.tab, text="look", blocks=blocks))

        expect.equal("a gone one, to Ask", asked(gone), refused)
        expect.equal("a gone one, to an agent", prompted(gone), refused)
        expect.equal("a kept one, to Ask", asked(kept), None)
        # No agent runs in the pane, which is said only once the prompt has been put together.
        expect.equal("a kept one, to an agent", prompted(kept), ("not_found", "the pane runs no agent"))


def fo9(suite: Suite, expect: Expect) -> None:
    with suite.server() as h:
        pane = Pane(h).printed(1, LINE)
        time.sleep(1)
        before = resident(h.pid)
        for count in range(5, 101, 5):
            pane.printed(5)
            pane.commands.clear()
            more = resident(h.pid) - before
            if not expect.that(more <= 200 * MIB, f"{more >> 20} MiB more after {count} commands, stopped at 200"):
                return
        time.sleep(2)
        more = resident(h.pid) - before
        expect.that(more <= 100 * MIB, f"{more >> 20} MiB more 2 s after 100 commands, want at most 100")


def fo10(suite: Suite, expect: Expect) -> None:
    with suite.server({"finished_output_mib": 0}) as h:
        pane = Pane(h).printed(6)
        expect.equal("no limit", pane.states(0), oldest(0, 6))
        for limit, gone in ((64, 2), (32, 4), (0, 4)):
            h.write_settings({"finished_output_mib": limit})
            time.sleep(1)
            wait(lambda limit=limit, gone=gone: pane.states(limit) == oldest(gone, 6 - gone), 2, 0.2)
            both(expect, f"the file says {limit}", pane, oldest(gone, 6 - gone), limit)
        pane.printed(1)
        both(expect, "one more with no limit", pane, oldest(4, 3), 0)


def fo11(suite: Suite, expect: Expect) -> None:
    with suite.server({"shell_output_mib": 2}) as h:
        pane = shell_pane(h, printing(LETTERS))
        expect.equal("2 MiB", (pane.kept(True), pane.kept(False)), (2 * MIB, 2 * MIB))
        h.write_settings({"shell_output_mib": 1})
        wait(lambda: pane.kept(True) == SHELL_KEEPS, 3)
        expect.equal("1 MiB", (pane.kept(True), pane.kept(False)), (SHELL_KEEPS, SHELL_KEEPS))
        first = pane.first(True)
        h.write_settings({"shell_output_mib": 8})
        time.sleep(1)
        expect.equal("8 MiB, the first offset", pane.first(True), first)
        h.type(pane.tab, printing(2_000_000) + "\r")
        need(wait(lambda: pane.kept(True) >= SHELL_KEEPS + 2_000_000, 30), "2,000,000 letters more are not all kept")
        expect.equal("8 MiB and more output, the first offset", (pane.first(True), pane.first(False)), (first, first))


def fo12(suite: Suite, expect: Expect) -> None:
    with suite.server_of(suite.server_program, {"shell_output_mib": 8, "finished_output_mib": 0}) as h:
        shell = shell_pane(h, printing(LETTERS))
        pane = Pane(h).printed(6)
        for when in ("before the update", "after the update"):
            expect.equal(f"{when}: the shell's first offset", (shell.first(True), shell.first(False)), (0, 0))
            both(expect, when, pane, oldest(0, 6), 0)
            if when == "before the update":
                update_to(h, suite.server_program)
                pane.connect()


def fo13(suite: Suite, expect: Expect) -> None:
    refused: list[tuple[str, str, list[Any]]] = [
        ("shell_output_mib", SHELL_REFUSED, [0, 9, 1.5, "2"]),
        ("finished_output_mib", FINISHED_REFUSED, [1, 15, 4097, 16.5, "64"]),
    ]
    taken = {"shell_output_mib": [1, 8], "finished_output_mib": [0, 16, 4096]}
    with suite.server({}) as h:

        def said(settings: dict[str, Any], words: str, seconds: float) -> bool:
            mark = len(h.stderr())
            h.write_settings(settings)
            return bool(wait(lambda: words in h.stderr()[mark:], seconds))

        for key, words, values in refused:
            for value in values:
                expect.that(said({key: value}, words, 3), f"{key} {value!r}: the server does not say {words!r}")
                # A good file in between, so that the next problem is a new one.
                expect.that(not said({}, words, 0.6), f"{key} left out: still refused")
            for value in taken[key]:
                expect.that(not said({key: value}, words, 1), f"{key} {value!r} is refused")


def fo14(suite: Suite, expect: Expect) -> None:
    entry = {"name": "gate", "profile": "full", "shell_output_mib": 4}
    with suite.server({"shell_output_mib": 2, "instances": [entry]}, default_socket=True) as h:
        h.kill()
        # The same program under the instance's name, on the socket that name has.
        named = h.folder / "named-server"
        named.write_text(f"#!/bin/sh\nexec '{h.program}' --instance gate \"$@\"\n", encoding="utf-8")
        named.chmod(0o755)
        h.program, h.sock = named, h.runtime / "boltty/instance-gate.sock"
        h.start()
        pane = shell_pane(h, printing(LETTERS))
        expect.equal("bytes kept", (pane.kept(True), pane.kept(False)), (2 * MIB, 2 * MIB))


def fo15(suite: Suite, expect: Expect) -> None:
    with suite.server({"finished_output_mib": 64}) as h:
        pane = Pane(h).printed(40)
        time.sleep(2)
        before = resident(h.pid)
        h.write_settings({"finished_output_mib": 16})
        wait(lambda: before - resident(h.pid) >= 40 * MIB, 3, 0.2)
        fell = before - resident(h.pid)
        expect.that(fell >= 40 * MIB, f"resident memory {before >> 20} MiB fell by {fell / MIB:.1f} MiB, want 40")
        expect.equal("what is left", pane.states(16), oldest(39, 1))


CHECKS: Checks = {
    "FO1": ("oldest-go", fo1),
    "FO2": ("small-ones-stay", fo2),
    "FO3": ("running-is-free", fo3),
    "FO4": ("keyring-awaited", fo4),
    "FO5": ("update-keeps", fo5),
    "FO6": ("update-trims", fo6),
    "FO7": ("runs-not-limited", fo7),
    "FO8": ("attached", fo8),
    "FO9": ("memory", fo9),
    "FO10": ("finished-live", fo10),
    "FO11": ("shell-live", fo11),
    "FO12": ("update-as-set", fo12),
    "FO13": ("refused", fo13),
    "FO14": ("one-for-all", fo14),
    "FO15": ("given-back", fo15),
}
FAULTS = {
    "finished-output-kept": ("FO1", "FO3", "FO4", "FO5", "FO6", "FO8", "FO9", "FO10"),
    "newest-output-goes-first": ("FO1",),
    "running-output-counts": ("FO3",),
    "gone-output-reads-empty": ("FO1", "FO8"),
    "runs-cut-too": ("FO7",),
    "runs-forgotten-on-update": ("FO7",),
    "kept-limits-default-on-update": ("FO12",),
    "kept-limits-not-live": ("FO10", "FO11"),
    "kept-range-unchecked": ("FO13",),
    "session-setting-ignored": ("FO11", "FO14"),
    "kept-memory-held": ("FO9",),
    "freed-output-kept": ("FO15",),
}

if __name__ == "__main__":
    sys.exit(run_gate(GATE, __file__, CHECKS, ("FO6",), FAULTS))
