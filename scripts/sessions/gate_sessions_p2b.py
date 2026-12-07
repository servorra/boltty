#!/usr/bin/env python3
"""Sessions P2b gate: the text client, `boltty-cli attach`, drawn in a terminal the gate owns.

Usage: gate_sessions_p2b.py --app WINDOW --server SERVER --cli CLI [--fault NAME] [--only TC1,S22] [--keep]

Every check runs on a private server (its own socket, HOME, XDG folders and config.xml). The client runs in a pty the
gate opens, 80 x 24 unless a check says otherwise, with a bare environment (TERM, HOME, PATH, XDG_CONFIG_HOME, as an
ssh login has them) and `--socket`. The gate's own reference terminal (a small VT below: cursor moves, erases, SGR
reverse and dim, the alternate screen, DEC modes, OSC/DCS/APC read to their ends) turns the client's output into a
screen and lists every sequence the client wrote. Panes run a logger that records every byte it reads as hex.

Checks (expected values fixed before the run; texts from the approved mockup and the build's contract):
  TC1  attach alpha: row 1 reverse video " alpha" ... host name and one space at the right end; rows 2-24 equal the
       server's snapshot of the 80 x 23 pane
  TC1b a pane 132 x 40 set by another client: status middle "pane 132 × 40, set by the window: top left shown",
       rows 2-24 the pane's top left 80 x 23
  TC1c an image 64 x 32 px at the pane's top left: "[image 64 × 32: shown in the Boltty window only]" there, dim
  TC1d attach_status_line bottom: the status line is row 24
  TC2  typed UTF-8, Up/Down in normal and in application cursor mode, a bracketed paste and an SGR mouse click reach
       the pane exactly (the click re-based off the status row); a click on the status row sends nothing
  TC3  leave by prefix d, the session ending, SIGTERM, SIGHUP, SIGINT, a planted panic (attach-crash) and the server
       killed: termios as before, main screen, modes 1 1000 1002 1003 1004 1005 1006 2004 off, cursor shown, the
       last line and exit status exact
  TC3b detached by `attach -d` from another terminal: "[detached from alpha: another client attached with -d]", 0
  TC4  prefix prefix: one 00 reaches the pane; prefix d: exit 0, "[detached from alpha]"
  TC5  a pane printing OSC 52, OSC 0, DCS, APC, C1 and bidi controls: the client's output holds none of them (only
       CSI sequences); the C1 and bidi characters drawn as U+FFFD
  TC6  attach from inside a window's focused pane: no client (no alternate screen written), the window switches; no
       name: exit 2 and the exact line
  TC7  bad use and no server: exit codes and lines
  S21  attach_prefix ctrl+space: TC4
  S22  attach_prefix ctrl+b: Ctrl+Space reaches the pane as 00; Ctrl+B Ctrl+B sends one 02; Ctrl+B d detaches
  S23  attach_prefix none: 00 and 02 reach the pane, Ctrl+\\ detaches and sends nothing; attach_detach_key ctrl+q:
       Ctrl+\\ reaches the pane as 1c, Ctrl+Q detaches; with a prefix set Ctrl+\\ reaches the pane; ctrl+m, ctrl+i
       are config errors with their exact texts
  S24  two splits, the right focused: focused shows the right pane ("pane 2 of 2"); picker: no pane, the picker,
       typed keys reach no pane, choosing the left shows it; prefix s: the session picker, q closes it
  S24b the keys screen (prefix ?; since 2026-12-06 it lists "[  copy mode" after s); minimal keys: "d detach · s sessions", and o and ? do nothing
  S25  forward_clipboard off: a pane's OSC 52 copy gives no OSC 52 in the client's output; on: exactly one, built by
       the client with the same data; a read request is forwarded in neither and answered by nothing
  S26  two readers of clipboard_events (the text client and an owner connection) each get all three copies
  S9c  the file turning forward_clipboard on waits for the owner's confirm (pending until then); a pane's confirm is
       refused; off applies at once
  X7   a client draining 1 KB/s while its pane floods for 30 s, a second client on the same session: client RSS
       under 100 MB; the server grows less than 16 MB more than for the same flood in a session of its own with
       no client; prefix d ends the slow client within 1 s; the second client shows a marker printed after the
       flood within 2 s
  W8   Settings > Sessions, group "Attached terminals": the six rows, their labels and segments; bad chords show
       their exact texts and write nothing; the detach key row disabled unless the prefix is none

Planted faults (BOLTTY_CONTROL_FAULT) and the checks each must fail: attach-no-restore TC3, attach-passes-output
TC5, attach-forwards-read TC5 S25, attach-clipboard-always S25, attach-prefix-sends TC4 S21 S22,
attach-detach-key-always S23, attach-picker-types S24, attach-queues-frames X7, attach-nests TC6,
clipboard-one-queue S26, clipboard-loose-from-file S9c. attach-crash only triggers TC3's crash row.

Prints "PASS Xn name" or "FAIL Xn name: why" per check, then "gate-sessions-p2b: PASS" or "... FAIL ..." (exit 1).
"""

from __future__ import annotations

import argparse
import base64
import fcntl
import json
import os
import re
import signal
import socket
import struct
import subprocess
import sys
import termios
import threading
import time
import unicodedata
import zlib
from collections.abc import Callable
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "window-chrome"))
sys.path.insert(0, str(HERE.parent))
import boltty_config_xml
from gate_processes import end_processes_under
from gate_sessions_p1 import Headless, Sessions, active_name, front, make, raw_call
from gate_sessions_p2a import in_pane
from pane_gate_kit import Expect, need, take_lock, until, wait

GATE = "gate-sessions-p2b"
HOST = socket.gethostname()
RESTORED_MODES = {1, 1000, 1002, 1003, 1004, 1005, 1006, 2004}
LOGGER = r"""
import os, sys, tty
log, setup = sys.argv[1], bytes.fromhex(sys.argv[2]) if len(sys.argv) > 2 else b""
tty.setraw(0)
os.write(1, setup)
while True:
    data = os.read(0, 4096)
    if not data:
        break
    with open(log, "a") as f:
        f.write(data.hex())
"""
KEYS_SCREEN = [
    "After Ctrl+Space",
    "",
    "  Ctrl+Space   send Ctrl+Space to the program",
    "  d            detach",
    "  s            sessions and panes",
    # Added 2026-12-06 with copy mode (P2c): the keys screen shows every key the prefix takes.
    "  [            copy mode",
    "  o  ← → ↑ ↓   the session's other panes",
    "  ?            these keys",
    "",
    "Any key closes this.",
]


# ---------------------------------------------------------------- the reference terminal


def is_control(ch: str) -> bool:
    """A character the client must never write through: C0, DEL, C1, or a bidi override or isolate."""
    code = ord(ch)
    return (
        code < 0x20
        or 0x7F <= code < 0xA0
        or ch in "\u061c\u200e\u200f"
        or 0x202A <= code <= 0x202E
        or (0x2066 <= code <= 0x2069)
    )


def cell_width(ch: str) -> int:
    if unicodedata.combining(ch):
        return 0
    return 2 if unicodedata.east_asian_width(ch) in ("W", "F") else 1


