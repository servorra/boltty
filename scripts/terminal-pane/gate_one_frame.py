#!/usr/bin/env python3
"""Gate: a program's redraw is told to windows once and whole, and output held back for one always shows (F1 to F13).

Usage:
  gate_one_frame.py --server SERVER [--old-server SERVER] [--fault NAME] [--only F1,F5b] [--keep]

A marked redraw lies between ESC [ ? 2026 h and ESC [ ? 2026 l (a synchronized update): the terminal holds it back until
its end. A window learns that a pane changed from a reply of `window_changes` (a notice here) and then reads the screen;
the gate does the same on a connection of its own, on a private server without a window. A stand-in program writes given
bytes at given times and logs when (the monotonic clock, the same for every process), or a redraw of 46 rows of 160
columns, about 12 KB in one write, with the redraw's number in every row: a screen with two numbers is half-drawn.

Checks, expected results fixed before the run:
  F1   marked         200 marked redraws, 20 ms apart: no half-drawn screen, at most 201 notices, the last redraw on screen.
  F2   marked-cut     20 marked redraws with the output fed byte by byte (BOLTTY_GATE_FEED_CHUNK=1) and in pieces of 7:
                      no half-drawn screen, at most 21 notices, the last redraw on screen.
  F3   unmarked       200 redraws without marks: at most 210 notices, at most 2 half-drawn screens, the last on screen.
  F4   paused         a redraw without marks whose program sleeps 100 ms in its middle: the first half is told within 30 ms.
  F5   open           ESC[?2026h, OPEN and no end, from a program in a shell: OPEN shows 150 to 400 ms after it was
                      written, and `echo` typed in that shell then shows its output.
  F5b  begun-again    ESC[?2026h, OPEN, then ESC[?2026h every 100 ms for 1 s: OPEN shows 150 to 400 ms after the first.
  F5c  ended-pane     F5 as the pane's own program, which exits at once: OPEN is on the ended pane's screen.
  F6   late-end       F5, the end mark 1 s later, then LATER: OPEN is there once, and LATER below it.
  F7   before-shown   BEFORE and an open marked redraw in one write: BEFORE shows within 50 ms, the held part not before
                      150 ms and within 400 ms.
  F8   shell-marks    a command's end (OSC 133 D with status 3) inside a marked redraw that ends, and inside one that does
                      not: the block is listed with its command and status 3 in both.
  F9   flood          short lines without a pause for 5 s: at least 20 notices in every second, the last line on screen
                      within 100 ms after the end.
  F10  update         the server is updated (update_server) while a marked redraw is open: OPEN shows at most 400 ms after
                      the new server answers, and what the program writes later shows.
  F11  echo           300 keys, one every 50 ms, to a program that echoes them raw, from `input` to the notice, on this
                      server and --old-server in turns: 300 notices; the median at most 1 ms and the 95th percentile at
                      most 3 ms above the old server's.
  F12  over-the-buffer  an open marked redraw of 2.2 MiB, more than the parser holds back: its last line shows within
                      400 ms after it was written, and so does what the program writes next.
  F13  back-to-back   a marked redraw that ends and the begin of another in one write: the first shows within 50 ms, the
                      second not before 150 ms and within 400 ms.

Planted faults (BOLTTY_CONTROL_FAULT, in the server) and the checks each must fail are in FAULTS below.

Prints "PASS Fn name" or "FAIL Fn name: why", then "gate-one-frame: PASS" (exit 0) or "gate-one-frame: FAIL Fn ..."
(exit 1). F4, F7, F9, F11 and F13 have limits under 150 ms, so the gate runs alone.
"""

from __future__ import annotations

import argparse
import json
import re
import shutil
import statistics
import sys
import tempfile
import time
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
for _folder in (HERE.parent, HERE.parent / "window-chrome", HERE.parent / "sessions"):
    if str(_folder) not in sys.path:
        sys.path.insert(0, str(_folder))

from boltty_gate_app import pin_binaries
from gate_restore import Server
from pane_gate_kit import Expect, Fail, need, wait

