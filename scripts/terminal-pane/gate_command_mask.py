#!/usr/bin/env python3
"""Command masking gate: a finished command's text is masked as a whole command, not as a screen still being typed.

Usage: gate_command_mask.py [--app PATH] [--fault NAME] [--only M1,M2] [--keep]

The session server reads each block's command off its masked screen when the shell marks the command finished
(OSC 133;C). It used to mask that text with the cursor still in it, as a live screen is masked: the word at the cursor
counts as possibly the start of a secret being typed, so its tail was hidden. A finished command lost its last
character ("echo quietok2" became "echo quietok*", "ls -la" became "ls -l*"), both windows' Copy command and Run again
used the masked text, and the history marked such commands as having held a secret. The fix masks the finished
command with no cursor: whole-token rules still apply, so a real secret stays masked, wherever it stands.

The gate starts its own session server (--app, a boltty built with control-faults, else $BOLTTY_BIN, else
target/release/boltty, run as `--server`) in a private scratch folder with its own HOME and XDG folders, opens
one tab through the owner API (v1 open_tab, 120 columns) and runs `sh` in it (v1 run), then types each block into that
shell (v3 input) the way gate-q1-look prints one:
printf '\\033]133;A\\007$ \\033]133;B\\007COMMAND\\033]133;C\\007\\r\\n' then printf 'OUTPUT\\r\\n\\033]133;D;0\\007'.
It reads the blocks with v1 list_blocks, the history with v3 history_runs, the shell's lines with v4 screen and the
Recent tool's entries with v3 look_state.
No window, no display, nothing installed; the server is stopped at the end of every run.

The blocks, in order (S is the generated fixture "ghp_" + 36 x "A", the same as crates/boltty-core/src/anchor_tests.rs;
it matches the masker's GitHub token rule, prefix "ghp_" and 36 letters or digits):
  b1 echo quietok2           b2 ls -la           b3 export KEY=S;           b4 echo S   (S last on the line)

Expected results, worked out before the run (a mask replaces each byte of a matched token with "*", as
anchor_tests.rs states for the same input: "export KEY=" + 40 stars + ";"):
  M1 kept      list_blocks' commands for b1 and b2 are exactly "echo quietok2" and "ls -la"; history_runs has a run
               with each of these commands, and both have masked false.
  M2 secret    b3's command is exactly "export KEY=" + 40 x "*" + ";"; its history run (that command) has masked true.
  M3 at-cursor b4's command is exactly "echo " + 40 x "*": the token that ends the line, right where the cursor stood,
               is masked as a whole; its history run has masked true.
  M4 run-again Run again, as both windows do it (the block's command from list_blocks; refused when empty or holding a
               control character; else typed with a carriage return, boltty-state context_menu::rerun_bytes and the
               old window's studio rerun), types exactly "echo quietok2\\r" for b1, and within 5 s the shell's output
               holds one more line reading exactly "quietok2" than before.
  M5 recent    v3 look_state's recent "command_run" entries, leaving out the "sh" the gate starts, read "program" equal
               to exactly the four commands above in order: "echo quietok2", "ls -la", "export KEY=" + 40 x "*" + ";",
               "echo " + 40 x "*". These entries take the command as it was read at OSC 133;C with nothing masking it
               again (engine.rs feed, take_command_starts), unlike list_blocks and history_runs, which mask the command
               once more when the block is sealed; so they alone show whether the command read at OSC 133;C was masked.

Prints one "PASS Mn name" or "FAIL Mn name: why" line per check, then "gate-command-mask: PASS" (exit 0) or FAIL
(exit 1); a run that cannot judge the build (the server does not start, the blocks do not appear) prints HARNESS.
Planted faults (BOLTTY_CONTROL_FAULT, planted in the server by the control-faults build). Each must fail the checks
named:
  command-mask-cursor   the finished command is masked with the cursor in it again               M1 M4 M5
  command-mask-skipped  the finished command is taken off the screen unmasked                     M5
                        (M2 and M3 still pass under it: the block is masked again when it is sealed)
"""

from __future__ import annotations

import argparse
import base64
import os
import shutil
import subprocess
import sys
import tempfile
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
REPO = HERE.parent.parent
sys.path.insert(0, str(HERE.parent / "window-chrome"))
sys.path.insert(0, str(HERE.parent))
from boltty_config_xml import mark_logo_shown
from chrome_harness import Conn, Fail  # noqa: E402