class VT:
    """The gate's reference terminal: enough of a VT to read what the client draws, and a list of every sequence."""

    def __init__(self, rows: int, cols: int) -> None:
        self.rows, self.cols = rows, cols
        self.grids = {False: self.blank(), True: self.blank()}
        self.alt = False
        self.row = self.col = 0
        self.saved = (0, 0)
        self.reverse = self.dim = False
        self.modes: set[int] = set()
        self.cursor_shown = True
        self.sequences: list[str] = []  # "CSI ?1049h", "OSC ...", "DCS", "APC", "ESC x", "C1 9b"

    def blank(self) -> list[list[tuple[str, bool, bool]]]:
        return [[(" ", False, False) for _ in range(self.cols)] for _ in range(self.rows)]

    @property
    def grid(self) -> list[list[tuple[str, bool, bool]]]:
        return self.grids[self.alt]

    def text(self, row: int) -> str:
        return "".join(c for c, _, _ in self.grid[row] if c != "")

    def lines(self) -> list[str]:
        return [self.text(r).rstrip() for r in range(self.rows)]

    def feed(self, data: str) -> None:
        i = 0
        n = len(data)
        while i < n:
            ch = data[i]
            if ch == "\x1b" and i + 1 < n:
                kind = data[i + 1]
                if kind == "[":
                    j = i + 2
                    while j < n and not ("\x40" <= data[j] <= "\x7e"):
                        j += 1
                    if j >= n:
                        return
                    self.csi(data[i + 2 : j], data[j])
                    i = j + 1
                    continue
                if kind in "]P_^X":
                    j = i + 2
                    while j < n and data[j] != "\x07" and not (data[j] == "\x1b" and j + 1 < n and data[j + 1] == "\\"):
                        j += 1
                    body = data[i + 2 : j]
                    name = {"]": "OSC", "P": "DCS", "_": "APC", "^": "PM", "X": "SOS"}[kind]
                    self.sequences.append(f"{name} {body}")
                    i = j + (1 if j < n and data[j] == "\x07" else 2)
                    continue
                self.sequences.append(f"ESC {kind}")
                if kind == "7":
                    self.saved = (self.row, self.col)
                elif kind == "8":
                    self.row, self.col = self.saved
                i += 2
                continue
            if "\x80" <= ch <= "\x9f":
                self.sequences.append(f"C1 {ord(ch):02x}")
            elif ch == "\r":
                self.col = 0
            elif ch == "\n":
                self.row = min(self.rows - 1, self.row + 1)
            elif ch == "\b":
                self.col = max(0, self.col - 1)
            elif ch >= " " and ch != "\x7f":
                self.put(ch)
            elif ch not in "\x07\x0e\x0f":
                self.sequences.append(f"C0 {ord(ch):02x}")
            i += 1

    def put(self, ch: str) -> None:
        width = cell_width(ch)
        if width == 0:
            return
        if self.col + width > self.cols:
            self.col = 0
            self.row = min(self.rows - 1, self.row + 1)
        self.grid[self.row][self.col] = (ch, self.reverse, self.dim)
        if width == 2 and self.col + 1 < self.cols:
            self.grid[self.row][self.col + 1] = ("", self.reverse, self.dim)
        self.col += width

    def csi(self, params: str, final: str) -> None:
        self.sequences.append(f"CSI {params}{final}")
        private = params.startswith("?")
        numbers = [int(p) if p.isdigit() else 0 for p in params.lstrip("?>= ").split(";")] if params else []
        first = numbers[0] if numbers else 0
        if final in "Hf":
            self.row = max(1, numbers[0] if numbers and numbers[0] else 1) - 1
            self.col = max(1, numbers[1] if len(numbers) > 1 and numbers[1] else 1) - 1
            self.row, self.col = (
                min(self.row, self.rows - 1),
                min(self.col, self.cols - 1),
            )
        elif final == "K":
            start, end = {
                0: (self.col, self.cols),
                1: (0, self.col + 1),
                2: (0, self.cols),
            }.get(first, (0, 0))
            for c in range(start, end):
                self.grid[self.row][c] = (" ", self.reverse, False)
        elif final == "J":
            span = {
                0: range(self.row + 1, self.rows),
                1: range(self.row),
                2: range(self.rows),
                3: range(0),
            }
            if first in (0, 1):
                self.csi("1" if first == 1 else "", "K")
                self.sequences.pop()
            for r in span.get(first, range(0)):
                self.grid[r] = [(" ", False, False) for _ in range(self.cols)]
        elif final == "m":
            for value in numbers or [0]:
                if value == 0:
                    self.reverse = self.dim = False
                elif value == 7:
                    self.reverse = True
                elif value == 27:
                    self.reverse = False
                elif value == 2:
                    self.dim = True
                elif value == 22:
                    self.dim = False
        elif final in "hl" and private:
            for value in numbers:
                on = final == "h"
                if value in (1049, 47, 1047):
                    if on != self.alt:
                        # 1049 saves the cursor on entering the alternate screen and puts it back on leaving.
                        if on and value == 1049:
                            self.saved_alt = (self.row, self.col)
                        elif not on and value == 1049:
                            self.row, self.col = getattr(self, "saved_alt", (self.row, self.col))
                        self.alt = on
                        if on:
                            self.grids[True] = self.blank()
                elif value == 25:
                    self.cursor_shown = on
                elif on:
                    self.modes.add(value)
                else:
                    self.modes.discard(value)
        elif final == "A":
            self.row = max(0, self.row - (first or 1))
        elif final == "B":
            self.row = min(self.rows - 1, self.row + (first or 1))
        elif final == "C":
            self.col = min(self.cols - 1, self.col + (first or 1))
        elif final == "D":
            self.col = max(0, self.col - (first or 1))
        elif final == "G":
            self.col = min(self.cols - 1, max(1, first or 1) - 1)


# ---------------------------------------------------------------- the client in a pty


class Attached:
    """`boltty-cli ARGS` in a pty of its own, its output collected (at `drain` bytes a second when given)."""

    def __init__(
        self,
        cli: Path,
        arguments: list[str],
        env: dict[str, str],
        rows: int = 24,
        cols: int = 80,
        drain: int | None = None,
    ) -> None:
        self.rows, self.cols = rows, cols
        self.master, self.slave = os.openpty()
        fcntl.ioctl(self.slave, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))
        self.before = termios.tcgetattr(self.slave)
        self.output = bytearray()
        self.lock = threading.Lock()
        slave = self.slave

        def controlling() -> None:
            fcntl.ioctl(0, termios.TIOCSCTTY, 0)

        self.process = subprocess.Popen(
            [str(cli), *arguments],
            stdin=slave,
            stdout=slave,
            stderr=slave,
            env=env,
            start_new_session=True,
            preexec_fn=controlling,  # noqa: PLW1509  (the pty must be the child's controlling terminal)
        )
        self.drain = drain
        self.reader = threading.Thread(target=self.read, daemon=True)
        self.reader.start()

    def read(self) -> None:
        while True:
            try:
                data = os.read(self.master, 1024 if self.drain else 65536)
            except OSError:
                return
            if not data:
                return
            with self.lock:
                self.output += data
            if self.drain:
                time.sleep(len(data) / self.drain)

    def write(self, data: bytes | str) -> None:
        os.write(self.master, data.encode() if isinstance(data, str) else data)
        time.sleep(0.15)

    def text(self) -> str:
        with self.lock:
            return self.output.decode("utf-8", errors="replace")

    def screen(self) -> VT:
        vt = VT(self.rows, self.cols)
        vt.feed(self.text())
        return vt

    def shows(self, needle: str, timeout: float = 5) -> bool:
        return bool(wait(lambda: any(needle in line for line in self.screen().lines()), timeout))

    def exited(self, timeout: float = 5) -> int | None:
        try:
            return self.process.wait(timeout)
        except subprocess.TimeoutExpired:
            return None

    def close(self) -> None:
        if self.process.poll() is None:
            self.process.kill()
            self.process.wait(5)
        time.sleep(0.2)
        for fd in (self.master, self.slave):
            try:
                os.close(fd)
            except OSError:
                pass