BEGIN, END = "\x1b[?2026h", "\x1b[?2026l"
ROWS, COLS = 46, 160
HELD_FROM, HELD_TO = 0.150, 0.400
STAND_IN = r'''#!/usr/bin/python3
"""play FILE: writes FILE's [pause, text] steps. redraws KIND COUNT PAUSE. status COUNT PAUSE. half. flood SECONDS. echo. Logs to $STAND_LOG."""
import json, os, sys, time, tty

def log(word):
    with open(os.environ["HOME"] + "/stand.log", "a") as file:
        file.write(f"{time.monotonic():.6f} {word}\n")

def write(data):
    while data:
        data = data[os.write(1, data):]

def redraw(number):
    words = lambda r: "".join(f"\x1b[{30 + (number + r + w) % 8}m" * (w % 3 == 0) + f"#{number:03d} " for w in range(31))
    return "\x1b[H" + "\r\n".join(words(r) + "\x1b[0m\x1b[K" for r in range(46))

kind = sys.argv[1]
if kind == "play":
    for number, (pause, text) in enumerate(json.load(open(sys.argv[2]))):
        time.sleep(pause)
        data = text.encode()
        log(f"step-{number}")
        write(data)
        log(f"done-{number}")
elif kind == "redraws":
    begin, end = (b"\x1b[?2026h", b"\x1b[?2026l") if sys.argv[2] == "marked" else (b"", b"")
    write(b"\x1b[?25l\x1b[2J")
    time.sleep(1)
    log("begin")
    for number in range(1, int(sys.argv[3]) + 1):
        write(begin + redraw(number).encode() + end)
        time.sleep(float(sys.argv[4]))
    log("end")
    time.sleep(60)
elif kind == "status":
    write(b"\x1b[?25l\x1b[2J" + redraw(1).encode())
    time.sleep(1)
    log("begin")
    for number in range(1, int(sys.argv[2]) + 1):
        write(f"\x1b[20;3H\x1b[36m* working {number}\x1b[0m\x1b[K".encode())
        time.sleep(float(sys.argv[3]))
    log("end")
    time.sleep(60)
elif kind == "half":
    data = redraw(7).encode()
    write(b"\x1b[?25l\x1b[2J")
    time.sleep(1)
    log("first")
    write(data[: len(data) // 2])
    time.sleep(0.1)
    write(data[len(data) // 2 :])
    time.sleep(60)
elif kind == "flood":
    time.sleep(1)
    log("begin")
    stop, number = time.monotonic() + float(sys.argv[2]), 0
    while time.monotonic() < stop:
        write("".join(f"line {number + i}\r\n" for i in range(64)).encode())
        number += 64
    write(b"flood-over\r\n")
    log("end")
    time.sleep(60)
elif kind == "echo":
    tty.setraw(0)
    write(b"ready")
    while (key := os.read(0, 64)) != b"q":
        write(key)
'''


class Eye:
    """What a window sees of a pane: the screen, read after each notice."""

    def __init__(self, server: Server, tab: str, quick: bool = False) -> None:
        """`quick` reads the screen's text instead of its cells: a large screen's cells take this program longer than
        the pause between two redraws, and it would look in the middle of the next. The text has a word's last letter
        masked, so it is only for the rows' beginnings."""
        self.conn, self.tab, self.quick = server.attach(f"eye-{tab}"), tab, quick
        self.after = self.conn.call(3, "window_changes", tab_id=tab, after=0, timeout_ms=0)["revision"]
        self.seen: list[tuple[float, list[str]]] = []

    def look(self, timeout: float = 0.25) -> bool:
        """Waits for a notice; with one, keeps when it came and the screen read after it."""
        reply = self.conn.call(3, "window_changes", tab_id=self.tab, after=self.after, timeout_ms=int(timeout * 1000))
        self.after = reply["revision"]
        if not reply["changed"]:
            return False
        now = time.monotonic()
        self.seen.append((now, self.screen()))
        return True

    def screen(self) -> list[str]:
        if self.quick:
            lines = self.conn.call(4, "screen", tab_id=self.tab, history_offset=0, history_limit=1)["lines"]
            return [line if isinstance(line, str) else line.get("text", "") for line in lines]
        snap = self.conn.call(3, "snapshot", tab_id=self.tab)["snapshot"]
        cells, cols = snap["cells"], snap["cols"]
        return [
            "".join(c.get("ch", " ") for c in cells[r * cols : (r + 1) * cols]).rstrip() for r in range(snap["rows"])
        ]

    def until(self, true: Callable[[list[str]], bool], seconds: float) -> float | None:
        """When the first screen came for which `true` holds; None after `seconds` without one."""
        end = time.monotonic() + seconds
        at = 0
        while True:
            for when, rows in self.seen[at:]:
                if true(rows):
                    return when
            at = len(self.seen)
            if time.monotonic() > end:
                return None
            self.look(min(0.25, max(0.01, end - time.monotonic())))

    def shows(self, text: str, seconds: float = 3) -> float | None:
        return self.until(lambda rows: text in rows, seconds)


