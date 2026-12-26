#!/usr/bin/env python3
"""Gate for history rows that keep only their used cells: a new build against the one before, on the same bytes.

Usage: gate_history_rows.py --bin DIR --old DIR [--only H1,M1] [--fault NAME] [--keep]

DIR holds a boltty-server; --old is release 2.6.5, the last with full-width rows. Every server is private (its own
socket, HOME, XDG folders and config, as in gate_cpu_22.py, whose server class is used) and runs without a window.
A pane gets a text by `stty -opost; cat FILE`, so both servers read the same bytes.

What is compared, 2.5 s after every stage of every case (a build may cut rows a moment after they left the screen;
the steps inside a stage follow each other at once), and must be exactly equal:
  held      every cell of the history and the screen in both grids (normal and alternate): character, colours, all
            flags (the wrap flag, wide characters' spacers, hidden, inverse), zero-width characters, underline colour
            and link; the cursors, the scroll position and the count of lines gone. Read from the state the server
            hands to an update, where every row is written at full width: the program at the server's path is replaced
            by one that keeps the state and refuses, after which the server goes on unchanged. How many cells of a row
            were ever written, and rows held in reserve, are how a build does it, and are left out.
  readers   the whole history as text, copy mode's rows with their wrap marks, the snapshot at the bottom, in the
            middle and at the top of the history, a search forwards and backwards with its marks, the screen agents
            read, and each block with its output copied (its first 64 KiB).
  saved     at the end, the scrollback file the server writes for a restart.

Cases (24 rows of 80 columns unless said), each ending with 30 short lines so that all of it is history:
  H1 short      lines of every length from 0 to 79, tabs, spaces at the end
  H2 full       lines of 79, 80, 81, 160 and 161 letters
  H3 runs       lines ending in a run of one letter, up to the edge and one short of it
  H4 wide       wide characters in the last column, the last two, one too many; joined emoji; combining marks at the
                edge and on spaces at the end
  H5 coloured   a background to the edge by spaces and by ESC[K, to one short of it, on empty lines scrolled in;
                inverse, underlined (plain, curly, coloured), struck, bold and hidden spaces at the end
  H6 linked     links (OSC 8) on spaces at the end, to the edge, across a wrap, two links with one address
  H7 wrapped    lines of 500 characters, ending at the edge, ending in spaces, with a background
  H8 overflow   10,400 lines in 40 columns, 400 more than the history holds
  H9 edited     a cleared screen, a cleared history, lines scrolled within a region and from its top, inserted and
                deleted lines and characters, reverse scrolling, the alternate screen used and left
  H10 alternate the alternate screen still shown
  H11 marked    the corpus of gate_cpu_22.py (shell marks, images, notices), and prompts after output without a
                newline that ends at the edge
Stages of each case (H8 only the first, 24 x 25 and 24 x 80 again): as printed; 24 x 50; 24 x 37; 24 x 120; 24 x 200;
24 x 80; 24 x 5; 24 x 80; 10 x 80; 45 x 80; 24 x 80; scrolled 15 lines back, then 24 x 61; then 24 x 80; 40 lines
more, half of them coloured to the edge; the history cleared and 60 lines more.
  U1 update         H1 to H7 on the new build, updated to itself: all reads equal those before, and so after 24 x 50
                    and 40 lines more they equal the old build's (never updated).
  U2 update from    the same, begun on the old build and updated to the new.
  U3 update back    the same, begun on the new build and updated to the old.
  F1 colour gone    8 rows of 40 columns, lines scrolled in with a blue background, widened to 80; then 20 lines
                    scrolled through rows 2 to 8 with no colour: every cell of rows 2 to 8 has the default background.
                    (The one place where the old build is wrong: it leaves blue in them.)
  M1 memory         47 panes of 160 columns, each printing 2,000 lines of about 55 letters: the server's own memory
                    (resident and swapped, not file pages) grows at most half as much as the old build's.
  M2 few lines      the same with 60 lines in each pane: at most a quarter.
  M3 after resize   M1's panes set to 120 columns and back to 160: still at most half.
  M4 after update   M1's server updated to its own build: still at most half, over the same empty panes.
  S1 short flood    12,000,000 lines of one to three digits: the server's processor time, new over old, at most 1.10.
  S2 full flood     400,000 lines of 160 letters in 160 columns: at most 1.10.
  S3 reading back   a history of 10,000 lines read whole, as text and as copy mode's rows: at most 1.10.
  S4 ordinary flood 1,000,000 of M1's lines, about 55 letters: at most 1.10.
                    S1 to S4 run on both builds in turn, 9 rounds, and take the median of the rounds' ratios, so other
                    work on the machine falls on both. A turn counts up to the server's next turn, at least 2 s after
                    its text ended, so cutting that is put off is counted.

  P1 running name   the command state.json names for a pane, read once the file holds every pane: a shell in a shell with a
                    command running in the inner one: "sleep 1000"; the same after 24 MB of finished blocks: "sleep
                    1000"; one shell running "make all": that; the inner shell at its prompt: none.

  L1 to L3          states 2.6.5 refuses to take over: a pane of 10 x 20 with 30 lines "line", its view scrolled to the
                    top of the history, and then
                      L1 a scroll region below the screen (ESC[30;40r)
                      L2 two lines scrolled within rows 4 to 10 (2.6.5 puts the view at 23 of 21 lines)
                      L3 12 lines more and the alternate screen
                    On the new build: the view of L2 is at 21; 2.6.5's own --check-state reads the state; an update
                    to the same build keeps every cell, the cursors and the view. Begun on 2.6.5: the update to the
                    new build is taken, and the view of L2 is at 21. After either update the program in the pane still
                    runs, and what it prints then is in the pane.

Planted faults (BOLTTY_CONTROL_FAULT, for the new build only), each must fail at least the checks named:
  trim-coloured H5            every blank at the end is cut, whatever its look
  trim-wrap H2 H7             the wrap flag is lost with the last cell
  history-untrimmed M1        no row is cut as it leaves the screen (rows held in reserve stay small)
  freed-memory-kept M1        rows are cut, and the memory is not given back to the system
  resize-untrimmed M3         rows made before a change of width stay at full width after it
  restore-untrimmed M4        rows read from a handed-over state stay at full width
  running-command-outermost P1  the outer shell's command is named
  region-below-screen L1, view-past-history L2, vi-cursor-outside L3   the state is made as 2.6.5 makes it
  old-limits-refused L1 L2 L3   the reader refuses those states, as 2.6.5 does
Prints one "PASS name" or "FAIL name: why" line per check, then PASS (exit 0) or FAIL (exit 1).
"""

