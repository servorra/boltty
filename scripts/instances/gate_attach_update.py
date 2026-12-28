#!/usr/bin/env python3
"""Gate: a terminal attached with `boltty-cli attach` stays attached while its server is replaced (A1 to A7).

Usage:
  gate_attach_update.py [--app WINDOW] [--bin DIR] [--only A1,A3] [--fault NAME] [--keep]

`update-server` and `server restart` replace the server in its own process. An attached client tries for 5 s to
reach the same process again, as long as that lives, and goes on in the same pane; when it does not come back the
client ends as before, with `[lost the session server]` and exit 1. The client runs in a terminal the gate owns. The pane runs a program that
records every byte it reads. Every check runs inside a private sandbox and never touches the user's own server.

Checks, expected results fixed before the build:
  A1  stays-attached     after `update-server` the client still runs and shows the pane's earlier text; a key reaches
                         the pane; a terminal made larger gives the pane its new size; prefix d ends the client with
                         exit 0 and `[detached from alpha]`, its terminal restored.
  A2  keys-once          500 keys typed without a pause while the server updates twice reach the pane exactly once
                         and in order.
  A3  again-and-again    two clients of one session stay through three updates in a row and a `server restart`.
  A4  not-back           the server is killed: within 8 s the client ends with exit 1 and `[lost the session server]`,
                         its terminal restored.
  A5  another-server     the server is killed and another starts on the same socket with a session of the same name:
                         the client ends as in A4, never shows that session, and no key typed reaches it.
  A6  signal-ends-it     the server's process lives on after an update but never answers: two clients still try after
                         2 s; SIGTERM ends one within 1 s, its terminal restored; the other ends as in A4 within 8 s.
  A7  shells-ended       `update-server --end-shells` keeps the process but not the pane's program: with the layout
                         restored, so that a session alpha is there again, the client ends as in A4.

Planted faults (BOLTTY_CONTROL_FAULT), each failing the checks named:
  attach-no-retry          A1, A2, A3, A6 (the client ends at once, as before)
  attach-retry-keys-twice  A2 (keys typed while it tries again are sent twice)
  attach-retry-any-server  A5, A7 (any server that answers is taken)

Prints "PASS An name" or "FAIL An name: why" per check, then "gate-attach-update: PASS" (exit 0) or
"gate-attach-update: FAIL ..." (exit 1).
"""

from __future__ import annotations

import argparse
import fcntl
import os
import shlex
import shutil
import signal
import struct
import subprocess
import sys
import termios
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
for _folder in (HERE, HERE.parent, HERE.parent / "sessions"):
    if str(_folder) not in sys.path:
        sys.path.insert(0, str(_folder))

import instance_kit as kit
from gate_sessions_p2b import RESTORED_MODES, Attached
from instance_kit import Bins, Fail, Sandbox, ServerProc, server_pid_of, until

AGENTS = ("--instance", "agents")
LOST = "[lost the session server]"
# Stands in for an installed server that passes the update's check and then never serves.
SILENT_SERVER = """#!/bin/sh
case "$*" in
*--take-over*) exec sleep 60 ;;
esac
exec {real} "$@"
"""
KEYS = 500
RECORDER = r"""
import os, signal, sys, termios, tty
log = os.open(sys.argv[1], os.O_WRONLY | os.O_CREAT | os.O_APPEND, 0o600)
tty.setraw(0)
def size(*_):
    now = os.get_terminal_size()
    os.write(1, f"\r\nsize {now.columns}x{now.lines};".encode())
signal.signal(signal.SIGWINCH, size)
os.write(1, sys.argv[2].encode())
size()
while data := os.read(0, 4096):
    os.write(log, data)
"""


def same(label: str, got: object, want: object) -> None:
    if got != want:
        raise Fail(f"{label}: got {got!r}, want {want!r}")