class Pane:
    """A pane of `server` with the stand-in, as the pane's own program or typed into a shell."""

    def __init__(self, server: Server, *words: str, shell: bool = False, size: tuple[int, int] = (24, 80)) -> None:
        self.server, self.log = server, server.home / "stand.log"
        self.log.unlink(missing_ok=True)
        if shell:
            self.tab = server.shell(server.home, rows=size[0], cols=size[1])
            self.eye = Eye(server, self.tab)
            server.type(self.tab, f"stand-in {' '.join(words)}\r")
            return
        assert server.owner
        self.tab = server.owner.call(1, "open_tab", rows=size[0], cols=size[1], allow_agent=False)["tab_id"]
        self.eye = Eye(server, self.tab, quick=size == (ROWS, COLS))
        argv = [str(server.folder / "bin/stand-in"), *words]
        server.owner.call(1, "run", tab_id=self.tab, argv=argv, cwd=str(server.home))

    def logged(self, word: str, seconds: float = 10) -> float:
        """When the stand-in logged `word`."""

        def found() -> float | None:
            lines = self.log.read_text().splitlines() if self.log.exists() else []
            return next((float(line.split()[0]) for line in lines if line.endswith(f" {word}")), None)

        end = time.monotonic() + seconds
        while (when := found()) is None:
            need(time.monotonic() < end, f"the stand-in never logged {word}")
            time.sleep(0.002)
        return when


class Suite:
    def __init__(self, args: argparse.Namespace) -> None:
        self.work = Path(tempfile.mkdtemp(prefix="of-"))
        self.work.chmod(0o700)
        self.fault, self.count = args.fault, 0
        self.program = pin_binaries([Path(args.server)], self.work / "pin")[0]
        self.old = pin_binaries([Path(args.old_server)], self.work / "old")[0] if args.old_server else None

    @contextmanager
    def server(self, program: Path | None = None, **env: str) -> Iterator[Server]:
        self.count += 1
        folder = self.work / str(self.count)
        folder.mkdir(mode=0o700)
        folder.chmod(0o700)
        fault = None if program else self.fault
        server = Server(program or self.program, folder, fault, {"restore_layout": False}, env=env)
        (folder / "bin").mkdir()
        stand_in = folder / "bin/stand-in"
        stand_in.write_text(STAND_IN, encoding="utf-8")
        stand_in.chmod(0o755)
        try:
            yield server.start()
        finally:
            server.close()


def play(server: Server, *steps: tuple[float, str], shell: bool = False) -> Pane:
    """The stand-in writing `steps`, each a pause and a text; the pane's own program waits half a second first."""
    script = server.home / "steps.json"
    script.write_text(json.dumps(steps), encoding="utf-8")
    return Pane(server, "play", str(script), shell=shell)


def within(expect: Expect, what: str, seen: float | None, since: float, low: float, high: float) -> None:
    if seen is None:
        expect.that(False, f"{what} never showed")
        return
    expect.that(
        low <= seen - since <= high,
        f"{what} after {(seen - since) * 1000:.0f} ms, want {low * 1000:.0f} to {high * 1000:.0f}",
    )