# ---------------------------------------------------------------- the suite


class Suite(Sessions):
    def __init__(self, app: Path, server: Path, cli: Path, fault: str | None, keep: bool) -> None:
        super().__init__(app, server, fault, keep, "pb")
        self.cli_path = cli

    def client_env(self, h: Headless, fault: str | None = "suite") -> dict[str, str]:
        env = {
            "TERM": "xterm-256color",
            "HOME": str(h.home),
            "PATH": "/usr/bin:/bin",
            "XDG_CONFIG_HOME": str(h.work / "config"),
            "XDG_RUNTIME_DIR": str(h.work / "run"),
            "LANG": "C.UTF-8",
        }
        planted = self.fault if fault == "suite" else fault
        if planted:
            env["BOLTTY_CONTROL_FAULT"] = planted
        return env

    def attach(self, h: Headless, *arguments: str, fault: str | None = "suite", **options: Any) -> Attached:
        return Attached(
            self.cli_path,
            ["--socket", str(h.sock), "attach", *arguments],
            self.client_env(h, fault),
            **options,
        )

    def run(self, number: str, name: str, check: Callable[[Suite, Expect], None]) -> None:
        super().run(number, name, check)
        end_processes_under([self.work])


def logger(h: Headless, name: str, setup: bytes = b"") -> tuple[str, Path]:
    """A session `name` whose pane runs the logger (after printing `setup`); its tab id and log."""
    script = h.home / "logger.py"
    script.write_text(LOGGER, encoding="utf-8")
    log = h.home / f"{name}.log"
    log.write_text("", encoding="utf-8")
    reply = raw_call(
        h.owner,
        3,
        "session_new",
        name=name,
        argv=["python3", str(script), str(log), setup.hex()],
        cwd=str(h.home),
    )
    need(reply.get("ok") is True, f"session_new {name}: {reply.get('error')}")
    time.sleep(0.8)
    return str(reply["result"]["tab_id"]), log


def printer(h: Headless, name: str, data: bytes) -> str:
    """A session `name` whose pane prints `data` and then waits."""
    blob = h.home / f"{name}.bin"
    blob.write_bytes(data)
    reply = raw_call(
        h.owner,
        3,
        "session_new",
        name=name,
        argv=["sh", "-c", f"cat {blob}; exec sleep 600"],
        cwd=str(h.home),
    )
    need(reply.get("ok") is True, f"session_new {name}: {reply.get('error')}")
    time.sleep(0.8)
    return str(reply["result"]["tab_id"])


def logged(log: Path) -> str:
    return log.read_text(encoding="utf-8")


def snapshot_rows(h: Headless, tab: str) -> tuple[int, int, list[str]]:
    snap = h.owner.call(3, "snapshot", tab_id=tab)["snapshot"]
    cols, cells = snap["cols"], snap["cells"]
    rows = ["".join(c.get("ch", " ") for c in cells[r * cols : (r + 1) * cols]) for r in range(snap["rows"])]
    return snap["rows"], cols, rows


def status_row(vt: VT, bottom: bool = False) -> int:
    return vt.rows - 1 if bottom else 0


def set_config(h: Headless, values: dict[str, Any]) -> None:
    boltty_config_xml.write(h.config_path, {"post_ai": False, **values})
    later = time.time() + 1
    os.utime(h.config_path, (later, later))
    time.sleep(0.5)


def left(a: Attached, expect: Expect, label: str, last: str, code: int | None) -> None:
    """The terminal after the client ended: termios as before, main screen, modes off, cursor shown, the last line
    and the exit status."""
    got = a.exited(8)
    if code is None:
        expect.that(got not in (None, 0), f"{label}: exit {got}, want a failure status")
    else:
        expect.equal(f"{label}: exit", got, code)
    time.sleep(0.3)
    vt = a.screen()
    expect.that(
        termios.tcgetattr(a.slave) == a.before,
        f"{label}: terminal settings not restored",
    )
    expect.that(not vt.alt, f"{label}: still on the alternate screen")
    expect.equal(f"{label}: modes left on", sorted(vt.modes & RESTORED_MODES), [])
    expect.that(vt.cursor_shown, f"{label}: cursor hidden")
    lines = [line for line in vt.lines() if line.strip()]
    expect.equal(f"{label}: last line", lines[-1] if lines else None, last)


# ---------------------------------------------------------------- checks


def tc1(suite: Suite, expect: Expect) -> None:
    with suite.headless() as h:
        (tab,) = make(h.owner, "alpha")
        h.send(tab, "clear; for i in 1 2 3 4 5; do echo row-$i; done\r")
        time.sleep(1)
        a = suite.attach(h, "alpha")
        try:
            need(a.shows("row-5"), "the client did not draw the pane")
            time.sleep(1)
            vt = a.screen()
            rows, cols, pane = snapshot_rows(h, tab)
            expect.equal("pane size", (rows, cols), (23, 80))
            status = vt.text(0)
            expect.that(status.startswith(" alpha "), f"status left: {status[:20]!r}")
            expect.that(status.endswith(f" {HOST} "), f"status right: {status[-20:]!r}")
            expect.that(
                all(rev for _, rev, _ in vt.grid[0]),
                "the status row is not all reverse video",
            )
            drawn = [vt.text(r).rstrip() for r in range(1, 24)]
            expect.equal("pane rows", drawn, [row.rstrip() for row in pane[:23]])
        finally:
            a.close()


def tc1b(suite: Suite, expect: Expect) -> None:
    with suite.headless() as h:
        (tab,) = make(h.owner, "alpha")
        a = suite.attach(h, "alpha")
        try:
            need(a.shows("alpha"), "the small client did not draw")
            # A bigger client attaches and types last, so the pane takes its size (P1's size rule).
            big = suite.attach(h, "alpha", rows=41, cols=132)
            try:
                need(big.shows("alpha"), "the big client did not draw")
                big.write("\r")
                need(
                    wait(lambda: snapshot_rows(h, tab)[:2] == (40, 132), 5),
                    f"pane not 132 x 40: {snapshot_rows(h, tab)[:2]}",
                )
                h.send(tab, "clear; printf '%0130d\\n' 7; echo top-left-$((2*3))\r")
                need(a.shows("top-left-6"), "the small client did not draw the pane")
                time.sleep(0.5)
                vt = a.screen()
                expect.that(
                    "pane 132 × 40, set by the window: top left shown" in vt.text(0),
                    f"status {vt.text(0)!r}, pane {snapshot_rows(h, tab)[:2]}",
                )
                _, _, pane = snapshot_rows(h, tab)
                expect.equal(
                    "top left",
                    [vt.text(r).rstrip() for r in range(1, 24)],
                    [row[:80].rstrip() for row in pane[:23]],
                )
            finally:
                big.close()
        finally:
            a.close()


def png(width: int, height: int) -> bytes:
    def chunk(kind: bytes, data: bytes) -> bytes:
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)

    raw = b"".join(b"\x00" + b"\xff\x00\x00" * width for _ in range(height))
    header = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")