from __future__ import annotations

import argparse
import json
import os
import re
import signal
import statistics
import struct
import subprocess
import sys
import time
from collections.abc import Callable
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import cpu22_corpus as corpus
import gate_cpu_22 as base
from chrome_harness import Fail

ESC = "\x1b"
OLD, NEW = "old", "new"
ERRORS = (Fail, OSError, KeyError, IndexError, TypeError, ValueError, StopIteration)
FAULTS = {
    "trim-coloured": ("H5",),
    "trim-wrap": ("H2", "H7"),
    "history-untrimmed": ("M1",),
    "freed-memory-kept": ("M1",),
    "resize-untrimmed": ("M3",),
    "restore-untrimmed": ("M4",),
    "running-command-outermost": ("P1",),
    "region-below-screen": ("L1",),
    "view-past-history": ("L2",),
    "vi-cursor-outside": ("L3",),
    "old-limits-refused": ("L1", "L2", "L3"),
}
PANES, PANE_ROWS, PANE_COLS = 47, 40, 160
ROUNDS = 9
CUT_SECONDS = 2.5  # a build may cut rows a moment after they left the screen, not as they do
SPEED_LIMIT = 1.10
SEARCHES = ("line", "aaa", "漢", "  ", "end of")
ARGS = argparse.Namespace()
RESULTS: dict[str, bool] = {}


def check(name: str, ok: bool, why: str = "") -> None:
    RESULTS[name] = ok
    print(f"PASS {name}" if ok else f"FAIL {name}: {why}", flush=True)


# ---------------------------------------------------------------- what is printed


def text(*lines: str) -> bytes:
    return "".join(f"{line}\r\n" for line in lines).encode()


def tail(count: int = 30, word: str = "end of") -> bytes:
    return text(*(f"{word} {n}" for n in range(count)))