def redraws(expect: Expect, server: Server, kind: str, count: int, notices: int, half: int, label: str = "") -> None:
    pane = Pane(server, "redraws", kind, str(count), "0.02", size=(ROWS, COLS))
    last = f"#{count:03d}"
    numbers = lambda rows: {row[:4] for row in rows}
    pane.eye.until(lambda rows: numbers(rows) == {last}, 30 + count * 0.1)
    # Nothing more may come once the last redraw is there.
    end = time.monotonic() + 0.7
    while time.monotonic() < end:
        pane.eye.look(0.1)
    screens = [numbers(rows) for _, rows in pane.eye.seen]
    drawn = [found for found in screens if any(number.startswith("#") for number in found)]
    torn = sum(1 for found in drawn if len(found) > 1)
    print(f"measured {label or kind}: {count} redraws, {len(drawn)} notices, {torn} half-drawn", flush=True)
    expect.that(torn <= half, f"{label}{torn} half-drawn screens, want at most {half}")
    expect.that(len(drawn) <= notices, f"{label}{len(drawn)} notices, want at most {notices}")
    expect.that(
        bool(drawn) and drawn[-1] == {last}, f"{label}the last screen holds {sorted(drawn[-1])[:3] if drawn else []}"
    )


def f1(suite: Suite, expect: Expect) -> None:
    with suite.server() as server:
        redraws(expect, server, "marked", 200, 201, 0)


def f2(suite: Suite, expect: Expect) -> None:
    for piece in ("1", "7"):
        with suite.server(BOLTTY_GATE_FEED_CHUNK=piece) as server:
            redraws(expect, server, "marked", 20, 21, 0, f"in pieces of {piece}: ")


def f3(suite: Suite, expect: Expect) -> None:
    with suite.server() as server:
        redraws(expect, server, "unmarked", 200, 210, 2)


def f4(suite: Suite, expect: Expect) -> None:
    with suite.server() as server:
        pane = Pane(server, "half", size=(ROWS, COLS))
        first = pane.eye.until(lambda rows: rows[0].startswith("#007"), 5)
        within(expect, "the first half", first, pane.logged("first"), 0, 0.030)
        expect.that(
            pane.eye.until(lambda rows: rows[-1].startswith("#007"), 3) is not None, "the second half never showed"
        )


def f5(suite: Suite, expect: Expect) -> None:
    with suite.server() as server:
        pane = play(server, (0.3, f"{BEGIN}OPEN\r\n"), shell=True)
        within(expect, "OPEN", pane.eye.shows("OPEN"), pane.logged("step-0"), HELD_FROM, HELD_TO)
        server.type(pane.tab, "echo later-$((40+2))\r")
        expect.that(pane.eye.shows("later-42") is not None, "a later command's output never showed")


def f5b(suite: Suite, expect: Expect) -> None:
    with suite.server() as server:
        pane = play(server, (0.5, f"{BEGIN}OPEN\r\n"), *[(0.1, BEGIN)] * 10, (60, ""))
        within(expect, "OPEN", pane.eye.shows("OPEN"), pane.logged("step-0"), HELD_FROM, HELD_TO)


def f5c(suite: Suite, expect: Expect) -> None:
    with suite.server() as server:
        pane = play(server, (0.5, f"{BEGIN}OPEN\r\n"))
        expect.that(pane.eye.shows("OPEN") is not None, "OPEN never showed")
        time.sleep(0.5)
        expect.that("OPEN" in server.screen(pane.tab)[0], "OPEN is not on the ended pane's screen")


def f6(suite: Suite, expect: Expect) -> None:
    with suite.server() as server:
        pane = play(server, (0.5, f"{BEGIN}OPEN\r\n"), (1.0, END), (0.1, "LATER\r\n"), (60, ""))
        within(expect, "OPEN", pane.eye.shows("OPEN"), pane.logged("step-0"), HELD_FROM, HELD_TO)
        expect.that(pane.eye.shows("LATER") is not None, "LATER never showed")
        expect.equal("the screen", [row for row in server.screen(pane.tab)[0] if row], ["OPEN", "LATER"])