def tc1c(suite: Suite, expect: Expect) -> None:
    with suite.headless() as h:
        image = b"\x1b[H\x1b[2J\x1b_Gf=100,a=T;" + base64.b64encode(png(64, 32)) + b"\x1b\\"
        printer(h, "alpha", image)
        a = suite.attach(h, "alpha")
        try:
            want = "[image 64 × 32: shown in the Boltty window only]"
            expect.that(a.shows(want), f"no image line: {a.screen().lines()[:3]}")
            vt = a.screen()
            expect.that(
                vt.text(1).startswith(want),
                f"the image line is not at the pane's top left: {vt.text(1)!r}",
            )
            expect.that(
                all(dim for ch, _, dim in vt.grid[1][: len(want)]),
                "the image line is not dim",
            )
        finally:
            a.close()


def tc1d(suite: Suite, expect: Expect) -> None:
    with suite.headless({"attach_status_line": "bottom"}) as h:
        (tab,) = make(h.owner, "alpha")
        h.send(tab, "clear; echo first-$((1+1))\r")
        time.sleep(1)
        a = suite.attach(h, "alpha")
        try:
            need(a.shows("first-2"), "the client did not draw")
            vt = a.screen()
            expect.that(vt.text(23).startswith(" alpha"), f"row 24: {vt.text(23)!r}")
            expect.that(
                any("first-2" in vt.text(r) for r in range(23)),
                "the pane is not above the status line",
            )
        finally:
            a.close()


def tc2(suite: Suite, expect: Expect) -> None:
    with suite.headless() as h:
        _, plain = logger(h, "plain")
        a = suite.attach(h, "plain")
        try:
            need(a.shows("plain"), "the client did not draw")
            a.write("é中")
            a.write("\x1b[A\x1b[B")
            time.sleep(0.5)
            expect.equal("UTF-8 and arrows", logged(plain), "c3a9e4b8ad1b5b411b5b42")
        finally:
            a.close()
        _, app = logger(h, "app", b"\x1b[?1h\x1b[?2004h\x1b[?1000h\x1b[?1006h")
        b = suite.attach(h, "app")
        try:
            need(b.shows("app"), "the client did not draw")
            need(
                wait(lambda: {1, 2004, 1000, 1006} <= b.screen().modes, 3),
                f"modes not passed: {b.screen().modes}",
            )
            b.write("\x1bOA\x1bOB")
            b.write("\x1b[200~paste\x1b[201~")
            b.write("\x1b[<0;10;5M")
            b.write("\x1b[<0;10;1M")
            time.sleep(0.5)
            want = "1b4f411b4f42" + "1b5b3230307e" + b"paste".hex() + "1b5b3230317e" + b"\x1b[<0;10;4M".hex()
            expect.equal("app cursor, paste and mouse", logged(app), want)
        finally:
            b.close()


def tc3(suite: Suite, expect: Expect) -> None:
    with suite.headless() as h:
        rows: list[tuple[str, Callable[[Attached], None] | None, str, int | None, str | None]] = [
            ("detach", lambda a: a.write("\x00d"), "[detached from {}]", 0, "suite"),
            ("end", None, "[session {} ended]", 0, "suite"),
            (
                "sigterm",
                lambda a: os.kill(a.process.pid, signal.SIGTERM),
                "[detached from {}: SIGTERM]",
                0,
                "suite",
            ),
            (
                "sighup",
                lambda a: os.kill(a.process.pid, signal.SIGHUP),
                "[detached from {}: SIGHUP]",
                0,
                "suite",
            ),
            (
                "sigint",
                lambda a: os.kill(a.process.pid, signal.SIGINT),
                "[detached from {}: SIGINT]",
                0,
                "suite",
            ),
            (
                "crash",
                lambda a: None,
                "[boltty-cli stopped: an internal error]",
                None,
                "attach-crash",
            ),
        ]
        for label, act, last, code, fault in rows:
            (tab,) = make(h.owner, label)
            if act is None:
                # The session ends: its only tab is closed (a finished shell's pane would stay until closed).
                act = lambda a, tab=tab: h.owner.call(1, "close_tab", tab_id=tab)
            a = suite.attach(h, label, fault=fault)
            try:
                need(a.shows(label), f"{label}: the client did not draw")
                time.sleep(0.5)
                act(a)
                left(a, expect, label, last.format(label), code)
            finally:
                a.close()
        make(h.owner, "lost")
        a = suite.attach(h, "lost")
        try:
            need(a.shows("lost"), "lost: the client did not draw")
            h.process.kill()
            left(a, expect, "lost server", "[lost the session server]", 1)
        finally:
            a.close()


def tc3b(suite: Suite, expect: Expect) -> None:
    with suite.headless() as h:
        make(h.owner, "alpha")
        a = suite.attach(h, "alpha")
        try:
            need(a.shows("alpha"), "the client did not draw")
            b = suite.attach(h, "-d", "alpha")
            try:
                need(b.shows("alpha"), "the second client did not draw")
                left(
                    a,
                    expect,
                    "detached by -d",
                    "[detached from alpha: another client attached with -d]",
                    0,
                )
            finally:
                b.close()
        finally:
            a.close()


def prefix_twice(suite: Suite, expect: Expect, config: dict[str, Any] | None = None) -> None:
    with suite.headless(config) as h:
        _, log = logger(h, "alpha")
        a = suite.attach(h, "alpha")
        try:
            need(a.shows("alpha"), "the client did not draw")
            a.write("\x00\x00")
            time.sleep(0.5)
            expect.equal("prefix twice", logged(log), "00")
            a.write("\x00d")
            left(a, expect, "prefix d", "[detached from alpha]", 0)
            expect.equal("bytes after prefix d", logged(log), "00")
        finally:
            a.close()


def tc4(suite: Suite, expect: Expect) -> None:
    prefix_twice(suite, expect)


def s21(suite: Suite, expect: Expect) -> None:
    prefix_twice(suite, expect, {"attach_prefix": "ctrl+space"})