class Rig:
    """A private Light instance `agents` whose session `alpha` runs the recorder."""

    def __init__(self, sb: Sandbox, restore: bool = False, binary: Path | None = None) -> None:
        self.sb = sb
        self.binary = binary
        # Without the saved layout, so that a second server starts empty (A5).
        sb.write_config({"restore_layout": restore}, instances=[{"name": "agents", "profile": "light"}])
        self.clients: list[Attached] = []
        self.server = self.start("alpha-was-here")
        self.log = self.log_of("alpha-was-here")

    def server_pid(self) -> int:
        """The process that serves; the one started may be the server's reaper."""
        return server_pid_of(self.sb.socket_path("agents"))

    def log_of(self, marker: str) -> Path:
        return self.sb.work / f"{marker}.log"

    def serve(self) -> ServerProc:
        """Starts the server; a killed one's lock can be held a moment longer by what it left behind."""
        end = time.monotonic() + 3
        while True:
            try:
                return self.sb.start_server(instance="agents", binary=self.binary)
            except Fail as refused:
                if "cannot lock session server" not in str(refused) or time.monotonic() > end:
                    raise
                time.sleep(0.05)

    def start(self, marker: str) -> ServerProc:
        """Starts the server and a session `alpha` that shows `marker`."""
        server = self.serve()
        program = self.sb.work / "recorder.py"
        program.write_text(RECORDER, encoding="utf-8")
        words = ("new", "-d", "-s", "alpha", "--", sys.executable, str(program), str(self.log_of(marker)), marker)
        made = self.cli(*words)
        same("new alpha", (made.returncode, made.stderr), (0, ""))
        until(self.log_of(marker).exists, "the recorder did not start", 5)
        return server

    def cli(self, *args: str) -> subprocess.CompletedProcess[str]:
        return self.sb.cli(*AGENTS, *args)

    def attach(self, rows: int = 24, cols: int = 80) -> Attached:
        env = {**self.sb.env(), "TERM": "xterm-256color"}
        client = Attached(self.sb.bins.cli, [*AGENTS, "attach", "alpha"], env, rows, cols)
        self.clients.append(client)
        if not client.shows("alpha-was-here"):
            raise Fail(f"attach did not show the pane: {client.screen().lines()}")
        return client

    def update(self, *command: str) -> None:
        got = self.cli(*(command or ("update-server",)))
        same("the update", (got.returncode, got.stderr), (0, ""))

    def recorded(self) -> bytes:
        return self.log.read_bytes()

    def close(self) -> None:
        for client in self.clients:
            client.close()


def stays(client: Attached, label: str) -> None:
    code = client.exited(1)
    if code is not None:
        raise Fail(f"{label}: the client ended with {code}: {client.text()[-60:]!r}")


def ended(client: Attached, label: str, last: str | None, code: int | None, timeout: float) -> None:
    """The client ends with `code`, its last line `last`, and its terminal as it was."""
    got = client.exited(timeout)
    if got is None:
        raise Fail(f"{label}: the client still runs after {timeout:g} s")
    time.sleep(0.2)
    vt = client.screen()
    if code is not None:
        same(f"{label}: exit", got, code)
    if last is not None:
        lines = [line for line in vt.lines() if line.strip()]
        same(f"{label}: last line", lines[-1].strip() if lines else "", last)
    same(f"{label}: modes left on", sorted(vt.modes & RESTORED_MODES), [])
    same(f"{label}: terminal settings restored", termios.tcgetattr(client.slave) == client.before, True)


def check_a1(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        try:
            client = rig.attach()
            rig.update()
            stays(client, "after update-server")
            same("the earlier text shows", client.shows("alpha-was-here"), True)
            client.write("k")
            until(lambda: rig.recorded() == b"k", "the key did not reach the pane once", 5)
            fcntl.ioctl(client.slave, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 120, 0, 0))
            client.rows, client.cols = 40, 120
            os.kill(client.process.pid, signal.SIGWINCH)
            if not client.shows("size 120x39;"):
                raise Fail("the pane did not get the terminal's new size, 120x39")
            client.write(b"\x00d")
            ended(client, "prefix d", "[detached from alpha]", 0, 5)
            same("keys the pane got", rig.recorded(), b"k")
        finally:
            rig.close()