GATE = "gate-command-mask"
SECRET = "ghp_" + "A" * 36
STARS = "*" * 40
BLOCKS = [
    ("echo quietok2", "quietok2"),
    ("ls -la", "listing"),
    (f"export KEY={SECRET};", "ok"),
    (f"echo {SECRET}", "ok"),
]
WANT = {
    "b1": "echo quietok2",
    "b2": "ls -la",
    "b3": f"export KEY={STARS};",
    "b4": f"echo {STARS}",
}
FAULTS = {"command-mask-cursor": ("M1", "M4", "M5"), "command-mask-skipped": ("M5",)}
CHECKS = {"M1": "kept", "M2": "secret", "M3": "at-cursor", "M4": "run-again", "M5": "recent"}


class Harness(Exception):
    """The run cannot judge the build: no verdict on any check."""


def wait(test: Callable[[], Any], seconds: float, step: float = 0.1) -> Any:
    end = time.monotonic() + seconds
    while True:
        value = test()
        if value or time.monotonic() >= end:
            return value
        time.sleep(step)


def osc_block(command: str, output: str) -> str:
    """The shell line that prints one finished block, as gate-q1-look's osc_block does."""
    return (
        f"printf '\\033]133;A\\007$ \\033]133;B\\007{command}\\033]133;C\\007\\r\\n'; "
        f"printf '{output}\\r\\n\\033]133;D;0\\007'\n"
    )


def rerun_bytes(command: str) -> bytes:
    """What both windows type for Run again (boltty-state context_menu::rerun_bytes)."""
    if not command.strip() or any(ord(c) < 32 or ord(c) == 127 or 0x80 <= ord(c) < 0xA0 for c in command):
        raise ValueError("this command cannot be typed again")
    return f"{command}\r".encode()


class Server:
    """A session server of its own in a private scratch folder, with one tab running sh."""

    def __init__(self, app: Path, work: Path, fault: str | None) -> None:
        self.work = work
        work.mkdir(parents=True, exist_ok=True)
        work.chmod(0o700)
        for name in ("home", "config", "data", "state", "runtime"):
            (work / name).mkdir(exist_ok=True)
            (work / name).chmod(0o700)
        env = {
            k: v for k, v in os.environ.items() if not k.startswith(("XDG_", "BOLTTY", "WAYLAND", "DBUS", "DISPLAY"))
        }
        mark_logo_shown(str(work / "state"))
        env.update(
            HOME=str(work / "home"),
            XDG_CONFIG_HOME=str(work / "config"),
            XDG_DATA_HOME=str(work / "data"),
            XDG_STATE_HOME=str(work / "state"),
            XDG_RUNTIME_DIR=str(work / "runtime"),
            SHELL="/bin/sh",
            PS1="$ ",
            ENV="/dev/null",
        )
        if fault:
            env["BOLTTY_CONTROL_FAULT"] = fault
        self.sock = work / "s.sock"
        self.errors = (work / "server.err").open("w")
        self.process = subprocess.Popen(
            [str(Path(app).with_name("boltty-server")), "--server", "--socket", str(self.sock)],
            env=env,
            cwd=str(work),
            stdout=subprocess.DEVNULL,
            stderr=self.errors,
        )
        token = Path(str(self.sock) + ".owner")
        if not wait(lambda: self.sock.exists() and token.exists() or self.process.poll() is not None, 20):
            raise Harness("the server's socket did not appear within 20 s")
        if self.process.poll() is not None:
            raise Harness(f"the server exited: {(work / 'server.err').read_text(errors='replace')[-300:]}")
        self.owner = Conn(self.sock)
        self.owner.call(3, "auth", token=token.read_text().strip())
        self.tab = self.owner.call(1, "open_tab", allow_agent=False, cols=120, rows=40)["tab_id"]
        self.owner.call(1, "run", tab_id=self.tab, argv=["sh"], cwd=str(work / "home"))
        if not wait(lambda: any(line.rstrip().endswith("$") for line in self.lines()), 10):
            raise Harness(f"sh shows no prompt within 10 s: {self.lines()[-3:]}")

    def lines(self) -> list[str]:
        """The shell's lines as the owner reads them: the retained history, then the screen."""
        reply = self.owner.call(4, "screen", tab_id=self.tab, history_offset=0, history_limit=64)
        lines = reply.get("history", {}).get("lines", []) + reply.get("lines", [])
        return [line if isinstance(line, str) else str(line.get("text", "")) for line in lines]

    def type(self, text: bytes) -> None:
        self.owner.call(3, "input", tab_id=self.tab, data=base64.b64encode(text).decode())

    def blocks(self) -> list[dict]:
        return list(self.owner.call(1, "list_blocks", tab_id=self.tab, limit=64).get("blocks", []))

    def recent(self) -> list[str]:
        """The Recent tool's command_run entries, oldest first, without the "sh" the gate itself starts."""
        entries = self.owner.call(3, "look_state").get("recent", [])
        return [str(e.get("program")) for e in entries if e.get("kind") == "command_run" and e.get("program") != "sh"]

    def runs(self) -> list[dict]:
        return list(self.owner.call(3, "history_runs", tab_ids=[self.tab]).get("runs", []))

    def close(self) -> None:
        if self.process.poll() is None:
            self.process.terminate()
            try:
                self.process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait()
        self.errors.close()


