#!/usr/bin/env python3
"""Gate: extended keys in a terminal attached with `boltty-cli attach` (K1 to K8).

Usage:
  gate_attach_keys.py [--app WINDOW] [--bin DIR] [--only K1,K3] [--fault NAME] [--keep]

A program in a pane may ask for keys a plain terminal cannot tell apart, such as Shift+Enter: with the kitty keyboard
protocol (`CSI > flags u` to `CSI < u`) or with modifyOtherKeys (`CSI > 4 ; n m`). The attached client asks the
terminal it runs in for the same, only while the pane shown wants it, and undoes it on every way out. The gate's
terminal keeps what the client asked for as a real one does: a stack of flags per screen, and once more with one
stack for both screens, since terminals differ. The shell the client was started from had flags 1 of its own, which
must be there again afterwards. Keys the gate types are encoded as the flags in force ask. Every check runs inside a
private sandbox and never touches the user's own server.

Checks, expected results fixed before the build:
  K1  only-while-wanted  a pane that asks for nothing: flags 0 and modifyOtherKeys 0. It asks for flags 1: the
                         terminal has 1; for 31: 9, the two Boltty keeps; takes them back: 0; for modifyOtherKeys
                         2: 2; back: 0.
  K2  shift-enter        with flags 1 Shift+Enter reaches the pane as `CSI 13;2u`, Enter as 0d; with none, both 0d.
  K3  prefix-still-works with flags 1 and 9, where the prefix arrives as `CSI 32;5u`: prefix d detaches; prefix prefix
                         gives the pane one prefix key press; no part of a prefix key reaches the pane otherwise.
                         With no prefix, Ctrl+\\ as `CSI 92;5u` detaches.
  K4  ways-out           detaching, the session ending, SIGTERM, SIGHUP, SIGINT, SIGQUIT, a server killed and a crash
                         of the client: the terminal has the flags from before on both kinds of stack,
                         modifyOtherKeys 0, its settings as before.
  K5  other-screens      the session picker and the keys screen are read with flags 0 and close on their keys; back in
                         the pane the flags are there again.
  K6  another-session    switching to a session that asks for nothing: 0; back: 1; two clients of two sessions do not
                         disturb each other.
  K7  after-an-update    after `update-server` the terminal still has the pane's flags, and detaching undoes them.
  K8  nothing-invented   odd requests from the pane (`CSI > 4294967295 u`, `CSI > 4 ; 9 m`, a request cut in two) never
                         give the terminal flags over 9 or modifyOtherKeys over 2, nor any other private sequence.

SIGKILL cannot be undone by the client; it is not checked.

Planted faults (BOLTTY_CONTROL_FAULT), each failing the checks named:
  attach-keys-never      K1 to K7 (the terminal is never asked, as before)
  attach-keys-always     K1 to K6, K8 (flags 1 all the time)
  attach-keys-left       K3, K4, K7 (not undone on the way out)
  attach-prefix-plain    K3 to K7 (the prefix is known only as a plain byte)

Prints "PASS Kn name" or "FAIL Kn name: why" per check, then "gate-attach-keys: PASS" (exit 0) or
"gate-attach-keys: FAIL ..." (exit 1).
"""

from __future__ import annotations

import argparse
import os
import re
import signal
import subprocess
import sys
import termios
import time
from collections.abc import Callable
from pathlib import Path

HERE = Path(__file__).resolve().parent
for _folder in (HERE, HERE.parent, HERE.parent / "sessions"):
    if str(_folder) not in sys.path:
        sys.path.insert(0, str(_folder))

import instance_kit as kit
from gate_sessions_p2b import Attached
from instance_kit import Bins, Fail, Sandbox, server_pid_of, until

AGENTS = ("--instance", "agents")
SHELL_FLAGS = 1
SEQUENCE = re.compile(r"\x1b\[(?:([<>=])([0-9;]*)([a-zA-Z])|\?(?:1049|1047|47)([hl]))")
# Writes to the terminal whatever the gate puts in the file argv[2], and every byte it reads to argv[1]. It ends when
# that file holds "end".
PROGRAM = r"""
import os, select, sys, tty
log = os.open(sys.argv[1], os.O_WRONLY | os.O_CREAT | os.O_APPEND, 0o600)
tty.setraw(0)
os.write(1, sys.argv[3].encode())
seen = 0
while True:
    if select.select([0], [], [], 0.02)[0]:
        os.write(log, os.read(0, 4096))
    try:
        with open(sys.argv[2], "rb") as asked:
            data = asked.read()
    except FileNotFoundError:
        continue
    if data.endswith(b"end"):
        sys.exit(0)
    if len(data) > seen:
        os.write(1, data[seen:])
        seen = len(data)
"""