def tc5(suite: Suite, expect: Expect) -> None:
    with suite.headless() as h:
        data = (
            b"\x1b]52;c;aGk=\x07"
            + b"\x1b]52;c;?\x07"
            + b"\x1b]0;evil\x1b[31mtitle\x07"
            + b"\x1bPq#0;2;0;0;0\x1b\\"
            + b"\x1b_Gq=2;x\x1b\\"
            + "c1\u009b31m\u009dend \u202edir\u2066iso tc5-end\r\n".encode()
        )
        tab = printer(h, "alpha", data)
        a = suite.attach(h, "alpha")
        try:
            need(a.shows("tc5-end"), "the client did not draw")
            time.sleep(0.5)
            vt = a.screen()
            foreign = [s for s in vt.sequences if not s.startswith("CSI ")]
            expect.equal("sequences that are not the client's", foreign, [])
            text = a.text()
            for ch in ("\u202e", "\u2066", "\u009b", "\u009d"):
                expect.that(ch not in text, f"U+{ord(ch):04X} written through")
            # The client draws what each cell holds, a control character as U+FFFD: the row equals the server's
            # snapshot row with every control (C0, DEL, C1, bidi override or isolate) replaced.
            index = next((i for i, line in enumerate(vt.lines()) if "tc5-end" in line), None)
            need(index is not None, "no tc5-end row")
            _, _, pane = snapshot_rows(h, tab)
            want = next((row for row in pane if "tc5-end" in row), "")
            want = "".join("\ufffd" if is_control(ch) else ch for ch in want).rstrip()
            expect.equal("the row as drawn", vt.lines()[index], want)
        finally:
            a.close()
    # A pane's own output never puts a control into a cell (the server's parser takes them), but a folder name does
    # reach the client as text: the picker draws each pane's folder. One named with ESC, BEL, C1 and bidi controls.
    with suite.headless({"attach_split_pane": "picker"}) as h:
        odd = h.home / "d\x1b]52;c;aGk=\x07\u202e\u2066\x9b2Jz"
        odd.mkdir()
        tabs = []
        for name in ("ctl", "ctl-two"):
            reply = raw_call(h.owner, 3, "session_new", name=name, argv=["sleep", "600"], cwd=str(odd))
            need(reply.get("ok") is True, f"session_new {name}: {reply.get('error')}")
            tabs.append(str(reply["result"]["tab_id"]))
        space = h.owner.call(3, "workspace_get")
        groups = []
        for group in space["groups"]:
            if group.get("name") == "ctl":
                split = {"axis": "Columns", "ratio": 0.5, "first": {"Leaf": tabs[0]}, "second": {"Leaf": tabs[1]}}
                groups.append({"layout": {"Split": split}, "focus": tabs[0], "name": "ctl"})
            elif f'"{tabs[1]}"' not in json.dumps(group["layout"]):
                groups.append({k: group[k] for k in ("layout", "focus", "name") if k in group})
        h.owner.call(3, "workspace_set", revision=space["revision"], groups=groups, active=0)
        b = suite.attach(h, "ctl")
        try:
            need(b.shows("ctl: choose a pane"), f"no pane picker: {b.screen().lines()[:4]}")
            time.sleep(0.5)
            foreign = [x for x in b.screen().sequences if not x.startswith("CSI ")]
            expect.equal("picker: sequences that are not the client's", foreign, [])
            text = b.text()
            for ch in ("\u202e", "\u2066", "\u009b", "\x07"):
                expect.that(ch not in text, f"picker: U+{ord(ch):04X} written through")
            expect.that(
                any("d\ufffd" in line for line in b.screen().lines()),
                "picker: the folder's controls not drawn as U+FFFD",
            )
        finally:
            b.close()