def run_checks(server: Server, wanted: list[str]) -> dict[str, list[str]]:
    for command, output in BLOCKS:
        server.type(osc_block(command, output).encode())
        time.sleep(0.3)
    finished = wait(lambda: len([b for b in server.blocks() if b.get("exit_code") is not None]) >= len(BLOCKS), 10)
    if not finished:
        raise Harness(f"the {len(BLOCKS)} blocks did not finish within 10 s: {server.blocks()}")
    blocks = [b for b in server.blocks() if b.get("exit_code") is not None][: len(BLOCKS)]
    got = {f"b{i + 1}": block.get("command") for i, block in enumerate(blocks)}
    wait(lambda: len(server.runs()) >= len(BLOCKS), 5)
    runs = server.runs()

    def masked_of(command: str | None) -> Any:
        return next((run.get("masked") for run in runs if run.get("command") == command), "no run")

    problems: dict[str, list[str]] = {number: [] for number in CHECKS}
    for key in ("b1", "b2"):
        if got[key] != WANT[key]:
            problems["M1"].append(f"{key}'s command is {got[key]!r}, want {WANT[key]!r}")
        if masked_of(WANT[key]) is not False:
            problems["M1"].append(f"the history run {WANT[key]!r} has masked {masked_of(WANT[key])!r}, want false")
    for number, key in (("M2", "b3"), ("M3", "b4")):
        if got[key] != WANT[key]:
            problems[number].append(f"{key}'s command is {got[key]!r}, want {WANT[key]!r}")
        if masked_of(got[key]) is not True:
            problems[number].append(f"the history run of {key} has masked {masked_of(got[key])!r}, want true")
    recent = server.recent()
    want_recent = [WANT[key] for key in ("b1", "b2", "b3", "b4")]
    if recent != want_recent:
        problems["M5"].append(f"the recent command_run programs are {recent!r}, want {want_recent!r}")
    if "M4" in wanted:
        try:
            typed = rerun_bytes(got["b1"] or "")
        except ValueError as error:
            problems["M4"].append(f"Run again refuses b1's command {got['b1']!r}: {error}")
        else:
            if typed != b"echo quietok2\r":
                problems["M4"].append(f"Run again types {typed!r}, want b'echo quietok2\\r'")
            before = sum(line.strip() == "quietok2" for line in server.lines())
            server.type(typed)
            if not wait(lambda: sum(line.strip() == "quietok2" for line in server.lines()) == before + 1, 5):
                after = sum(line.strip() == "quietok2" for line in server.lines())
                problems["M4"].append(f"lines reading 'quietok2' went from {before} to {after}, want {before + 1}")
    return problems


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--app", default=os.environ.get("BOLTTY_BIN") or str(REPO / "target/release/boltty"))
    parser.add_argument("--fault", choices=sorted(FAULTS))
    parser.add_argument("--only", help="comma-separated check numbers")
    parser.add_argument("--keep", action="store_true")
    arguments = parser.parse_args()
    wanted = arguments.only.split(",") if arguments.only else list(CHECKS)
    if unknown := [number for number in wanted if number not in CHECKS]:
        parser.error(f"unknown checks: {unknown}")
    app = Path(arguments.app).resolve()
    if not app.is_file():
        print(f"{GATE}: HARNESS no window binary at {app}")
        return 1
    base = os.environ.get("BOLTTY_GATE_TMP") or os.environ.get("TMPDIR") or tempfile.gettempdir()
    work = Path(tempfile.mkdtemp(prefix="boltty-cmask-", dir=base))
    server = None
    try:
        server = Server(app, work, arguments.fault)
        problems = run_checks(server, wanted)
    except (Harness, Fail) as error:
        print(f"{GATE}: HARNESS {error}")
        return 1
    finally:
        if server is not None:
            server.close()
        if not arguments.keep:
            shutil.rmtree(work, ignore_errors=True)
    failed = []
    for number in wanted:
        if problems[number]:
            failed.append(number)
            print(f"FAIL {number} {CHECKS[number]}: {'; '.join(problems[number])}")
        else:
            print(f"PASS {number} {CHECKS[number]}")
    print(f"{GATE}: " + (f"FAIL {' '.join(failed)}" if failed else "PASS"))
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