def same(label: str, got: object, want: object) -> None:
    if got != want:
        raise Fail(f"{label}: got {got!r}, want {want!r}")


class Keyboard:
    """What a terminal makes of the client's output: keyboard flags on a stack (per screen or `shared`), and
    modifyOtherKeys. Its shell has SHELL_FLAGS set when the client starts."""

    def __init__(self, output: str, shared: bool = False) -> None:
        self.stacks = [[SHELL_FLAGS], [0]]
        self.shared = shared
        self.alt = 0
        self.other = 0
        self.most = 0
        self.strange: list[str] = []
        for mark, params, final, screen in SEQUENCE.findall(output):
            if screen:
                self.alt = int(screen == "h")
            else:
                self.take(mark, [int(p) if p else 0 for p in params.split(";")], final)

    @property
    def stack(self) -> list[int]:
        return self.stacks[0 if self.shared else self.alt]

    @property
    def flags(self) -> int:
        return self.stack[-1] if self.stack else 0

    def take(self, mark: str, numbers: list[int], final: str) -> None:
        second = numbers[1] if len(numbers) > 1 else 0
        if final == "u" and mark == ">":
            self.stack.append(numbers[0])
        elif final == "u" and mark == "<":
            del self.stack[max(0, len(self.stack) - (numbers[0] or 1)) :]
        elif final == "u" and mark == "=":
            old = self.stack.pop() if self.stack else 0
            self.stack.append({2: old | numbers[0], 3: old & ~numbers[0]}.get(second, numbers[0]))
        elif final == "m" and mark == ">" and numbers[0] == 4:
            self.other = second
        else:
            self.strange.append(f"CSI {mark}{';'.join(map(str, numbers))}{final}")
        self.most = max(self.most, self.flags)


class Rig:
    """A private Light instance `agents` whose sessions run the program above."""

    def __init__(self, sb: Sandbox, config: dict[str, object] | None = None) -> None:
        self.sb = sb
        sb.write_config({"restore_layout": False, **(config or {})}, instances=[{"name": "agents", "profile": "light"}])
        self.server = sb.start_server(instance="agents")
        self.clients: list[Attached] = []

    def cli(self, *args: str) -> subprocess.CompletedProcess[str]:
        return self.sb.cli(*AGENTS, *args)

    def session(self, name: str) -> None:
        program = self.sb.work / "program.py"
        program.write_text(PROGRAM, encoding="utf-8")
        files = [str(self.sb.work / f"{name}.{end}") for end in ("read", "ask")]
        made = self.cli("new", "-d", "-s", name, "--", sys.executable, str(program), *files, f"{name}-is-here")
        same(f"new {name}", (made.returncode, made.stderr), (0, ""))

    def ask(self, name: str, text: str) -> None:
        """The program in session `name` writes `text` to its terminal."""
        with (self.sb.work / f"{name}.ask").open("a", encoding="utf-8") as asked:
            asked.write(text)

    def read(self, name: str) -> bytes:
        path = self.sb.work / f"{name}.read"
        return path.read_bytes() if path.exists() else b""

    def attach(self, name: str, fault: str | None = None) -> Attached:
        env = {**self.sb.env(), "TERM": "xterm-256color"}
        if fault:
            env["BOLTTY_CONTROL_FAULT"] = fault
        client = Attached(self.sb.bins.cli, [*AGENTS, "attach", name], env)
        self.clients.append(client)
        if fault is None and not client.shows(f"{name}-is-here"):
            raise Fail(f"attach did not show {name}: {client.screen().lines()}")
        return client

    def close(self) -> None:
        for client in self.clients:
            client.close()


def keeps(client: Attached, label: str, flags: int, other: int = 0) -> None:
    """The terminal comes to have `flags` and modifyOtherKeys `other`, and still has them a moment later."""
    now = Keyboard(client.text())
    end = time.monotonic() + 5
    while (now.flags, now.other) != (flags, other) and time.monotonic() < end:
        time.sleep(0.05)
        now = Keyboard(client.text())
    if (now.flags, now.other) == (flags, other):
        time.sleep(0.2)
        now = Keyboard(client.text())
    same(f"{label}: flags and modifyOtherKeys", (now.flags, now.other), (flags, other))