def tc6(suite: Suite, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical"}) as win:
        make(win.owner, "beta")
        pane = win.pane_of(0)
        front(win)
        time.sleep(1)
        status, out, err = in_pane(win.owner, pane, win.home, suite.cli_path, ["attach", "beta"], "tc6")
        expect.equal("attach beta from a pane: exit", status, 0)
        expect.that("\x1b[?1049h" not in out, "a client drew into the pane")
        expect.that(
            wait(lambda: active_name(win) == "beta", 3),
            f"the window shows {active_name(win)!r}",
        )
        status, _, err = in_pane(win.owner, pane, win.home, suite.cli_path, ["attach"], "tc6b")
        expect.equal(
            "attach with no name from a pane (bad use: the line, then the usage)",
            (status, err[:1]),
            (
                2,
                ["boltty-cli: from inside a pane, attach needs a session name: it switches this pane's window"],
            ),
        )


def tc7(suite: Suite, expect: Expect) -> None:
    with suite.headless() as h:
        make(h.owner, "alpha", "beta")
        two = suite.attach(h, "alpha", "beta")
        expect.equal("two names: exit", two.exited(5), 2)
        two.close()

        def no_terminal(name: str) -> subprocess.CompletedProcess[str]:
            return subprocess.run(
                [str(suite.cli_path), "--socket", str(h.sock), "attach", name],
                env=suite.client_env(h),
                stdin=subprocess.DEVNULL,
                capture_output=True,
                text=True,
                timeout=10,
                check=False,
            )

        # The session is looked up first, then the terminal checked: only a session that exists gets the bad use.
        done = no_terminal("alpha")
        expect.equal(
            "an existing session, not a terminal",
            (done.returncode, done.stderr.splitlines()[:1]),
            (2, ["boltty-cli: attach needs a terminal for its input and output"]),
        )
        done = no_terminal("nope")
        expect.equal(
            "no such session, not a terminal",
            (done.returncode, done.stderr.strip()),
            (1, "boltty-cli: no session named nope"),
        )
        nope = suite.attach(h, "nope")
        expect.equal("not found: exit", nope.exited(5), 1)
        expect.that(nope.shows("boltty-cli: no session named nope", 2), "not found: no line")
        nope.close()
        h.close()
        gone = suite.attach(h, "alpha")
        expect.equal("no server: exit", gone.exited(5), 1)
        expect.that(gone.shows("boltty-cli: no session named alpha", 2), "no server: no line")
        gone.close()
        done = no_terminal("alpha")
        expect.equal(
            "no server, not a terminal",
            (done.returncode, done.stderr.strip()),
            (1, "boltty-cli: no session named alpha"),
        )
        none = suite.attach(h)
        expect.equal("no server, no name: exit", none.exited(5), 1)
        expect.that(
            none.shows("boltty-cli: no sessions: no session server runs", 2),
            "no server, no name: no line",
        )
        none.close()


def s22(suite: Suite, expect: Expect) -> None:
    with suite.headless({"attach_prefix": "ctrl+b"}) as h:
        _, log = logger(h, "alpha")
        a = suite.attach(h, "alpha")
        try:
            need(a.shows("alpha"), "the client did not draw")
            a.write("\x00")
            a.write("\x02\x02")
            time.sleep(0.5)
            expect.equal("Ctrl+Space then Ctrl+B Ctrl+B", logged(log), "0002")
            a.write("\x02d")
            left(a, expect, "Ctrl+B d", "[detached from alpha]", 0)
        finally:
            a.close()


def s23(suite: Suite, expect: Expect) -> None:
    with suite.headless({"attach_prefix": "none"}) as h:
        _, log = logger(h, "alpha")
        a = suite.attach(h, "alpha")
        try:
            need(a.shows("alpha"), "the client did not draw")
            a.write("\x00\x02")
            time.sleep(0.5)
            expect.equal("none: bytes", logged(log), "0002")
            a.write("\x1c")
            left(a, expect, "none: Ctrl+\\", "[detached from alpha]", 0)
            expect.equal("none: Ctrl+\\ sends nothing", logged(log), "0002")
        finally:
            a.close()
        set_config(h, {"attach_prefix": "none", "attach_detach_key": "ctrl+q"})
        log.write_text("", encoding="utf-8")
        a = suite.attach(h, "alpha")
        try:
            need(a.shows("alpha"), "ctrl+q: the client did not draw")
            a.write("\x1c")
            time.sleep(0.5)
            expect.equal("ctrl+q: Ctrl+\\ reaches the pane", logged(log), "1c")
            a.write("\x11")
            left(a, expect, "Ctrl+Q", "[detached from alpha]", 0)
        finally:
            a.close()
        set_config(h, {"attach_prefix": "ctrl+b", "attach_detach_key": "ctrl+\\"})
        log.write_text("", encoding="utf-8")
        a = suite.attach(h, "alpha")
        try:
            need(a.shows("alpha"), "prefix set: the client did not draw")
            a.write("\x1c")
            time.sleep(0.5)
            expect.equal("prefix set: Ctrl+\\ reaches the pane", logged(log), "1c")
            expect.equal("prefix set: still attached", a.process.poll(), None)
        finally:
            a.close()
        bad = {
            "attach_detach_key": (
                "attach_detach_key must be a Ctrl chord (ctrl+ with a letter, space or \\); ctrl+i and ctrl+m are "
                "Tab and Enter"
            ),
            "attach_prefix": (
                'attach_prefix must be a Ctrl chord (ctrl+ with a letter, space or \\) or "none"; ctrl+i and ctrl+m '
                "are Tab and Enter"
            ),
        }
        for key, value in (
            ("attach_detach_key", "ctrl+m"),
            ("attach_detach_key", "ctrl+i"),
            ("attach_prefix", "ctrl+i"),
        ):
            set_config(h, {key: value})
            a = suite.attach(h, "alpha")
            try:
                code = a.exited(5)
                expect.that(code not in (None, 0), f"{key} = {value}: exit {code}")
                expect.that(bad[key] in a.text(), f"{key} = {value}: said {a.text()[-200:]!r}")
            finally:
                a.close()


def split_session(h: Headless) -> tuple[Path, Path]:
    """alpha with two panes side by side, each a logger showing its side's name; the right one focused."""
    left_tab, left_log = logger(h, "alpha", b"left-pane\r\n")
    right_tab, right_log = logger(h, "alpha-right", b"right-pane\r\n")
    space = h.owner.call(3, "workspace_get")
    groups = []
    for group in space["groups"]:
        if group.get("name") == "alpha":
            layout = {
                "Split": {
                    "axis": "Columns",
                    "ratio": 0.5,
                    "first": {"Leaf": left_tab},
                    "second": {"Leaf": right_tab},
                }
            }
            groups.append({"layout": layout, "focus": right_tab, "name": "alpha"})
        elif json.dumps(group["layout"]).find(f'"{right_tab}"') < 0:
            kept = {"layout": group["layout"], "focus": group["focus"]}
            if group.get("name"):
                kept["name"] = group["name"]
            groups.append(kept)
    h.owner.call(3, "workspace_set", revision=space["revision"], groups=groups, active=0)
    return left_log, right_log


def s24(suite: Suite, expect: Expect) -> None:
    with suite.headless() as h:
        left_log, right_log = split_session(h)
        a = suite.attach(h, "alpha")
        try:
            expect.that(a.shows("right-pane"), "focused: the right pane is not shown")
            expect.that(
                "pane 2 of 2" in a.screen().text(0),
                f"focused: status {a.screen().text(0)!r}",
            )
            a.write("\x00s")
            expect.that(a.shows("Sessions and panes", 3), "prefix s: no session picker")
            # While the session picker is open over a shown pane, typed keys reach no pane either.
            for key in ("x", "j", "k"):
                a.write(key)
            time.sleep(0.5)
            expect.equal("keys in the session picker reached a pane", (logged(left_log), logged(right_log)), ("", ""))
            a.write("q")
            time.sleep(0.5)
            expect.that(
                not any("Sessions and panes" in line for line in a.screen().lines()),
                "q did not close it",
            )
        finally:
            a.close()
        set_config(h, {"attach_split_pane": "picker"})
        for log in (left_log, right_log):
            log.write_text("", encoding="utf-8")
        b = suite.attach(h, "alpha")
        try:
            expect.that(b.shows("alpha: choose a pane"), f"picker: {b.screen().lines()[:4]}")
            expect.that(
                "2 panes: choose one" in b.screen().text(0),
                f"picker status {b.screen().text(0)!r}",
            )
            expect.that(
                not any("-pane" in line for line in b.screen().lines()),
                "picker: a pane is drawn",
            )
            b.write("x")
            b.write("j")
            b.write("k")
            time.sleep(0.5)
            expect.equal(
                "keys in the picker reached a pane",
                (logged(left_log), logged(right_log)),
                ("", ""),
            )
            # Move the chosen (reverse video) row to the first pane, then Enter.
            for _ in range(6):
                vt = b.screen()
                chosen = next(
                    (
                        r
                        for r in range(1, vt.rows)
                        if vt.text(r).strip() and all(rev for c, rev, _ in vt.grid[r] if c.strip())
                    ),
                    None,
                )
                if chosen is not None and re.match(r"\s+1\s", vt.text(chosen)):
                    break
                b.write("k" if chosen is not None and re.match(r"\s+2\s", vt.text(chosen)) else "j")
            b.write("\r")
            expect.that(
                b.shows("left-pane"),
                f"choosing the left pane did not show it: {b.screen().lines()[:8]}",
            )
        finally:
            b.close()


def s24b(suite: Suite, expect: Expect) -> None:
    with suite.headless() as h:
        _, log = logger(h, "alpha")
        a = suite.attach(h, "alpha")
        try:
            need(a.shows("alpha"), "the client did not draw")
            a.write("\x00?")
            time.sleep(0.8)
            lines = [line.rstrip() for line in a.screen().lines()]
            start = next(
                (i for i, line in enumerate(lines) if line.strip() == KEYS_SCREEN[0]),
                None,
            )
            got = (
                [line.strip() and line for line in lines[start : start + len(KEYS_SCREEN)]] if start is not None else []
            )
            expect.equal(
                "keys screen",
                [g.strip() for g in got],
                [k.strip() for k in KEYS_SCREEN],
            )
        finally:
            a.close()
        set_config(h, {"attach_prefix_keys": "minimal"})
        log.write_text("", encoding="utf-8")
        b = suite.attach(h, "alpha")
        try:
            need(b.shows("alpha"), "minimal: the client did not draw")
            b.write("\x00")
            expect.that(
                "d detach · s sessions" in b.screen().text(0),
                f"minimal status {b.screen().text(0)!r}",
            )
            expect.that("? keys" not in b.screen().text(0), "minimal status names ?")
            b.write("?")
            time.sleep(0.5)
            expect.that(
                not any(KEYS_SCREEN[0] in line for line in b.screen().lines()),
                "minimal: ? opened the keys",
            )
            b.write("\x00o")
            time.sleep(0.5)
            expect.equal("minimal: bytes from ? and o", logged(log), "")
        finally:
            b.close()


def osc52_count(text: str, data: str) -> int:
    return text.count(f"\x1b]52;c;{data}\x07")


def s25(suite: Suite, expect: Expect) -> None:
    copy = b"\x1b]52;c;cGFzdGU=\x07"
    read = b"\x1b]52;c;?\x07"
    for on in (False, True):
        label = "on" if on else "off"
        with suite.headless({"attach_forward_clipboard": on} if on else None) as h:
            if on:
                raw_call(h.owner, 3, "pane_commands_confirm", forward_clipboard=True)
                need(
                    h.owner.call(3, "pane_commands_state").get("forward_clipboard") is True,
                    "forward not on",
                )
            # The pane copies and asks to read once the client is attached, then logs whatever comes back.
            script = h.home / "copier.sh"
            script.write_text(
                f"sleep 3; printf '{copy.decode().replace(chr(27), '\\033').replace(chr(7), '\\007')}"
                f"{read.decode().replace(chr(27), '\\033').replace(chr(7), '\\007')}copied-%s\\n' $((2+2));"
                f" exec python3 {h.home / 'logger.py'} {h.home / 'back.log'}\n",
                encoding="utf-8",
            )
            (h.home / "logger.py").write_text(LOGGER, encoding="utf-8")
            (h.home / "back.log").write_text("", encoding="utf-8")
            reply = raw_call(
                h.owner,
                3,
                "session_new",
                name="alpha",
                argv=["sh", str(script)],
                cwd=str(h.home),
            )
            need(reply.get("ok") is True, f"session_new: {reply.get('error')}")
            a = suite.attach(h, "alpha")
            try:
                need(a.shows("copied-4", 10), f"{label}: the copy did not run")
                time.sleep(1.5)
                text = a.text()
                expect.equal(
                    f"{label}: OSC 52 copies in the client's output",
                    osc52_count(text, "cGFzdGU="),
                    1 if on else 0,
                )
                expect.equal(
                    f"{label}: read requests in the client's output",
                    text.count("\x1b]52;c;?"),
                    0,
                )
                expect.equal(
                    f"{label}: written back to the pane",
                    logged(h.home / "back.log"),
                    "",
                )
            finally:
                a.close()


def s26(suite: Suite, expect: Expect) -> None:
    with suite.headless({"attach_forward_clipboard": True}) as h:
        raw_call(h.owner, 3, "pane_commands_confirm", forward_clipboard=True)
        blob = h.home / "three.sh"
        blob.write_text(
            "sleep 3; for d in b25lCg== dHdvCg== dGhyZWUK; do printf '\\033]52;c;%s\\007' $d; sleep 0.3; done;"
            " echo three-$((1+2)); exec sleep 600\n",
            encoding="utf-8",
        )
        reply = raw_call(
            h.owner,
            3,
            "session_new",
            name="alpha",
            argv=["sh", str(blob)],
            cwd=str(h.home),
        )
        need(reply.get("ok") is True, f"session_new: {reply.get('error')}")
        tab = str(reply["result"]["tab_id"])
        a = suite.attach(h, "alpha")
        try:
            need(a.shows("alpha"), "the client did not draw")
            first = h.owner.call(3, "clipboard_events", tab_id=tab, write=True, read=False)
            del first
            need(a.shows("three-3", 10), "the copies did not run")
            time.sleep(1)
            # Each call returns what is waiting; read until a call brings nothing new.
            found = ""
            for _ in range(6):
                events = h.owner.call(3, "clipboard_events", tab_id=tab, write=True, read=False)
                more = json.dumps(events)
                if not any(d in more for d in ("b25lCg==", "dHdvCg==", "dGhyZWUK")):
                    break
                found += more
            expect.equal(
                "the owner's reader got",
                [d for d in ("b25lCg==", "dHdvCg==", "dGhyZWUK") if d in found],
                ["b25lCg==", "dHdvCg==", "dGhyZWUK"],
            )
            text = a.text()
            expect.equal(
                "the client got",
                [d for d in ("b25lCg==", "dHdvCg==", "dGhyZWUK") if osc52_count(text, d) == 1],
                ["b25lCg==", "dHdvCg==", "dGhyZWUK"],
            )
        finally:
            a.close()


def s9c(suite: Suite, expect: Expect) -> None:
    with suite.headless() as h:
        state = h.owner.call(3, "pane_commands_state")
        expect.equal(
            "start",
            (state.get("forward_clipboard"), state.get("forward_clipboard_pending")),
            (False, False),
        )
        set_config(h, {"attach_forward_clipboard": True})
        until(
            lambda: h.owner.call(3, "pane_commands_state").get("forward_clipboard_pending"),
            "the server reads it",
            10,
        )
        state = h.owner.call(3, "pane_commands_state")
        expect.equal(
            "edited to on",
            (state.get("forward_clipboard"), state.get("forward_clipboard_pending")),
            (False, True),
        )
        (tab,) = make(h.owner, "pane")
        script = h.home / "confirm.py"
        out = h.home / "confirm.json"
        script.write_text(
            "import json,os,socket\ns=socket.socket(socket.AF_UNIX); s.connect(os.environ['BOLTTY_SOCKET'])\n"
            "s.sendall((json.dumps({'v':3,'id':'1','op':'pane_commands_confirm','forward_clipboard':True})+'\\n').encode())\n"
            f"open({str(out)!r},'w').write(s.makefile('rb').readline().decode())\n",
            encoding="utf-8",
        )
        h.send(tab, f"python3 {script}\r")
        until(lambda: out.exists() and out.read_text(), "the pane's confirm", 10)
        expect.equal(
            "a pane's confirm",
            (json.loads(out.read_text()).get("error") or {}).get("code"),
            "permission_denied",
        )
        expect.equal(
            "still off",
            h.owner.call(3, "pane_commands_state").get("forward_clipboard"),
            False,
        )
        raw_call(h.owner, 3, "pane_commands_confirm", forward_clipboard=True)
        state = h.owner.call(3, "pane_commands_state")
        expect.equal(
            "owner's confirm",
            (state.get("forward_clipboard"), state.get("forward_clipboard_pending")),
            (True, False),
        )
        set_config(h, {"attach_forward_clipboard": False})
        expect.that(
            wait(
                lambda: h.owner.call(3, "pane_commands_state").get("forward_clipboard") is False,
                5,
            ),
            "off from the file did not apply at once",
        )


def rss(pid: int) -> int:
    for line in Path(f"/proc/{pid}/status").read_text().splitlines():
        if line.startswith("VmRSS:"):
            return int(line.split()[1]) * 1024
    return 0


def x7(suite: Suite, expect: Expect) -> None:
    with suite.headless() as h:
        # The baseline: the same 30 s flood in a fresh session of its own with no client, the server's growth B. The
        # clients' flood below then starts from an empty pane too, so the two growths compare.
        (base,) = make(h.owner, "base")
        time.sleep(1)
        before = rss(h.pid)
        h.send(base, "yes flood-line-of-text\r")
        time.sleep(30)
        baseline = rss(h.pid) - before
        h.send(base, "\x03")
        time.sleep(2)
        (tab,) = make(h.owner, "alpha")
        slow = suite.attach(h, "alpha", drain=1024)
        other = suite.attach(h, "alpha")
        try:
            need(other.shows("alpha"), "the second client did not draw")
            time.sleep(1)
            server_before = rss(h.pid)
            h.send(tab, "yes flood-line-of-text\r")
            peak = 0
            for _ in range(30):
                time.sleep(1)
                peak = max(peak, rss(slow.process.pid))
            server_after = rss(h.pid)
            h.send(tab, "\x03")
            time.sleep(0.5)
            h.send(tab, "clear; echo x7-mark-$((6*7))\r")
            expect.that(peak < 100 << 20, f"the slow client used {peak >> 20} MB")
            growth = server_after - server_before
            expect.that(
                growth - baseline < 16 << 20,
                f"with the clients the server grew {growth >> 20} MB, alone {baseline >> 20} MB: "
                f"{(growth - baseline) >> 20} MB more",
            )
            expect.that(
                other.shows("x7-mark-42", 2),
                "the second client did not show the marker within 2 s",
            )
            started = time.monotonic()
            os.write(slow.master, b"\x00d")
            code = slow.exited(1.5)
            took = time.monotonic() - started
            expect.that(code == 0 and took <= 1.0, f"prefix d: exit {code} after {took:.2f} s")
        finally:
            slow.close()
            other.close()


ATTACH_ROWS = [
    ("attach_prefix", "Prefix in an attached terminal"),
    ("attach_detach_key", "Detach key without a prefix"),
    ("attach_split_pane", "Attaching to splits shows"),
    ("attach_status_line", "Status line"),
    ("attach_prefix_keys", "Keys after the prefix"),
    ("attach_forward_clipboard", "Pass copies to the outer terminal"),
]
SEGMENTS = {
    "attach_split_pane": ["Last focused pane", "Picker first"],
    "attach_status_line": ["Top", "Bottom"],
    "attach_prefix_keys": ["tmux's", "Fewer"],
}


def type_into(win: Any, field: dict, text: str) -> None:
    win.click_control(field)
    win.key("ctrl+a")
    win.type(text)
    win.key("Return")
    time.sleep(0.8)


def banner(win: Any) -> str:
    line = win.landmark_lines("error-banner").get(0) or {}
    return str(line.get("text") or "") if any(line.get("box", [0, 0, 0, 0])[2:]) else ""


def w8(suite: Suite, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical"}) as win:
        win.open_settings("Sessions")
        places = {}
        for key, title in ATTACH_ROWS:
            row = win.settings_row(key)
            if not expect.that(row is not None, f"no {key} row"):
                continue
            places[key] = row[0].get("index")
            drawn = (win.landmark_lines("settings-row-title").get(row[0].get("index")) or {}).get("text")
            expect.equal(f"{key}: title", drawn, title)
            if key in SEGMENTS:
                labels = [str(c.get("label")) for c in row[1] if c.get("kind") == "segment"]
                expect.equal(f"{key}: segments", labels, SEGMENTS[key])
        expect.equal(
            "row order",
            sorted(places, key=lambda k: places[k]),
            [k for k, _ in ATTACH_ROWS if k in places],
        )
        labels = json.dumps(
            list(win.landmark_lines("settings-group-label").values()),
            ensure_ascii=False,
        )
        expect.that("Attached terminals" in labels, "no group label Attached terminals")
        detach = win.settings_row("attach_detach_key")
        field = next((c for c in (detach[1] if detach else []) if c.get("kind") == "field"), None)
        expect.that(
            field is not None and field.get("enabled") is False,
            "the detach key row is not disabled",
        )
        prefix = need(win.settings_row("attach_prefix"), "no prefix row")
        pfield = need(
            next((c for c in prefix[1] if c.get("kind") == "field"), None),
            "no prefix field",
        )
        # A bad chord is refused with its row named and the reason; nothing is written. ctrl+m and ctrl+i are named as
        # the Enter and Tab a terminal sends; a chord that is not one gets the row's general rule.
        type_into(win, pfield, "ctrl+m")
        said = banner(win)
        expect.that(
            said.startswith("Prefix in an attached terminal: ") and "ctrl+m" in said and "Enter" in said,
            f"ctrl+m: {said!r}",
        )
        pfield = next(
            c for c in need(win.settings_row("attach_prefix"), "no prefix row")[1] if c.get("kind") == "field"
        )
        type_into(win, pfield, "alt+x")
        expect.equal(
            "a chord that is not one",
            banner(win),
            "Prefix in an attached terminal: Takes Ctrl with a letter, Space or \\, or none.",
        )
        expect.that("attach_prefix" not in win.config_values(), "a bad prefix was written")
        pfield = next(
            c for c in need(win.settings_row("attach_prefix"), "no prefix row")[1] if c.get("kind") == "field"
        )
        type_into(win, pfield, "none")
        expect.that(
            wait(lambda: win.config_values().get("attach_prefix") == "none", 3),
            "none was not written",
        )
        detach = need(win.settings_row("attach_detach_key"), "no detach row")
        dfield = need(
            next((c for c in detach[1] if c.get("kind") == "field"), None),
            "no detach field",
        )
        expect.that(
            dfield.get("enabled") is True,
            "the detach key row stays disabled with the prefix none",
        )
        type_into(win, dfield, "ctrl+i")
        said = banner(win)
        expect.that(
            said.startswith("Detach key without a prefix: ") and "ctrl+i" in said and "Tab" in said,
            f"ctrl+i: {said!r}",
        )
        expect.that("attach_detach_key" not in win.config_values(), "a bad detach key was written")
        type_into(win, dfield, "ctrl+q")
        expect.that(
            wait(lambda: win.config_values().get("attach_detach_key") == "ctrl+q", 3),
            "ctrl+q not written",
        )
        status = need(win.settings_row("attach_status_line"), "no status row")
        bottom = next((c for c in status[1] if c.get("label") == "Bottom"), None)
        if expect.that(bottom is not None, "no Bottom segment"):
            win.click_control(bottom)
            expect.that(
                wait(lambda: win.config_values().get("attach_status_line") == "bottom", 3),
                "bottom not written",
            )


CHECKS: dict[str, tuple[str, Callable[[Suite, Expect], None]]] = {
    "TC1": ("grid", tc1),
    "TC1b": ("clipped", tc1b),
    "TC1c": ("image-line", tc1c),
    "TC1d": ("status-bottom", tc1d),
    "TC2": ("input-bytes", tc2),
    "TC3": ("terminal-restored", tc3),
    "TC3b": ("detached-by-d", tc3b),
    "TC4": ("prefix-twice", tc4),
    "TC5": ("only-own-sequences", tc5),
    "TC6": ("no-nesting", tc6),
    "TC7": ("bad-use", tc7),
    "S21": ("prefix-default", s21),
    "S22": ("prefix-ctrl-b", s22),
    "S23": ("no-prefix", s23),
    "S24": ("splits", s24),
    "S24b": ("keys-screen", s24b),
    "S25": ("clipboard-forward", s25),
    "S26": ("clipboard-per-client", s26),
    "S9c": ("clipboard-loosen", s9c),
    "X7": ("slow-reader", x7),
    "W8": ("settings-rows", w8),
}
# Each planted fault (BOLTTY_CONTROL_FAULT) and the checks it must fail; every other check passes under it.
FAULTS: dict[str, list[str]] = {
    "attach-no-restore": ["TC3"],
    "attach-passes-output": ["TC5"],
    "attach-forwards-read": ["TC5", "S25"],
    "attach-clipboard-always": ["S25"],
    "attach-prefix-sends": ["TC4", "S21", "S22"],
    "attach-detach-key-always": ["S23"],
    "attach-picker-types": ["S24"],
    "attach-queues-frames": ["X7"],
    "attach-nests": ["TC6"],
    "clipboard-one-queue": ["S26"],
    "clipboard-loose-from-file": ["S9c"],
}
# A trigger, not a proof: it only makes TC3's crash row panic (TC3 runs it for that row itself).
TRIGGERS = ("attach-crash",)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--app", required=True, help="the window program")
    parser.add_argument("--server", required=True, help="the boltty-server program")
    parser.add_argument("--cli", required=True, help="the boltty-cli program")
    parser.add_argument("--fault", choices=[*FAULTS, *TRIGGERS])
    parser.add_argument("--only", help="comma-separated check numbers")
    parser.add_argument("--keep", action="store_true")
    arguments = parser.parse_args()
    wanted = arguments.only.split(",") if arguments.only else list(CHECKS)
    if unknown := [number for number in wanted if number not in CHECKS]:
        parser.error(f"unknown checks: {unknown}")
    take_lock(Path(__file__).resolve(), sys.argv[1:])
    paths = {name: Path(getattr(arguments, name)).resolve() for name in ("app", "server", "cli")}
    for name, path in paths.items():
        if not path.is_file():
            print(f"{GATE}: FAIL no {name} binary at {path}")
            return 1
    if arguments.fault:
        os.environ["BOLTTY_CONTROL_FAULT"] = arguments.fault
    suite = Suite(paths["app"], paths["server"], paths["cli"], arguments.fault, arguments.keep)
    for number in wanted:
        name, check = CHECKS[number]
        suite.run(number, name, check)
    return suite.finish(GATE)


if __name__ == "__main__":
    sys.exit(main())