def check_a2(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        try:
            client = rig.attach()
            words = [f"{number:03d};".encode() for number in range(KEYS)]
            typed = threading.Event()

            def type_all() -> None:
                for word in words:
                    os.write(client.master, word)
                    time.sleep(0.004)
                typed.set()

            typist = threading.Thread(target=type_all, daemon=True)
            typist.start()
            updates = 0
            while updates < 2:
                time.sleep(0.2)
                rig.update()
                updates += 1
            same("the updates came while typing went on", typed.is_set(), False)
            typist.join(20)
            stays(client, "after two updates")
            want = b"".join(words)
            end = time.monotonic() + 8
            while len(rig.recorded()) < len(want) and time.monotonic() < end:
                time.sleep(0.05)
            time.sleep(0.3)
            got = rig.recorded()
            if got != want:
                at = next((i for i, (a, b) in enumerate(zip(got, want, strict=False)) if a != b), min(len(got), len(want)))
                raise Fail(f"{len(got)} bytes reached the pane, want {len(want)}; they differ at {at}: {got[at : at + 24]!r}")
        finally:
            rig.close()


def check_a3(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        try:
            clients = [rig.attach(), rig.attach(30, 100)]
            for command in (("update-server",), ("update-server",), ("update-server",), ("server", "restart")):
                rig.update(*command)
            for number, client in enumerate(clients):
                stays(client, f"client {number + 1}")
                client.write(f"c{number}")
            until(lambda: rig.recorded() == b"c0c1", "the two clients' keys did not reach the pane", 5)
        finally:
            rig.close()


def check_a4(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        try:
            client = rig.attach()
            os.kill(rig.server_pid(), signal.SIGKILL)
            ended(client, "server killed", LOST, 1, 8)
        finally:
            rig.close()


def check_a5(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        try:
            client = rig.attach()
            os.kill(rig.server_pid(), signal.SIGKILL)
            rig.server.proc.wait(5)
            rig.start("another-alpha")
            if client.process.poll() is None:
                client.write("x")
            ended(client, "another server", LOST, 1, 8)
            same("the other session was shown", "another-alpha" in client.text(), False)
            same("keys the other session got", rig.log_of("another-alpha").read_bytes(), b"")
        finally:
            rig.close()


def check_a6(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        installed = kit.private_dir(sb.work / "installed") / "boltty-server"
        shutil.copy2(bins.server, installed)
        rig = Rig(sb, binary=installed)
        update = None
        try:
            signalled, left = rig.attach(), rig.attach()
            pid = rig.server_pid()
            installed.unlink()
            installed.write_text(SILENT_SERVER.format(real=shlex.quote(str(bins.server))), encoding="utf-8")
            installed.chmod(0o755)
            update = subprocess.Popen(
                [str(bins.cli), *AGENTS, "update-server"],
                env=sb.env(),
                stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
            name = Path(f"/proc/{pid}/comm")
            until(lambda: name.read_text(encoding="utf-8") == "sleep\n", "the server was not replaced", 10)
            time.sleep(2)
            same("the clients try again after 2 s", [c.process.poll() for c in (signalled, left)], [None, None])
            signalled.process.send_signal(signal.SIGTERM)
            ended(signalled, "SIGTERM", None, None, 1)
            ended(left, "a server that never answers", LOST, 1, 6)
        finally:
            if update is not None:
                update.kill()
                update.wait()
            rig.close()


def check_a7(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb, restore=True)
        try:
            client = rig.attach()
            rig.update("update-server", "--end-shells")
            ended(client, "update-server --end-shells", LOST, 1, 8)
            same("the session is there again", rig.cli("has", "alpha").returncode, 0)
        finally:
            rig.close()


CHECKS = [
    ("A1", "stays-attached", check_a1),
    ("A2", "keys-once", check_a2),
    ("A3", "again-and-again", check_a3),
    ("A4", "not-back", check_a4),
    ("A5", "another-server", check_a5),
    ("A6", "signal-ends-it", check_a6),
    ("A7", "shells-ended", check_a7),
]

# fault -> the checks it must fail, as the header says (gate-final.sh reads this map).
FAULTS = {
    "attach-no-retry": ("A1", "A2", "A3", "A6"),
    "attach-retry-keys-twice": ("A2",),
    "attach-retry-any-server": ("A5", "A7"),
}


def main() -> int:
    parser = kit.make_arg_parser("Gate for attached terminals while the session server is replaced")
    ns = parser.parse_args()
    return kit.run_suite("gate-attach-update", "BOLTTY_ATTACH_UPDATE_WORK", "boltty-attach-up-", CHECKS, ns)


if __name__ == "__main__":
    sys.exit(main())