def undone(client: Attached, label: str) -> None:
    """The client has ended and the terminal is as before."""
    if client.exited(8) is None:
        raise Fail(f"{label}: the client still runs")
    time.sleep(0.2)
    for shared in (False, True):
        now = Keyboard(client.text(), shared)
        kind = "one stack" if shared else "a stack per screen"
        same(f"{label}: flags on {kind}", (now.alt, now.stacks[0]), (0, [SHELL_FLAGS]))
        same(f"{label}: modifyOtherKeys", now.other, 0)
    same(f"{label}: terminal settings restored", termios.tcgetattr(client.slave) == client.before, True)


def with_rig(check: Callable[[Rig], None], config: dict[str, object] | None = None) -> Callable[..., None]:
    def run(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
        with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
            rig = Rig(sb, config)
            try:
                check(rig)
            finally:
                rig.close()

    return run


def check_k1(rig: Rig) -> None:
    rig.session("alpha")
    client = rig.attach("alpha")
    keeps(client, "nothing asked", 0)
    for asked, flags, other in (
        ("\x1b[>1u", 1, 0), ("\x1b[>31u", 9, 0), ("\x1b[<2u", 0, 0), ("\x1b[>4;2m", 0, 2), ("\x1b[>4;0m", 0, 0),
    ):  # fmt: skip
        rig.ask("alpha", asked)
        keeps(client, f"after {asked[1:]}", flags, other)


def check_k2(rig: Rig) -> None:
    rig.session("alpha")
    client = rig.attach("alpha")
    want = b""
    for asked, flags in (("", 0), ("\x1b[>1u", 1), ("\x1b[<u", 0)):
        rig.ask("alpha", asked)
        keeps(client, f"after {asked[1:]!r}", flags)
        # The terminal encodes Shift+Enter by the flags it has now.
        extended = Keyboard(client.text()).flags & 1
        client.write(b"\x1b[13;2u" if extended else b"\r")
        client.write(b"\r")
        want += (b"\x1b[13;2u" if flags else b"\r") + b"\r"
        until(lambda want=want: rig.read("alpha") == want, f"the pane read {rig.read('alpha')!r}, want {want!r}", 5)


def check_k3(rig: Rig) -> None:
    # The prefix Ctrl+Space and the key d as a terminal with these flags sends them.
    cases = {
        1: (b"\x1b[32;5u", b"d"),
        9: (b"\x1b[32;5u", b"\x1b[100u"),
    }
    for flags, (prefix, letter) in cases.items():
        name = f"flags{flags}"
        rig.session(name)
        client = rig.attach(name)
        rig.ask(name, f"\x1b[>{flags}u")
        keeps(client, name, flags)
        client.write(prefix)
        client.write(prefix)
        client.write(b"x")
        until(lambda name=name: rig.read(name).endswith(b"x"), f"{name}: x did not reach the pane", 5)
        same(f"{name}: prefix prefix x gave the pane", rig.read(name), b"\x1b[32;5ux")
        client.write(prefix)
        client.write(letter)
        undone(client, f"{name}: prefix d")
        same(f"{name}: prefix d gave the pane", rig.read(name), b"\x1b[32;5ux")
        same(f"{name}: last line", f"[detached from {name}]" in client.text(), True)


def check_k3_no_prefix(rig: Rig) -> None:
    rig.session("alpha")
    client = rig.attach("alpha")
    rig.ask("alpha", "\x1b[>1u")
    keeps(client, "no prefix", 1)
    client.write(b"\x1b[32;5u")
    until(lambda: rig.read("alpha") == b"\x1b[32;5u", "Ctrl+Space did not reach the pane", 5)
    client.write(b"\x1b[92;5u")
    undone(client, "Ctrl+\\")
    same("the pane got", rig.read("alpha"), b"\x1b[32;5u")


def check_k4(rig: Rig) -> None:
    def wanted(name: str, fault: str | None = None) -> Attached:
        rig.session(name)
        rig.ask(name, "\x1b[>1u\x1b[>4;2m")
        client = rig.attach(name, fault)
        if fault is None:
            keeps(client, name, 1, 2)
        return client

    client = wanted("detach")
    client.write(b"\x1b[32;5u")
    client.write(b"d")
    undone(client, "detach")
    client = wanted("ending")
    same("kill ending", rig.cli("kill", "ending").returncode, 0)
    undone(client, "the session ended")
    for number in (signal.SIGTERM, signal.SIGHUP, signal.SIGINT, signal.SIGQUIT):
        client = wanted(number.name.lower())
        client.process.send_signal(number)
        undone(client, number.name)
    undone(wanted("crash", "attach-crash"), "a crash of the client")
    client = wanted("lost")
    os.kill(server_pid_of(rig.sb.socket_path("agents")), signal.SIGKILL)
    undone(client, "the server killed")


def check_k5(rig: Rig) -> None:
    rig.session("alpha")
    rig.ask("alpha", "\x1b[>1u")
    client = rig.attach("alpha")
    keeps(client, "the pane", 1)
    for key, shown in ((b"s", "Sessions and panes"), (b"?", "Any key closes this.")):
        client.write(b"\x1b[32;5u")
        client.write(key)
        if not client.shows(shown):
            raise Fail(f"prefix {key.decode()} did not show {shown!r}")
        keeps(client, shown, 0)
        client.write(b"q")
        keeps(client, f"{shown} closed", 1)
    same("the pane got", rig.read("alpha"), b"")


def check_k6(rig: Rig) -> None:
    for name in ("alpha", "beta"):
        rig.session(name)
    rig.ask("alpha", "\x1b[>1u")
    client, other = rig.attach("alpha"), rig.attach("beta")
    keeps(client, "alpha", 1)
    keeps(other, "beta in the second terminal", 0)

    def switch(prefix: bytes, move: bytes, name: str) -> None:
        for keys in (prefix, b"s"):
            client.write(keys)
        if not client.shows("Sessions and panes"):
            raise Fail("prefix s showed no picker")
        for keys in (move, b"\r"):
            client.write(keys)
        if not client.shows(f"{name}-is-here"):
            raise Fail(f"the picker did not switch to {name}")

    switch(b"\x1b[32;5u", b"j", "beta")
    keeps(client, "beta", 0)
    switch(b"\x00", b"k", "alpha")
    keeps(client, "alpha again", 1)
    keeps(other, "the second terminal", 0)


def check_k7(rig: Rig) -> None:
    rig.session("alpha")
    rig.ask("alpha", "\x1b[>1u")
    client = rig.attach("alpha")
    keeps(client, "before", 1)
    same("update-server", rig.cli("update-server").returncode, 0)
    client.write(b"\x1b[13;2u")
    until(lambda: rig.read("alpha") == b"\x1b[13;2u", "Shift+Enter did not reach the pane after the update", 8)
    keeps(client, "after", 1)
    client.write(b"\x1b[32;5u")
    client.write(b"d")
    undone(client, "detach after the update")


def check_k8(rig: Rig) -> None:
    rig.session("alpha")
    client = rig.attach("alpha")
    for text in ("\x1b[>4294967295u", "\x1b[>4;9m", "\x1b[>1", "u", "\x1b[=255;1u", "\x1b[>1;2;3u", "\x1b[>99999999999999999999u"):
        rig.ask("alpha", text)
        time.sleep(0.15)
    rig.ask("alpha", "\x1b[<99u\x1b[>4;0m\r\nafter-all")
    if not client.shows("after-all"):
        raise Fail("the pane's last text did not show")
    keeps(client, "all taken back", 0)
    now = Keyboard(client.text())
    if now.most > 9 or now.strange:
        raise Fail(f"the terminal was asked for flags {now.most} and {now.strange[:4]}")
    others = [int(n or 0) for n in re.findall(r"\x1b\[>4;?([0-9]*)m", client.text())]
    if max(others, default=0) > 2:
        raise Fail(f"the terminal was asked for modifyOtherKeys {max(others)}")


def check_k3_all(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with_rig(check_k3)(work / "prefix", bins, ns)
    with_rig(check_k3_no_prefix, {"attach_prefix": "none"})(work / "none", bins, ns)


CHECKS = [
    ("K1", "only-while-wanted", with_rig(check_k1)),
    ("K2", "shift-enter", with_rig(check_k2)),
    ("K3", "prefix-still-works", check_k3_all),
    ("K4", "ways-out", with_rig(check_k4)),
    ("K5", "other-screens", with_rig(check_k5)),
    ("K6", "another-session", with_rig(check_k6)),
    ("K7", "after-an-update", with_rig(check_k7)),
    ("K8", "nothing-invented", with_rig(check_k8)),
]

# fault -> the checks it must fail, as the header says (gate-final.sh reads this map).
FAULTS = {
    "attach-keys-never": ("K1", "K2", "K3", "K4", "K5", "K6", "K7"),
    "attach-keys-always": ("K1", "K2", "K3", "K4", "K5", "K6", "K8"),
    "attach-keys-left": ("K3", "K4", "K7"),
    "attach-prefix-plain": ("K3", "K4", "K5", "K6", "K7"),
}


def main() -> int:
    parser = kit.make_arg_parser("Gate for extended keys in attached terminals")
    ns = parser.parse_args()
    return kit.run_suite("gate-attach-keys", "BOLTTY_ATTACH_KEYS_WORK", "boltty-attach-keys-", CHECKS, ns)


if __name__ == "__main__":
    sys.exit(main())