def words(count: int) -> str:
    """`count` letters of ordinary words, never a space at the end."""
    return ("line with some ordinary words and numbers 0123456789 " * (count // 50 + 1))[:count].rstrip().ljust(count, "x")


def link(address: str, shown: str, ident: str = "") -> str:
    return f"{ESC}]8;{ident and f'id={ident}'};{address}{ESC}\\{shown}{ESC}]8;;{ESC}\\"


def cases() -> dict[str, tuple[int, bytes]]:
    """{case: (columns, bytes)}."""
    off = f"{ESC}[0m"
    plain = words(20)
    combining = "e\u0301"
    looks = ["7", "4", "4:3", "4:3;58;5;196", "9", "1", "2", "3", "8", "31", "21"]
    return {
        "H1": (80, text(*(words(n) if n else "" for n in range(80)), "a\tb\tc\t", "\t", "spaces" + " " * 30, " " * 79)),
        "H2": (80, text(*(words(n) for n in (79, 80, 81, 160, 161, 80, 80)), "", words(80), "", words(10))),
        "H3": (
            80,
            text(*("ab" + "a" * n for n in (1, 5, 77, 78, 79)), *("x" * n for n in (1, 2, 79, 80, 81)))
            + text("title " + "-" * 74, "title " + "-" * 73, "  " + "a" * 78, "a" * 79 + " ", " " * 79 + "a", " " * 80),
        ),
        "H4": (
            80,
            text(*(words(n) + "漢" for n in (76, 77, 78, 79, 80)), "漢" * 40, "漢" * 41, "a" + "漢" * 40)
            + text(words(76) + "👩\u200d👩\u200d👧", words(78) + "🙂", words(79) + combining, words(78) + combining)
            + text(words(10) + " " * 5 + " \u0301", " " * 79 + "\u0301", "かな" + " " * 10),
        ),
        "H5": (
            80,
            text(f"{ESC}[44m{plain}{' ' * 60}{off}", f"{ESC}[44m{plain}{ESC}[K{off}", f"{ESC}[44m{ESC}[K{off}")
            + text(f"{ESC}[44m{plain}{' ' * 59}{off}", f"{plain}{ESC}[44m{ESC}[K{off}", f"{ESC}[48;2;1;2;3m{ESC}[K{off}")
            + text(f"{plain}{ESC}[41m   {off}", f"{ESC}[44m{ESC}[K{ESC}[41mred{off}", f"{ESC}[42m{plain}{ESC}[2K{off}")
            + text(*(f"{plain}{ESC}[{look}m{' ' * 15}{off}" for look in looks))
            + text(*(f"{plain}{ESC}[{look}m{' ' * 60}{off}" for look in looks))
            + text(f"{ESC}[7m{plain}{ESC}[K{off}", f"{ESC}[8mhidden words{off}")
            + f"{ESC}[45m".encode()
            + b"\r\n" * 30
            + text(off),
        ),
        "H6": (
            80,
            text(plain + link("https://example.invalid/a", " " * 10), plain + link("https://example.invalid/a", " " * 60))
            + text(link("https://example.invalid/wrap", words(100)), link("https://example.invalid/b", words(80)))
            + text(link("https://example.invalid/c", "one", "1") + link("https://example.invalid/c", " " * 77, "2"))
            + text(words(70) + link("https://example.invalid/d", "漢字かな。") + "   "),
        ),
        "H7": (
            80,
            text(words(500), words(480), words(100) + " " * 60, words(75) + " " * 10 + "x", " " * 200 + "x")
            + text(f"{ESC}[44m{words(100)}{ESC}[K{off}", f"{ESC}[44m{words(100)}{' ' * 60}{off}", "a" * 500, "a" * 160)
            + text("漢" * 125, words(79) + "漢" * 50),
        ),
        "H8": (40, text(*(f"{n:05d} {words(n % 50)}" for n in range(10_400)))),
        "H9": (
            80,
            text(*(words(n) for n in range(40, 80)))
            + f"{ESC}[H{ESC}[2J".encode()
            + text(*(words(n) for n in range(30)))
            + f"{ESC}[3J".encode()
            + text(*(f"{ESC}[44m{words(n)}{ESC}[K{off}" for n in range(30, 60)))
            + f"{ESC}[5;15r{ESC}[15;1H".encode()
            + text(*(f"within {n} {'a' * 60}" for n in range(20)))
            + f"{ESC}[1;15r{ESC}[15;1H".encode()
            + text(*(f"from the top {n} {'a' * 60}" for n in range(20)))
            + f"{ESC}[r{ESC}[10;1H{ESC}[3L{ESC}[2M{ESC}[12;5H{ESC}[4@{ESC}[13;5H{ESC}[4P{ESC}[14;5H{ESC}[4X".encode()
            + f"{ESC}[1;1H{ESC}M{ESC}M{ESC}[2T{ESC}[3S{ESC}[24;1H\r\n".encode()
            + f"{ESC}[?1049h{ESC}[H{ESC}[44m{ESC}[2Jfull screen{ESC}[24;1H\n\n\n{ESC}[0m{ESC}[?1049l".encode(),
        ),
        "H10": (80, text(*(words(n) for n in range(60))) + f"{ESC}[?1049h{ESC}[H{ESC}[2J".encode() + text(plain, "漢" * 40)),
        "H11": (
            80,
            corpus.states()
            + corpus.bash_block("/home/gate", "printf full", "y" * 80, 0).encode()
            + corpus.bash_block("/home/gate", "printf longer", words(200), 0).encode()
            + corpus.bash_block("/home/gate", "true", "", 0).encode(),
        ),
    }


MORE = text(*(f"{ESC}[4{n % 7 + 1}mmore {n}{ESC}[K{ESC}[0m" if n % 2 else f"more {n}" for n in range(40)))
AFRESH = f"{ESC}[H{ESC}[2J{ESC}[3J".encode() + text(*(f"afresh {words(n)}" for n in range(60)))
Stage = tuple[str, Any]
STAGES: list[list[Stage]] = [
    [],
    *([("resize", size)] for size in ((24, 50), (24, 37), (24, 120), (24, 200), (24, 80), (24, 5), (24, 80))),
    *([("resize", size)] for size in ((10, 80), (45, 80), (24, 80))),
    [("scroll", 15), ("resize", (24, 61))],
    [("resize", (24, 80))],
    [("scroll", -100_000), ("print", MORE)],
    [("print", AFRESH)],
]
FEW_STAGES: list[list[Stage]] = [[], [("resize", (24, 25))], [("resize", (24, 80))]]


# ---------------------------------------------------------------- the state a server hands to an update


class State:
    """Reads the values boltty-vte's snapshot.rs writes (little-endian numbers, u64 lengths)."""

    def __init__(self, data: bytes, at: int = 0) -> None:
        self.data, self.at = data, at

    def number(self, form: str) -> int:
        value = struct.unpack_from(form, self.data, self.at)[0]
        self.at += struct.calcsize(form)
        return value

    def u8(self) -> int:
        value = self.data[self.at]
        self.at += 1
        return value

    def size(self, most: int = 1 << 24) -> int:
        value = self.number("<Q")
        if value > most:
            raise ValueError("not a size")
        return value

    def option(self, read: Callable[[], Any]) -> Any:
        tag = self.u8()
        if tag > 1:
            raise ValueError("not an option")
        return read() if tag else None

    def string(self) -> str:
        count = self.size()
        self.at += count
        return self.data[self.at - count : self.at].decode()

    def char(self) -> str:
        first = self.data[self.at]
        count = 1 if first < 0x80 else 2 if first < 0xE0 else 3 if first < 0xF0 else 4
        self.at += count
        return self.data[self.at - count : self.at].decode()

    def color(self) -> tuple[Any, ...]:
        kind = self.u8()
        if kind == 0:
            return ("named", self.number("<H"))
        if kind == 1:
            return ("rgb", self.u8(), self.u8(), self.u8())
        if kind == 2:
            return ("indexed", self.u8())
        raise ValueError("not a colour")

    def extra(self) -> tuple[Any, ...]:
        marks = [chr(self.number("<I")) for _ in range(self.size(1 << 16))]
        return (marks, self.option(self.color), self.option(lambda: (self.string(), self.string())))

    def style(self) -> tuple[Any, ...]:
        return (self.color(), self.color(), self.number("<H"), self.option(self.extra))

    def row(self) -> list[tuple[str, Any]]:
        """The row's cells; how many were ever written is skipped."""
        count = self.size(1 << 16)
        self.size(count)
        cells: list[tuple[str, Any]] = []
        for _ in range(count):
            tag = self.u8()
            if tag > 3:
                raise ValueError("not a cell")
            char = " " if tag & 2 else self.char()
            cells.append((char, cells[-1][1] if tag & 1 else self.style()))
        return cells

    def cursor(self) -> tuple[Any, ...]:
        point = (self.number("<i"), self.size())
        cell = (self.char(), self.style())
        return (point, cell, [self.u8() for _ in range(4)], self.u8())

    def grid(self) -> dict[str, Any]:
        columns, lines = self.size(1 << 16), self.size()
        cursors = [self.cursor(), self.cursor()]
        zero, visible, used = self.size(), self.size(), self.size()
        held = self.size()
        if visible != lines or not lines <= used <= held or zero >= held:
            raise ValueError("not a grid")
        rows = [self.row() for _ in range(held)]
        shown = [rows[(zero + n) % held] for n in range(used)]
        if any(len(row) != columns for row in shown):
            raise ValueError("a row in use is not as wide as the grid")
        rest = {"offset": self.size(), "limit": self.size(), "gone": self.size(1 << 62), "anchors": self.size(1 << 62)}
        # Neighbouring cells of one look are written as one run, so that a difference is short to print.
        drawn = []
        for row in reversed(shown):
            runs: list[list[Any]] = []
            for char, look in row:
                if runs and runs[-1][1] == look:
                    runs[-1][0] += char
                else:
                    runs.append([char, look])
            drawn.append(runs)
        return {"columns": columns, "lines": lines, "cursors": cursors, "rows": drawn, **rest}


def grids(data: bytes, rows: int, cols: int) -> list[dict[str, Any]]:
    """Every grid of `rows` by `cols` in the state, found by its size and by reading to its end."""
    mark, found, at = struct.pack("<QQ", cols, rows), [], 0
    while (at := data.find(mark, at)) >= 0:
        state = State(data, at)
        try:
            found.append(state.grid())
            at = state.at
        except (ValueError, struct.error, IndexError):
            at += 1
    return found


class Held(base.Server):
    """A private server of one of the builds."""

    def __init__(self, build: str, updated: bool = False) -> None:
        """With `updated` the old build gets the planted fault too, for the new build that takes over from it with
        the same environment; the old build knows none of these faults itself."""
        env = {"BOLTTY_CONTROL_FAULT": ARGS.fault} if ARGS.fault and (build == NEW or updated) else {}
        self.program = (ARGS.old if build == OLD else ARGS.programs) / "boltty-server"
        super().__init__(env, self.program)

    def state(self) -> bytes:
        """What the server would hand to an update now. The update is refused, so nothing else changes."""
        kept = self.work / "handed-over"
        taker = self.work / "taker"
        taker.write_text(f"#!/bin/sh\ncat <&3 >'{kept}'\nexit 1\n", encoding="utf-8")
        taker.chmod(0o755)
        reply = self.update_to(taker)
        if reply.get("ok") or not kept.exists():
            raise Fail(f"the state could not be read: {reply}")
        data = kept.read_bytes()
        kept.unlink()
        return data

    def print_more(self, tab: str, data: bytes) -> None:
        path = self.work / "more"
        path.write_bytes(data)
        self.show(tab, path)
        time.sleep(0.4)

    def show(self, tab: str, path: Path) -> None:
        """Prints the file at `path` in the pane and waits for the end of it."""
        argv = ["/bin/sh", "-c", f"stty -opost && exec cat '{path}'"]
        command = self.owner.call(1, "run", tab_id=tab, argv=argv, cwd=str(self.home))["command_id"]
        until_done = time.monotonic() + 300
        while not self.owner.call(1, "wait", tab_id=tab, command_id=command, timeout_ms=10_000).get("done"):
            if time.monotonic() > until_done:
                raise Fail("the text did not finish printing in 300 s")

    def memory(self) -> float:
        """The server's own memory in MB: anonymous pages resident and swapped."""
        status = Path(f"/proc/{self.pid}/status").read_text()
        return sum(int(re.search(rf"^{name}:\s+(\d+)", status, re.MULTILINE)[1]) for name in ("RssAnon", "VmSwap")) / 1024

    def processor(self) -> int:
        fields = Path(f"/proc/{self.pid}/stat").read_text().rsplit(") ", 1)[1].split()
        return int(fields[11]) + int(fields[12])


# ---------------------------------------------------------------- the reads of one pane


def all_rows(server: Held, tab: str) -> list[Any]:
    first = server.owner.call(3, "rows", tab_id=tab, **{"from": 0, "count": 1})
    line, found = first["first_kept"], []
    while line < first["next"]:
        page = server.owner.call(3, "rows", tab_id=tab, **{"from": line, "count": 512})["rows"]
        found += [["".join(row["cells"]), row["cells"].count(""), row["wrapped"]] for row in page]
        line += len(page)
    return [first["first_kept"], first["next"], first["cursor"], first["alternate"], found]


def blocks_read(server: Held, tab: str) -> list[Any]:
    """The pane's blocks, each with a copy of its output's first 64 KiB, the most one copy takes."""
    found = []
    for block in base.all_blocks(server, tab):
        shown = block["output"].encode()[:65536].decode(errors="ignore")
        where = {"tab_id": tab, "block_id": block["block_id"]}
        server.owner.call(2, "select", **where, start=0, end=len(shown.encode()))
        found.append([block, server.owner.call(2, "copy", **where)])
    return found


def reads(server: Held, tab: str, size: tuple[int, int]) -> dict[str, Any]:
    owner = server.owner
    held = grids(server.state(), *size)
    if len(held) != 2:
        raise Fail(f"the state holds {len(held)} grids of {size[0]} x {size[1]}, want the normal and the alternate one")
    offset = owner.call(3, "scroll", tab_id=tab, delta=0)["display_offset"]
    history = base.all_history(server, tab)
    views = {}
    lines = history.count("\n") + 1
    for place, delta in (("bottom", -1_000_000), ("middle", lines // 2), ("top", 1_000_000)):
        owner.call(3, "scroll", tab_id=tab, delta=delta)
        views[place] = base.screen(owner.call(3, "snapshot", tab_id=tab))
    searches = {}
    for query in SEARCHES:
        for backwards in (False, True):
            found = owner.call(3, "window_search", tab_id=tab, query=query, after=None, backwards=backwards)
            found["snapshot"] = base.screen(found)
            searches[f"{query} {'backwards' if backwards else 'forwards'}"] = found
    owner.call(3, "scroll", tab_id=tab, delta=-1_000_000)
    back = owner.call(3, "scroll", tab_id=tab, delta=offset)["display_offset"]
    if back != offset:
        raise Fail(f"the view is {back} lines back after the reads, not {offset}")
    read = {
        "held": held,
        "history": history,
        "rows": all_rows(server, tab),
        "views": views,
        "searches": searches,
        "agents": owner.call(4, "screen", tab_id=tab, history_offset=0, history_limit=64),
        "blocks": blocks_read(server, tab),
    }
    return base.renumber_images(base.clean(read, str(server.work)))


def play(server: Held, tab: str, stage: list[Stage], size: tuple[int, int]) -> tuple[int, int]:
    """Does a stage's steps; returns the pane's size after them."""
    for step, value in stage:
        if step == "resize":
            size = value
            got = server.owner.call(3, "resize", tab_id=tab, rows=size[0], cols=size[1])
            if (got["rows"], got["cols"]) != size:
                raise Fail(f"resize to {size} gave {got}")
        elif step == "scroll":
            server.owner.call(3, "scroll", tab_id=tab, delta=value)
        else:
            server.print_more(tab, value)
    return size


def saved_files(server: Held) -> list[str]:
    """Stops the server as a shutdown does; returns the scrollback files it left."""
    server.owner.stream.close()
    os.kill(server.process.pid, signal.SIGTERM)
    server.process.wait(timeout=20)
    found = sorted((server.work / "state/boltty/restore").glob("*/*.scrollback"))
    return [path.read_text(encoding="utf-8") for path in found]


def run_case(build: str, name: str) -> list[Any]:
    """Every stage's reads of case `name` on `build`, then its saved file."""
    cols, data = cases()[name]
    server = Held(build)
    try:
        size = (24, cols)
        tab = server.print_file(data + (b"" if name == "H10" else tail()), *size)
        found: list[Any] = []
        for stage in FEW_STAGES if name == "H8" else STAGES:
            size = play(server, tab, stage, size)
            time.sleep(CUT_SECONDS)
            found.append(reads(server, tab, size))
        found.append(saved_files(server))
        # A pane that shows the alternate screen saves nothing, in either build.
        if not found[-1] and name != "H10":
            raise Fail("the stopped server left no scrollback file")
        return found
    finally:
        close(server)


def close(server: Held) -> None:
    try:
        server.close()
    except (OSError, Fail):
        pass


def stage_name(name: str, number: int) -> str:
    stages = FEW_STAGES if name == "H8" else STAGES
    if number >= len(stages):
        return "the saved file"
    steps = [f"{s} {v if isinstance(v, (int, tuple)) else f'{len(v)} bytes'}" for s, v in stages[number]]
    return f"stage {number} ({', '.join(steps) or 'as printed'})"


def compare_case(name: str, old: list[Any], new: list[Any]) -> None:
    for number, (want, got) in enumerate(zip(old, new, strict=True)):
        if want != got:
            check(name, False, f"{stage_name(name, number)}: {base.first_difference(want, got)}")
            return
    check(name, True)


# ---------------------------------------------------------------- updates


UPDATE_CASES = ("H1", "H2", "H3", "H4", "H5", "H6", "H7")


def update_case(name: str, first: str, second: str | None) -> list[Any]:
    """The reads of case `name` begun on build `first` and, with `second`, updated to that build in between."""
    cols, data = cases()[name]
    server = Held(first, updated=second == NEW)
    try:
        size = (24, cols)
        tab = server.print_file(data + tail(), *size)
        time.sleep(CUT_SECONDS)
        found = [reads(server, tab, size)]
        if second:
            reply = server.update_to((ARGS.old if second == OLD else ARGS.programs) / "boltty-server")
            if not reply.get("ok"):
                raise Fail(f"the update was refused: {reply.get('error')}")
        found.append(reads(server, tab, size))
        size = play(server, tab, [("resize", (24, 50)), ("print", MORE)], size)
        time.sleep(CUT_SECONDS)
        found.append(reads(server, tab, size))
        return found
    finally:
        close(server)


def updates(name: str, first: str, second: str) -> None:
    why = []
    with ThreadPoolExecutor(7) as pool:
        plain = {case: pool.submit(update_case, case, OLD, None) for case in UPDATE_CASES}
        moved = {case: pool.submit(update_case, case, first, second) for case in UPDATE_CASES}
        for case in UPDATE_CASES:
            want, got = plain[case].result(), moved[case].result()
            for place, a, b in zip(("before", "after the update", "resized after it"), want, got, strict=True):
                if a != b:
                    why.append(f"{case} {place}: {base.first_difference(a, b)}")
                    break
    check(name, not why, "; ".join(why))


# ---------------------------------------------------------------- the old colour


def colour_gone() -> None:
    server = Held(NEW)
    try:
        blue = f"{ESC}[44m".encode() + b"\r\n" * 20 + f"{ESC}[0m".encode()
        tab = server.print_file(blue, 8, 40)
        play(server, tab, [("resize", (8, 80))], (8, 40))
        server.print_more(tab, f"{ESC}[2;8r{ESC}[8;1H".encode() + b"\r\n" * 20 + f"{ESC}[r".encode())
        shown = server.owner.call(3, "snapshot", tab_id=tab)["snapshot"]
        cells = list(enumerate(shown["cells"]))[80:]
        left = [divmod(place, 80) for place, cell in cells if cell["bg"] != [0, 0, 0]]
        check("F1", not left, f"{len(left)} cells of rows 2 to 8 keep a colour, first (row, column) {left[:1]}")
    finally:
        close(server)


# ---------------------------------------------------------------- memory


def rig_lines(count: int) -> bytes:
    """The memory rig's lines: a coloured number and a sentence, about 55 letters."""
    return "".join(
        f"{ESC}[3{n % 8}m{n:06d}{ESC}[0m the quick brown fox jumps over the lazy dog {n}\r\n" for n in range(count)
    ).encode()


def grown(build: str, lines: int, full: bool) -> list[float]:
    """The memory grown over empty panes: with `lines` in each, and with `full` after a resize and after an update."""
    server = Held(build)
    try:
        owner = server.owner
        tabs = [
            owner.call(1, "open_tab", rows=PANE_ROWS, cols=PANE_COLS, allow_agent=False)["tab_id"] for _ in range(PANES)
        ]
        path = server.work / "lines"
        # Every pane runs one program before and after, so that what a running program costs is in both numbers.
        path.write_bytes(b"")
        for number in range(2):
            if number:
                path.write_bytes(rig_lines(lines))
            for tab in tabs:
                server.show(tab, path)
            time.sleep(5)
            if not number:
                empty = server.memory()
        found = [server.memory() - empty]
        if full:
            for cols in (120, PANE_COLS):
                for tab in tabs:
                    owner.call(3, "resize", tab_id=tab, rows=PANE_ROWS, cols=cols)
            time.sleep(5)
            found.append(server.memory() - empty)
            reply = server.update_to(server.program)
            if not reply.get("ok"):
                raise Fail(f"the update was refused: {reply.get('error')}")
            time.sleep(5)
            found.append(server.memory() - empty)
        return found
    finally:
        close(server)


def memory(names: tuple[str, ...], lines: int, limit: float) -> None:
    with ThreadPoolExecutor(2) as pool:
        old, new = pool.map(lambda build: grown(build, lines, len(names) > 1), (OLD, NEW))
    for name, before, after in zip(names, old, new, strict=True):
        said = f"{after:.1f} MB against {before:.1f}, {after / before:.2f} of it, limit {limit}"
        print(f"   {name}: {said}", flush=True)
        check(name, after <= limit * before, said)


# ---------------------------------------------------------------- the running command


def prompt(command: str = "") -> str:
    """A shell's prompt with its marks and, with a command, the command starting to run."""
    start = f"{ESC}]133;A\x07$ {ESC}]133;B\x07"
    return start + (f"{command}{ESC}]133;C\x07\r\n" if command else "")


def running_name() -> None:
    blocks = "".join(corpus.bash_block("/home/gate", f"block {n}", "output of a block\r\n" * 53_000, 0) for n in range(24))
    nested = prompt("bash") + prompt("sleep 1000")
    wanted = {
        "nested": (nested, "sleep 1000"),
        "nested after 24 MB": (blocks + nested, "sleep 1000"),
        "one shell": (prompt("make all"), "make all"),
        "inner prompt": (prompt("bash") + prompt(), None),
    }
    server = Held(NEW)
    try:
        tabs = {}
        for name, (shown, _) in wanted.items():
            path = server.work / "shown"
            path.write_text(shown, encoding="utf-8", newline="")
            tab = server.owner.call(1, "open_tab", rows=24, cols=80, allow_agent=False)["tab_id"]
            ready = server.work / f"ready-{tab}"
            # The program stays, as a shell does, so the pane is not finished.
            argv = ["/bin/sh", "-c", f"stty -opost; cat '{path}'; : >'{ready}'; exec sleep 600"]
            server.owner.call(1, "run", tab_id=tab, argv=argv, cwd=str(server.home))
            base.until(ready.exists, f"{name} is printed", 60)
            tabs[name] = tab

        def named() -> dict[str, Any]:
            files = list((server.work / "state/boltty/restore").glob("*/state.json"))
            held = json.loads(files[0].read_text(encoding="utf-8"))["terminals"] if files else {}
            return {name: held[tab].get("command") if tab in held else "(no pane)" for name, tab in tabs.items()}

        want = {name: command for name, (_, command) in wanted.items()}
        end = time.monotonic() + 15
        while named() != want and time.monotonic() < end:
            time.sleep(0.5)
        check("P1", named() == want, f"state.json names {named()}, want {want}")
    finally:
        close(server)


# ---------------------------------------------------------------- states an old build refuses


ODD_STATES = {
    "L1": f"{ESC}[30;40r",
    "L2": f"{ESC}[4;10r{ESC}[10;1H\r\n\r\n",
    "L3": "more\r\n" * 12 + f"{ESC}[?1049h",
}


def odd_state(name: str, first: str) -> list[str]:
    """What goes wrong with odd state `name` begun on build `first` and updated to the new build."""
    size, wrong = (10, 20), []
    server = Held(first, updated=True)
    try:
        parts = {"a": "line\r\n" * 30, "b": ODD_STATES[name], "c": "still here"}
        for part, shown in parts.items():
            (server.work / part).write_text(shown, encoding="utf-8", newline="")
        # One program all along, which prints each part when its signal file comes.
        words = " ".join(
            f"until [ -e {server.work}/go-{part} ]; do sleep 0.05; done; cat {server.work}/{part}; : >{server.work}/did-{part};"
            for part in parts
        )
        tab = server.owner.call(1, "open_tab", rows=size[0], cols=size[1], allow_agent=False)["tab_id"]
        argv = ["/bin/sh", "-c", f"stty -opost; {words} exec sleep 600"]
        server.owner.call(1, "run", tab_id=tab, argv=argv, cwd=str(server.home))

        def go(part: str) -> None:
            (server.work / f"go-{part}").touch()
            base.until((server.work / f"did-{part}").exists, f"part {part} is printed", 10)
            time.sleep(0.5)

        go("a")
        server.owner.call(3, "scroll", tab_id=tab, delta=1_000_000)
        go("b")
        data = server.state()
        before = grids(data, *size)
        if first == NEW:
            if name == "L2" and before[0]["offset"] != 21:
                wrong.append(f"the view is at {before[0]['offset']}, want 21")
            kept = server.work / "kept-state"
            kept.write_bytes(data)
            read = subprocess.run(
                ["/bin/sh", "-c", 'exec "$1" --check-state 3<"$2"', "sh", str(ARGS.old / "boltty-server"), str(kept)],
                env=server.env,
                capture_output=True,
                text=True,
                check=False,
                timeout=30,
            )
            if read.returncode or not read.stdout.startswith("ok "):
                wrong.append(f"2.6.5 does not read the state: {read.stderr.strip()[-200:]}")
        reply = server.update_to(ARGS.programs / "boltty-server")
        if not reply.get("ok"):
            return [*wrong, f"the update was refused: {reply.get('error')}"]
        after = grids(server.state(), *size)
        if name == "L2" and after[0]["offset"] != 21:
            wrong.append(f"after the update the view is at {after[0]['offset']}, want 21")
        if first == NEW and after != before:
            wrong.append(f"after the update: {base.first_difference(before, after)}")
        go("c")
        if not any("still here" in row[0] for row in all_rows(server, tab)[-1]):
            wrong.append("what the program printed after the update is not in the pane")
        return wrong
    finally:
        close(server)


def odd_states(name: str) -> None:
    wrong = [f"begun on the {first} build: {why}" for first in (NEW, OLD) for why in odd_state(name, first)]
    check(name, not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- speed


def speeds(names: list[str]) -> None:
    short = text(*(str(n) for n in range(1000))) * 12_000
    wide = text(*(words(PANE_COLS - 6) + f"{n:06d}" for n in range(1000))) * 400
    ordinary = rig_lines(10_000) * 100
    servers = {build: Held(build) for build in (OLD, NEW)}
    try:
        flood, back = {}, {}
        for build, server in servers.items():
            flood[build] = server.owner.call(1, "open_tab", rows=24, cols=PANE_COLS, allow_agent=False)["tab_id"]
            back[build] = server.print_file(rig_lines(10_100), 24, PANE_COLS)

        def read_back(build: str) -> None:
            for _ in range(3):
                base.all_history(servers[build], back[build])
                all_rows(servers[build], back[build])

        work: dict[str, Callable[[str], None]] = {
            "S1": lambda build: servers[build].print_more(flood[build], short),
            "S2": lambda build: servers[build].print_more(flood[build], wide),
            "S3": read_back,
            "S4": lambda build: servers[build].print_more(flood[build], ordinary),
        }
        for name in names:
            # A turn's cost runs to the start of the server's next turn, so work a build puts off is counted too.
            stamps: dict[str, list[int]] = {OLD: [], NEW: []}
            for _ in range(ROUNDS + 1):
                for build in (OLD, NEW):
                    stamps[build].append(servers[build].processor())
                    work[name](build)
                    time.sleep(1)
            time.sleep(2)
            spent = {}
            for build, server in servers.items():
                stamps[build].append(server.processor())
                # The first round only warms the server up.
                spent[build] = [b - a for a, b in zip(stamps[build], stamps[build][1:], strict=False)][1:]
            ratios = [new / old for old, new in zip(spent[OLD], spent[NEW], strict=True)]
            ratio = statistics.median(ratios)
            each = [10 * statistics.median(spent[build]) for build in (OLD, NEW)]
            said = f"{ratio:.3f} of the old build's processor time ({each[1]:.0f} ms against {each[0]:.0f})"
            print(f"   {name}: {said}, rounds {min(ratios):.2f} to {max(ratios):.2f}", flush=True)
            check(name, ratio <= SPEED_LIMIT, f"{said}, limit {SPEED_LIMIT}")
    finally:
        for server in servers.values():
            close(server)


# ---------------------------------------------------------------- the run


def guarded(names: tuple[str, ...] | list[str], run: Callable[[], None]) -> None:
    try:
        run()
    except ERRORS as error:
        for name in names:
            if name not in RESULTS:
                check(name, False, f"stopped: {error!r}")


def main() -> int:
    parser = argparse.ArgumentParser(description="history rows that keep only their used cells")
    parser.add_argument("--bin", dest="programs", type=Path, required=True)
    parser.add_argument("--old", type=Path, required=True)
    parser.add_argument("--only", type=lambda s: set(s.split(",")), default=set())
    parser.add_argument("--fault", choices=sorted(FAULTS))
    parser.add_argument("--keep", action="store_true")
    parser.parse_args(namespace=ARGS)
    ARGS.programs, ARGS.old = ARGS.programs.resolve(), ARGS.old.resolve()
    base.ARGS.fault, base.ARGS.keep, base.ARGS.programs = None, ARGS.keep, ARGS.programs
    updated = {"U1": (NEW, NEW), "U2": (OLD, NEW), "U3": (NEW, OLD)}
    names = [*cases(), *updated, "F1", "M1", "M2", "M3", "M4", "S1", "S2", "S3", "S4", "P1", *ODD_STATES]
    if ARGS.only - set(names):
        parser.error(f"no check {', '.join(sorted(ARGS.only - set(names)))}")
    wanted = [name for name in names if not ARGS.only or name in ARGS.only]
    with ThreadPoolExecutor(11) as pool:
        runs = {n: [pool.submit(run_case, build, n) for build in (OLD, NEW)] for n in cases() if n in wanted}
        for name, (old, new) in runs.items():
            guarded([name], lambda name=name, old=old, new=new: compare_case(name, old.result(), new.result()))
    for name, (first, second) in updated.items():
        if name in wanted:
            guarded([name], lambda name=name, first=first, second=second: updates(name, first, second))
    if "F1" in wanted:
        guarded(["F1"], colour_gone)
    if {"M1", "M3", "M4"} & set(wanted):
        guarded(["M1", "M3", "M4"], lambda: memory(("M1", "M3", "M4"), 2_000, 0.5))
    if "M2" in wanted:
        guarded(["M2"], lambda: memory(("M2",), 60, 0.25))
    for name in ODD_STATES:
        if name in wanted:
            guarded([name], lambda name=name: odd_states(name))
    if "P1" in wanted:
        guarded(["P1"], running_name)
    speed = [name for name in ("S1", "S2", "S3", "S4") if name in wanted]
    if speed:
        guarded(speed, lambda: speeds(speed))
    passed = all(RESULTS.get(name) for name in wanted)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