def held_part(expect: Expect, server: Server, text: str, first: str, held: str) -> None:
    """`text` in one write: `first` shows at once, `held` with the limit."""
    pane = play(server, (0.5, text), (60, ""))
    shown, late = pane.eye.shows(first), pane.eye.shows(held)
    wrote = pane.logged("step-0")
    within(expect, first, shown, wrote, 0, 0.050)
    within(expect, held, late, wrote, HELD_FROM, HELD_TO)


def f7(suite: Suite, expect: Expect) -> None:
    with suite.server() as server:
        held_part(expect, server, f"BEFORE\r\n{BEGIN}HELD\r\n", "BEFORE", "HELD")


def f8(suite: Suite, expect: Expect) -> None:
    prompt = "\x1b]133;A\x07$ \x1b]133;B\x07ls\r\n\x1b]133;C\x07"
    for name, end in (("one that ends", END), ("one that does not", "")):
        with suite.server() as server:
            assert server.owner
            pane = play(server, (0.5, prompt), (0.3, f"{BEGIN}out\r\n\x1b]133;D;3\x07{end}"), (60, ""))
            pane.logged("done-1")
            owner = server.owner
            blocks: Callable[[], list[Any]] = lambda owner=owner, tab=pane.tab: [
                (block["command"], block["complete"], block["exit_code"])
                for block in owner.call(1, "list_blocks", tab_id=tab, limit=10)["blocks"]
            ]
            wait(lambda blocks=blocks: blocks() == [("ls", True, 3)], 1.5)
            expect.equal(f"the blocks after {name}", blocks(), [("ls", True, 3)])


def f9(suite: Suite, expect: Expect) -> None:
    with suite.server() as server:
        pane = Pane(server, "flood", "5")
        over = pane.eye.shows("flood-over", 20)
        begin, end = pane.logged("begin"), pane.logged("end")
        counts = [sum(1 for when, _ in pane.eye.seen if begin + s <= when < begin + s + 1) for s in range(5)]
        print(f"measured F9: notices in each second {counts}", flush=True)
        expect.that(min(counts) >= 20, f"notices in each second {counts}, want at least 20")
        within(expect, "the last line", over, end, -1, 0.100)


def f10(suite: Suite, expect: Expect) -> None:
    with suite.server() as server:
        assert server.owner
        image = server.owner.call(3, "hello").get("image")
        pane = play(server, (0.5, f"{BEGIN}OPEN\r\n"), (3.0, "LATER\r\n"), (60, ""))
        wrote = pane.logged("done-0")
        server.owner.call(3, "update_server")

        def answers() -> Eye | None:
            try:
                eye = Eye(server, pane.tab)
                return eye if eye.conn.call(3, "hello").get("image") != image else None
            except (OSError, ValueError, Fail):
                return None

        eye = need(wait(answers, 10, 0.005), "no new server answered")
        back = time.monotonic()
        print(f"measured F10: the new server answered {(back - wrote) * 1000:.0f} ms after the write", flush=True)
        open_now = "OPEN" in eye.screen()
        shown = back if open_now else eye.shows("OPEN")
        within(expect, "OPEN after the new server answered", shown, back, 0, HELD_TO)
        expect.that(eye.shows("LATER", 6) is not None, "what the program wrote later never showed")


def f11(suite: Suite, expect: Expect) -> None:
    old = need(suite.old, "F11 needs --old-server")
    with suite.server() as new_server, suite.server(old) as old_server:
        panes = {"new": Pane(new_server, "echo"), "old": Pane(old_server, "echo")}
        for name, pane in panes.items():
            need(
                pane.eye.until(lambda rows: rows[0].startswith("ready"), 5), f"the {name} server's program is not ready"
            )
        times: dict[str, list[float]] = {"new": [], "old": []}
        for number in range(300):
            for name in ("new", "old") if number % 2 else ("old", "new"):
                pane = panes[name]
                begun = time.monotonic()
                pane.server.type(pane.tab, "ab"[number % 2])
                need(pane.eye.look(1), f"key {number + 1} gave no notice on the {name} server")
                times[name].append((pane.eye.seen[-1][0] - begun) * 1000)
            time.sleep(0.025)
        middle = {name: statistics.median(found) for name, found in times.items()}
        high = {name: sorted(found)[284] for name, found in times.items()}
        print(
            f"measured F11: median {middle['new']:.2f} ms (old {middle['old']:.2f}), 95th {high['new']:.2f} (old {high['old']:.2f})",
            flush=True,
        )
        expect.that(
            middle["new"] <= middle["old"] + 1, f"median {middle['new']:.2f} ms, the old server's {middle['old']:.2f}"
        )
        expect.that(
            high["new"] <= high["old"] + 3, f"95th percentile {high['new']:.2f} ms, the old server's {high['old']:.2f}"
        )


def f12(suite: Suite, expect: Expect) -> None:
    lines = "".join(f"held line {number:06d} {'x' * 60}\r\n" for number in range(29_000))
    with suite.server() as server:
        pane = play(server, (0.5, f"{BEGIN}{lines}HELD-END\r\n"), (1.0, "NEXT\r\n"), (60, ""))
        shown = pane.eye.shows("HELD-END", 10)
        within(expect, "the last held line", shown, pane.logged("done-0"), -1, HELD_TO)
        shown = pane.eye.shows("NEXT", 5)
        within(expect, "the next output", shown, pane.logged("step-1"), 0, HELD_TO)


def f13(suite: Suite, expect: Expect) -> None:
    with suite.server() as server:
        held_part(expect, server, f"{BEGIN}FIRST\r\n{END}{BEGIN}SECOND\r\n", "FIRST", "SECOND")


CHECKS: dict[str, tuple[str, Callable[[Suite, Expect], None]]] = {
    "F1": ("marked", f1),
    "F2": ("marked-cut", f2),
    "F3": ("unmarked", f3),
    "F4": ("paused", f4),
    "F5": ("open", f5),
    "F5b": ("begun-again", f5b),
    "F5c": ("ended-pane", f5c),
    "F6": ("late-end", f6),
    "F7": ("before-shown", f7),
    "F8": ("shell-marks", f8),
    "F9": ("flood", f9),
    "F10": ("update", f10),
    "F11": ("echo", f11),
    "F12": ("over-the-buffer", f12),
    "F13": ("back-to-back", f13),
}
FAULTS: dict[str, list[str]] = {
    "held-redraw-is-a-change": ["F1", "F2"],
    "open-redraw-never-shown": ["F5", "F5b", "F5c", "F6", "F7", "F8", "F10", "F13"],
    "large-piece-told-at-once": ["F3"],
    "every-piece-waits": ["F11"],
    "piece-waits-without-end": ["F4"],
    "limit-loses-marks": ["F8"],
}


def main() -> int:
    parser = argparse.ArgumentParser(description="Gate for redraws told once and whole; see the text at the top.")
    parser.add_argument("--server", required=True, help="the boltty-server program")
    parser.add_argument("--old-server", help="F11: a boltty-server from before this change")
    parser.add_argument("--fault", choices=FAULTS)
    parser.add_argument("--only", default="", help="comma-separated check numbers")
    parser.add_argument("--keep", action="store_true")
    args = parser.parse_args()
    chosen = [name for name in args.only.split(",") if name] or (FAULTS[args.fault] if args.fault else list(CHECKS))
    if unknown := set(chosen) - set(CHECKS):
        parser.error(f"unknown checks: {', '.join(sorted(unknown))}")
    suite, failed = Suite(args), []
    try:
        for number in chosen:
            name, check = CHECKS[number]
            expect = Expect()
            try:
                check(suite, expect)
            except Fail as error:
                expect.problems.append(str(error))
            why = re.sub(r"\s+", " ", "; ".join(expect.problems))[:900]
            print(f"FAIL {number} {name}: {why}" if why else f"PASS {number} {name}", flush=True)
            failed += [number] if why else []
    finally:
        if args.keep:
            print(f"kept: {suite.work}")
        else:
            shutil.rmtree(suite.work, ignore_errors=True)
    print(f"gate-one-frame: {'FAIL ' + ' '.join(failed) if failed else 'PASS'}")
    return int(bool(failed))


if __name__ == "__main__":
    sys.exit(main())
