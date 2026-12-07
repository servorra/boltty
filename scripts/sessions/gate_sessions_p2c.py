#!/usr/bin/env python3
"""Sessions P2c gate: copy mode, the server's `rows` op and the text client's prefix-[ copy mode.

Usage: gate_sessions_p2c.py --app WINDOW --server SERVER --cli CLI [--fault NAME] [--only CM1,S20] [--keep]

As the P2b gate: private servers, the text client in a pty the gate owns (80 x 24, a bare environment) read with P2b's
reference terminal, panes that print fixed text from a file. The copied text is read back from the client's own OSC 52
(decoded); the copy cursor's place from where the client puts the terminal's cursor and from the status line's
`line N of T`. Every sequence's expected copy is worked out from the fixed text below before any run.

Checks (expected values fixed before the build; texts from the agreed contract, tmp/p2c/contract.md):
  R0   `rows`: one string per column, every kept line its own text after more output, first_kept/next/count bounds,
       a wide character and a soft wrap as the contract lays them out, the alternate screen alone, bad counts refused,
       the shared display_offset untouched
  R0m  `rows` masks as snapshot does (a token on one row and one wrapped over two); pane and agent connections are
       refused with no text
  CM1  vi keys: the table of sequences below, each one exact copy or cursor place
  CM2  history, a soft wrap joined with nothing, a wide character half selected, a rectangle
  CM3  keys in copy mode reach no pane; after q a key does
  CM4  50 new lines while copy mode is open: the view and the cursor's line unchanged, "50 new lines below"
  CM5  moving through history in copy mode leaves the shared display_offset at 0
  CM6  "Not found: TEXT", Esc keeps the place, "Nothing selected: ...", counts with commas, "Too long to copy: N bytes"
  CM7  y writes exactly one OSC 52 with attach_forward_clipboard off
  CM8  the status line in copy mode: " alpha COPY", "Moving · line N of T", the selection modes, the search prompt
  S19  vi (default): Ctrl+Space then Alt+W copies nothing
  S20  emacs: the emacs table of sequences; v then y copies nothing; Ctrl+G leaves
  S23c copy_keys = "x": attach refuses with the exact config text
The window (Ctrl+Shift+X; the copy-mode and copy-line landmarks; the clipboard read with xclip):
  CMW1 vi sequences copy exactly to the clipboard, the landmark's col and mode, the copy line's hints and count, Esc
       leaves, the palette offers Copy mode; emacs Ctrl+S beta, Ctrl+Space, Alt+F, Alt+W copies "beta"
  S26  window_copy_mode off: the chord's bytes reach the program, no copy mode, no palette entry; a text client's copy
       mode still opens
  W9   Settings > Terminal, group "Copy mode": "Keyboard copy mode" and "Copy mode keys" (vi | emacs) write their keys;
       Reset removes copy_keys

Planted faults (BOLTTY_CONTROL_FAULT) and the checks each must fail are in FAULTS below.

Prints "PASS Xn name" or "FAIL Xn name: why" per check, then "gate-sessions-p2c: PASS" or "... FAIL ..." (exit 1).
"""

from __future__ import annotations

import argparse
import base64
import json
import os
import re
import subprocess
import sys
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "window-chrome"))
sys.path.insert(0, str(HERE.parent))
from gate_sessions_p1 import Headless, front, raw_call
from gate_sessions_p2a import start_agent
from gate_sessions_p2b import LOGGER, Attached, Suite, logger, printer, set_config
from pane_gate_kit import Expect, need, take_lock, until, wait

GATE = "gate-sessions-p2c"
OPEN = "\x00["  # the prefix (Ctrl+Space), then [
ESC = "\x1b"
UP, DOWN, LEFT, RIGHT = "\x1b[A", "\x1b[B", "\x1b[D", "\x1b[C"
PGUP, PGDN = "\x1b[5~", "\x1b[6~"

TEXT = ["alpha beta gamma", "  indented line here", "one_two three-four", "last line"]
# vi sequences, each from the top line's first column (g 0), and the exact copy each ends with.
VI = [
    ("wvey", "beta"),
    ("wwvey", "gamma"),
    ("$v0y", "alpha beta gamma"),
    ("lllvly", "ha"),
    (RIGHT + RIGHT + "vly", "ph"),
    ("jv$y", "  indented line here"),
    ("j^vey", "indented"),
    ("jkjjvey", "one_two"),
    ("jjwvey", "three"),
    # e on a one-character word goes to the end of the next word (vi): "-" then "four".
    ("jjwwvey", "-four"),
    ("jj$bvey", "four"),
    (DOWN + "jkvey", "  indented"),
    ("l\x16jjly", "lp\n i\nne"),
    ("jVjy", "  indented line here\none_two three-four\n"),
    ("/three\rvey", "three"),
    ("/line\rnVy", "last line\n"),
    ("/line\rnNVy", "  indented line here\n"),
    ("jjj?beta\rvey", "beta"),
    ("HVy", "alpha beta gamma\n"),
    ("v\x1b" + "vy", "a"),
]
# emacs sequences, each from the top line's start (Alt+< Ctrl+A), and the exact copy.
EMACS = [
    ("\x06" * 6 + "\x00\x1bf\x1bw", "beta"),
    ("\x00\x05\x1bw", "alpha beta gamma"),
    ("\x0e\x00\x05\x1bw", "  indented line here"),
    ("\x0e\x0e\x0e\x10\x00\x05\x1bw", "one_two three-four"),
    ("\x05\x1bb\x00\x05\x1bw", "gamma"),
    ("\x05\x02\x00\x05\x1bw", "a"),
    ("\x06R\x0e\x0e\x06\x1bw", "l\n\nn"),
    ("\x13three\r\x00\x1bf\x1bw", "three"),
    ("\x0e\x0e\x12beta\r\x00\x1bf\x1bw", "beta"),
]


def copies(text: str) -> list[str]:
    """Every OSC 52 copy the client wrote, decoded."""
    return [base64.b64decode(m).decode("utf-8") for m in re.findall(r"\x1b\]52;c;([A-Za-z0-9+/=]*)\x07", text)]


def status(a: Attached) -> str:
    return a.screen().text(0).rstrip()


def line_of(a: Attached) -> tuple[int, int] | None:
    """(N, T) from the status line's `line N of T`."""
    m = re.search(r"line ([\d,]+) of ([\d,]+)", status(a))
    return (int(m.group(1).replace(",", "")), int(m.group(2).replace(",", ""))) if m else None


def in_copy(a: Attached) -> bool:
    return " COPY" in status(a)[:40]


def fixture(h: Headless, name: str = "alpha", before: list[str] | None = None, after: list[str] | None = None) -> str:
    lines = [*(before or []), *TEXT, *(after or [])]
    # Printed into a fresh pane with no clear first (a clear would leave a blank oldest line above the text).
    return printer(h, name, ("\r\n".join(lines) + "\r\n").encode())


def sequence(a: Attached, start: str, keys: str) -> list[str]:
    """Opens copy mode, goes to `start`, types `keys`; the copies written meanwhile."""
    before = len(copies(a.text()))
    a.write(OPEN)
    need(wait(lambda: in_copy(a), 3), f"copy mode did not open: {status(a)!r}")
    a.write(start)
    for part in re.findall(r"\x1b\[[0-9]*[~A-D]|\x1b.|.", keys, re.DOTALL):
        a.write(part)
    time.sleep(0.4)
    got = copies(a.text())[before:]
    if in_copy(a):
        a.write("q")
        time.sleep(0.3)
    return got


def run_table(suite: Suite, expect: Expect, keys: str, table: list[tuple[str, str]], start: str) -> None:
    with suite.headless({"copy_keys": keys} if keys != "vi" else None) as h:
        fixture(h)
        a = suite.attach(h, "alpha")
        try:
            need(a.shows("alpha beta gamma"), "the client did not draw")
            for keys_typed, want in table:
                got = sequence(a, start, keys_typed)
                expect.equal(f"{keys} {keys_typed!r}", got, [want])
        finally:
            a.close()


# ---------------------------------------------------------------- checks


def r0(suite: Suite, expect: Expect) -> None:
    with suite.headless({"scrollback_lines": 100}) as h:
        long = "W" * 69 + " wrapjoin" + "Z" * 22
        lines = [f"L{i:03d}" for i in range(300)] + [long, "ab中cd"]
        go = h.home / "go"
        blob = h.home / "r0.bin"
        blob.write_bytes(("\r\n".join(lines) + "\r\n").encode())
        script = (
            f"cat {blob}; while [ ! -e {go} ]; do sleep 0.1; done; i=0; while [ $i -lt 50 ]; do echo M$i; "
            "i=$((i+1)); done; exec sleep 600"
        )
        reply = raw_call(h.owner, 3, "session_new", name="r0", argv=["sh", "-c", script], cwd=str(h.home))
        need(reply.get("ok") is True, f"session_new: {reply.get('error')}")
        tab = str(reply["result"]["tab_id"])
        time.sleep(1.5)
        offset = h.owner.call(3, "snapshot", tab_id=tab)["snapshot"].get("display_offset")

        def rows(start: int, count: int) -> dict[str, Any]:
            return h.owner.call(3, "rows", tab_id=tab, **{"from": start, "count": count})

        def text(row: dict[str, Any]) -> str:
            return "".join(row["cells"]).rstrip()

        first = rows(0, 512)
        kept, nxt = first["first_kept"], first["next"]
        expect.that(kept > 0, f"nothing dropped with 100 lines of scrollback: first_kept {kept}")
        expect.equal("the first row returned", first["rows"][0]["line"] if first["rows"] else None, kept)
        expect.that(all(r["line"] < nxt for r in first["rows"]), "a row past next")
        expect.that(all(len(r["cells"]) == 80 for r in first["rows"]), "a row not 80 cells long")
        # The oldest kept line of a history that lost its start is masked whole (the line before it, gone, may have
        # held the start of a secret), as snapshots and history mask it; every other kept line reads its own text.
        oldest = next((r for r in first["rows"] if r["line"] == kept), None)
        expect.that(oldest is not None and set(oldest["cells"]) == {"*"}, "the oldest kept line is not masked whole")
        wrong = [r["line"] for r in first["rows"] if kept < r["line"] < 300 and text(r) != f"L{r['line']:03d}"]
        expect.equal(
            "kept lines reading another line's text",
            [(n, next(text(r) for r in first["rows"] if r["line"] == n)) for n in wrong[:3]],
            [],
        )
        by_text = {text(r): r for r in first["rows"]}
        head = next((r for r in first["rows"] if text(r).startswith("WWW")), None)
        if expect.that(head is not None, "no row of the long line"):
            tail = next((r for r in first["rows"] if r["line"] == head["line"] + 1), {})
            expect.equal("the long line's rows wrapped", (head["wrapped"], tail.get("wrapped")), (True, False))
            expect.equal("the long line joined", text(head) + text(tail), long)
        wide = by_text.get("ab中cd") or next((r for r in first["rows"] if "中" in r["cells"]), None)
        if expect.that(wide is not None, "no row with 中"):
            expect.equal("the wide row's cells", wide["cells"][:6], ["a", "b", "中", "", "c", "d"])
        expect.equal("count 5", len(rows(kept, 5)["rows"]), 5)
        go.write_text("", encoding="utf-8")
        time.sleep(1.5)
        later = rows(0, 512)
        moved = [
            r["line"] for r in later["rows"] if later["first_kept"] < r["line"] < 300 and text(r) != f"L{r['line']:03d}"
        ]
        expect.equal("line numbers after 50 more lines", moved[:5], [])
        expect.equal("next after 50 more lines", later["next"], nxt + 50)
        for bad in ({"from": 0, "count": 0}, {"from": 0, "count": 513}, {"from": "x", "count": 5}):
            reply = raw_call(h.owner, 3, "rows", tab_id=tab, **bad)
            expect.equal(f"rows {bad}", (reply.get("error") or {}).get("code"), "invalid_request")
        expect.equal(
            "display_offset", h.owner.call(3, "snapshot", tab_id=tab)["snapshot"].get("display_offset"), offset
        )
        alt = printer(h, "alt", b"\x1b[?1049h\x1b[Halt-one\r\nalt-two\r\n")
        screen = h.owner.call(3, "rows", tab_id=alt, **{"from": 0, "count": 512})
        expect.equal("alternate", screen.get("alternate"), True)
        height = h.owner.call(3, "snapshot", tab_id=alt)["snapshot"]["rows"]
        expect.that(len(screen["rows"]) <= height, f"the alternate screen gave {len(screen['rows'])} of {height} rows")
        expect.equal("first_kept on the alternate screen", screen["first_kept"], screen["rows"][0]["line"])
        expect.equal("its first rows", [text(r) for r in screen["rows"][:2]], ["alt-one", "alt-two"])


TOKEN_ROW = "ghp_" + "Rq7XoP2mN8vL4kT9wZ3yB6cD1fH5jG0aS2eU"
TOKEN_WRAP = "ghp_" + "Wd4Kp8Nq2Lx6Mz0Vb3Jc7Hf1Gt5Ys9Ra2Ue"


def r0m(suite: Suite, expect: Expect) -> None:
    with suite.headless({"scrollback_lines": 100}) as h:
        data = f"{TOKEN_ROW}\r\n{'x' * 70}{TOKEN_WRAP}\r\n" + "\r\n".join(f"pad{i}" for i in range(40)) + "\r\n"
        tab = printer(h, "secrets", data.encode())
        reply = h.owner.call(3, "rows", tab_id=tab, **{"from": 0, "count": 512})
        joined = "\n".join("".join(r["cells"]) for r in reply["rows"])
        flat = joined.replace("\n", "")
        for token in (TOKEN_ROW, TOKEN_WRAP):
            expect.that(token not in flat and token[:12] not in joined, f"{token[:8]} not masked in rows")
        expect.that("*" * 20 in flat, "no masked run in rows")
        cut = printer(h, "cut", ("\r\n".join(f"visible-{i:03d}" for i in range(400)) + "\r\n").encode())
        reply = h.owner.call(3, "rows", tab_id=cut, **{"from": 0, "count": 512})
        if reply["first_kept"] > 0:
            oldest = reply["rows"][0]
            expect.equal("the truncated history's oldest line", set(oldest["cells"]), {"*"})
            expect.that(
                "visible" not in "".join(oldest["cells"]), "the truncated history's oldest line is shown, not masked"
            )
        else:
            expect.that(False, "the history did not lose its start (scrollback 100 expected)")
        reply = raw_call(h.owner, 3, "session_new", name="pane", argv=["bash", "-i"], cwd=str(h.home))
        shell = str(reply["result"]["tab_id"])
        time.sleep(0.8)
        # A program in a pane (an agent's connection): rows is refused as snapshot is, with no text.
        agent = start_agent(h.owner, shell, h.home, "rows")
        rows_reply = agent.call({"v": 3, "op": "rows", "tab_id": tab, "from": 0, "count": 10})
        snap_reply = agent.call({"v": 3, "op": "snapshot", "tab_id": tab})
        expect.that(rows_reply.get("ok") is not True, f"a pane connection got rows: {str(rows_reply)[:200]}")
        expect.equal(
            "the refusal, as snapshot's",
            (rows_reply.get("error") or {}).get("code"),
            (snap_reply.get("error") or {}).get("code"),
        )


def cm1(suite: Suite, expect: Expect) -> None:
    run_table(suite, expect, "vi", VI, "g0")
    with suite.headless() as h:
        fixture(h, before=[f"h{i:03d}" for i in range(200)])
        a = suite.attach(h, "alpha")
        try:
            need(a.shows("alpha beta gamma"), "the client did not draw")
            a.write(OPEN)
            need(wait(lambda: in_copy(a), 3), "copy mode did not open")
            a.write("G")
            n, t = need(line_of(a), f"no count: {status(a)!r}")
            expect.equal("G: the newest line", n, t)
            for key, delta in (
                ("\x15", -11),
                ("\x04", 11),
                ("\x02", -23),
                ("\x06", 23),
                (PGUP, -23),
                (PGDN, 23),
                ("k", -1),
                ("j", 1),
            ):
                before = need(line_of(a), "no count")[0]
                a.write(key)
                expect.equal(f"{key!r} moves", need(line_of(a), "no count")[0] - before, delta)
            a.write("g")
            expect.equal("g: the oldest kept line", need(line_of(a), "no count")[0], 1)
            a.write("H")
            top = need(line_of(a), "no count")[0]
            a.write("M")
            expect.equal("M: the view's middle", need(line_of(a), "no count")[0] - top, 11)
            a.write("L")
            expect.equal("L: the view's bottom", need(line_of(a), "no count")[0] - top, 22)
            a.write("/alpha beta\r0$")
            vt = a.screen()
            expect.equal("$ on the last cell", vt.col, len(TEXT[0]) - 1)
            a.write("j^")
            expect.equal("^ on the first non-blank", a.screen().col, 2)
            a.write("q")
        finally:
            a.close()


def cm2(suite: Suite, expect: Expect) -> None:
    with suite.headless() as h:
        long = "W" * 69 + " wrapjoin" + "Z" * 22
        fixture(h, before=[f"h{i:03d}" for i in range(60)], after=[long, "ab中cd", "r1abcd", "r2efgh", "r3ijkl"])
        a = suite.attach(h, "alpha")
        try:
            need(a.shows("r3ijkl"), "the client did not draw")
            cases = [
                ("g0v" + "j" * 40 + "$y", "\n".join(f"h{i:03d}" for i in range(41))),
                ("/wrapjoin\rvey", "wrapjoin" + "Z" * 22),
                ("/wrapjoin\rVy", long + "\n"),
                ("/cd\rvhy", "中c"),
                ("/r1ab\rll\x16jjly", "ab\nef\nij"),
            ]
            for keys, want in cases:
                expect.equal(f"{keys!r}", sequence(a, "", keys), [want])
        finally:
            a.close()


def cm3(suite: Suite, expect: Expect) -> None:
    with suite.headless() as h:
        _, log = logger(h, "alpha", ("\r\n".join(TEXT) + "\r\n").encode())
        a = suite.attach(h, "alpha")
        try:
            need(a.shows("alpha beta gamma"), "the client did not draw")
            a.write(OPEN)
            need(wait(lambda: in_copy(a), 3), "copy mode did not open")
            for keys in ("x", "\r", "\x03", UP, "\x1b[200~p\x1b[201~", "zz"):
                a.write(keys)
            time.sleep(0.5)
            expect.equal("bytes the pane got in copy mode", log.read_text(), "")
            a.write("q")
            time.sleep(0.3)
            expect.that(not in_copy(a), "q did not leave copy mode")
            a.write("z")
            time.sleep(0.5)
            expect.equal("a key after q", log.read_text(), "7a")
        finally:
            a.close()


def cm4(suite: Suite, expect: Expect) -> None:
    with suite.headless() as h:
        go = h.home / "go"
        blob = h.home / "cm4.bin"
        blob.write_bytes(("\r\n".join(f"c{i:02d}" for i in range(30)) + "\r\n").encode())
        script = (
            f"cat {blob}; while [ ! -e {go} ]; do sleep 0.1; done; i=0; while [ $i -lt 50 ]; do echo n$i; "
            "i=$((i+1)); done; exec sleep 600"
        )
        raw_call(h.owner, 3, "session_new", name="alpha", argv=["sh", "-c", script], cwd=str(h.home))
        a = suite.attach(h, "alpha")
        try:
            need(a.shows("c29"), "the client did not draw")
            a.write(OPEN)
            need(wait(lambda: in_copy(a), 3), "copy mode did not open")
            a.write("k" * 10)
            time.sleep(0.4)
            view = a.screen().lines()[1:]
            n, t = need(line_of(a), "no count")
            go.write_text("", encoding="utf-8")
            time.sleep(1.5)
            # The view's last row was the live line (empty) when copy mode opened; it gets text, the rest stays.
            expect.equal("the view after 50 new lines", a.screen().lines()[1:-1], view[:-1])
            n2, t2 = need(line_of(a), f"no count: {status(a)!r}")
            expect.equal("N and T", (n2, t2), (n, t + 50))
            expect.that("· 50 new lines below" in status(a), f"status {status(a)!r}")
        finally:
            a.close()


def cm5(suite: Suite, expect: Expect) -> None:
    with suite.headless() as h:
        tab = fixture(h, before=[f"h{i:03d}" for i in range(200)])
        a = suite.attach(h, "alpha")
        try:
            need(a.shows("alpha beta gamma"), "the client did not draw")
            offsets = []
            a.write(OPEN)
            need(wait(lambda: in_copy(a), 3), "copy mode did not open")
            for key in ("g", PGDN, "\x15", "G", PGUP, "k" * 30):
                a.write(key)
                offsets.append(h.owner.call(3, "snapshot", tab_id=tab)["snapshot"].get("display_offset"))
            expect.equal("the shared display_offset while copy mode moves", set(offsets), {0})
        finally:
            a.close()


def cm6(suite: Suite, expect: Expect) -> None:
    with suite.headless({"scrollback_lines": 100000}) as h:
        fixture(h, before=[f"k{i:04d}" for i in range(1500)])
        a = suite.attach(h, "alpha")
        try:
            need(a.shows("alpha beta gamma"), "the client did not draw")
            a.write(OPEN)
            need(wait(lambda: in_copy(a), 3), "copy mode did not open")
            a.write("G")
            expect.that(re.search(r"line \d{1,3}(,\d{3})+ of \d{1,3}(,\d{3})+", status(a)), f"no commas: {status(a)!r}")
            before = line_of(a)
            a.write("/zzzz\r")
            expect.that("Not found: zzzz" in status(a), f"not found: {status(a)!r}")
            expect.equal("the cursor after Not found", line_of(a) or before, before)
            a.write("/thr")
            a.write(ESC)
            time.sleep(0.3)
            expect.equal("Esc in the prompt keeps the place", line_of(a), before)
            a.write("y")
            expect.that("Nothing selected: v begins a selection." in status(a), f"nothing selected: {status(a)!r}")
            expect.that(in_copy(a), "copy mode left after y with nothing selected")
            a.write("q")
        finally:
            a.close()
        big = h.home / "big.bin"
        big.write_bytes((("x" * 79 + "\r\n") * 13000).encode())
        raw_call(h.owner, 3, "session_new", name="big", argv=["sh", "-c", f"cat {big}; exec sleep 600"], cwd="/")
        time.sleep(3)
        b = suite.attach(h, "big")
        try:
            need(b.shows("xxxx"), "the big pane was not drawn")
            before = len(copies(b.text()))
            b.write(OPEN)
            need(wait(lambda: in_copy(b), 3), "copy mode did not open")
            seen = []
            for key in ("g", "V", "G", "k", "y"):
                b.write(key)
                wait(lambda: "Too long" in status(b), 20 if key == "y" else 3)
                seen.append(status(b).strip()[:60])
            expect.that("Too long to copy: 1,040,000 bytes" in status(b), f"too long: after g V G k y {seen}")
            expect.equal("copies of a text over 1,000,000 bytes", len(copies(b.text())) - before, 0)
            expect.that(in_copy(b), "copy mode left after a text too long")
        finally:
            b.close()


def cm7(suite: Suite, expect: Expect) -> None:
    with suite.headless() as h:
        need(not h.owner.call(3, "pane_commands_state").get("forward_clipboard"), "forward_clipboard is on")
        fixture(h)
        a = suite.attach(h, "alpha")
        try:
            need(a.shows("alpha beta gamma"), "the client did not draw")
            expect.equal("one copy with forwarding off", sequence(a, "g0", "wvey"), ["beta"])
        finally:
            a.close()


def cm8(suite: Suite, expect: Expect) -> None:
    with suite.headless() as h:
        fixture(h)
        a = suite.attach(h, "alpha")
        try:
            need(a.shows("alpha beta gamma"), "the client did not draw")
            a.write(OPEN)
            need(wait(lambda: in_copy(a), 3), "copy mode did not open")
            a.write("g0")
            expect.that(status(a).startswith(" alpha COPY"), f"flags: {status(a)!r}")
            expect.that(re.search(r"Moving · line \d+ of \d+", status(a)), f"moving: {status(a)!r}")
            for key, mode in (("v", "Selecting"), ("V", "Selecting lines"), ("\x16", "Selecting a block")):
                a.write(key)
                expect.that(re.search(rf"{mode} · line \d+ of \d+", status(a)), f"{mode}: {status(a)!r}")
            a.write("\x16")
            a.write("/thr")
            expect.that("/thr" in status(a), f"prompt: {status(a)!r}")
            a.write(ESC)
            a.write("q")
        finally:
            a.close()


def s19(suite: Suite, expect: Expect) -> None:
    with suite.headless() as h:
        fixture(h)
        a = suite.attach(h, "alpha")
        try:
            need(a.shows("alpha beta gamma"), "the client did not draw")
            expect.equal("vi: Ctrl+Space then Alt+W", sequence(a, "g0", "\x00\x1bw"), [])
        finally:
            a.close()


def s20(suite: Suite, expect: Expect) -> None:
    run_table(suite, expect, "emacs", EMACS, "\x1b<\x01")
    with suite.headless({"copy_keys": "emacs"}) as h:
        fixture(h)
        a = suite.attach(h, "alpha")
        try:
            need(a.shows("alpha beta gamma"), "the client did not draw")
            expect.equal("emacs: v then y", sequence(a, "\x1b<\x01", "vy"), [])
            a.write(OPEN)
            need(wait(lambda: in_copy(a), 3), "copy mode did not open")
            a.write("\x07")
            time.sleep(0.3)
            expect.that(not in_copy(a), "Ctrl+G did not leave")
        finally:
            a.close()


def s23c(suite: Suite, expect: Expect) -> None:
    with suite.headless() as h:
        fixture(h)
        set_config(h, {"copy_keys": "x"})
        a = suite.attach(h, "alpha")
        try:
            code = a.exited(5)
            expect.that(code not in (None, 0), f"exit {code}")
            expect.that('copy_keys must be "vi" or "emacs"' in a.text(), f"said {a.text()[-200:]!r}")
        finally:
            a.close()


# ---------------------------------------------------------------- the window (diff 2)

WINDOW_KEYS = {
    "\r": "Return",
    "\x1b": "Escape",
    "\x16": "ctrl+v",
    "\x00": "ctrl+space",
    "\x13": "ctrl+s",
    "\x05": "ctrl+e",
    "\x01": "ctrl+a",
}
VI_HINTS = "v select · V lines · Ctrl+V block · y copy · / search · q leave"


def press(win: Any, keys: str) -> None:
    """Types `keys` into the window: printable runs typed, the rest as named keys (Alt+X written as "\x1bx")."""
    for part in re.findall(r"\x1b[a-z<>]|[\x00-\x1f]|[^\x00-\x1f]+", keys):
        if part in WINDOW_KEYS:
            win.key(WINDOW_KEYS[part])
        elif len(part) == 2 and part[0] == "\x1b":
            win.key(f"alt+{part[1]}")
        else:
            win.type(part)
        time.sleep(0.15)


def clipboard(win: Any) -> str:
    return subprocess.run(
        ["xclip", "-o", "-selection", "clipboard"], env=win.env, capture_output=True, text=True, check=False
    ).stdout


def window_fixture(win: Any) -> str:
    pane = win.pane_of(0)
    text = win.home / "copy.txt"
    text.write_text("\n".join(TEXT) + "\n", encoding="utf-8")
    win.input_to(pane, f"clear; cat {text}\r")
    until(
        lambda: any("last line" in r for r in win.owner.call(4, "screen", tab_id=pane).get("lines", [])),
        "the text in the window's pane",
        10,
    )
    return pane


def copy_open(win: Any) -> bool:
    return bool(win.line_of("copy-mode", 0))


def window_copy(win: Any, keys: str) -> str:
    """Opens copy mode with Ctrl+Shift+X, types `keys` (ending with the copy key) and returns the clipboard."""
    win.set_clipboard("before")
    front(win)
    win.key("ctrl+shift+x")
    need(wait(lambda: copy_open(win), 3), "Ctrl+Shift+X did not open copy mode")
    press(win, keys)
    wait(lambda: not copy_open(win), 3)
    return clipboard(win)


def cmw1(suite: Suite, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical"}) as win:
        window_fixture(win)
        for keys, want in (
            ("/alpha beta\rwvey", "beta"),
            ("/indented\rv$y", "indented line here"),
            ("/one_two\rVy", "one_two three-four\n"),
            ("/alpha beta\rl\x16jly", "lp\n i"),
        ):
            expect.equal(f"window vi {keys!r}", window_copy(win, keys), want)
        front(win)
        win.key("ctrl+shift+x")
        need(wait(lambda: copy_open(win), 3), "copy mode did not open")
        press(win, "/alpha beta\r")
        mark = win.line_of("copy-mode", 0) or {}
        expect.equal("the copy-mode landmark after the search", (mark.get("col"), mark.get("mode")), (0, "Moving"))
        line = str((win.line_of("copy-line", 0) or {}).get("text", ""))
        expect.that(VI_HINTS in line and re.search(r"line [\d,]+ of [\d,]+", line), f"copy-line {line!r}")
        press(win, "v")
        expect.equal("mode after v", (win.line_of("copy-mode", 0) or {}).get("mode"), "Selecting")
        press(win, "\x1b")
        expect.that(wait(lambda: not copy_open(win), 3), "Esc did not leave copy mode")
        expect.that("Copy mode" in win.palette("Copy mode"), "the palette has no Copy mode")
        win.key("Escape")
    with suite.window({"tab_style": "vertical", "copy_keys": "emacs"}) as win:
        window_fixture(win)
        got = window_copy(win, "\x13beta\r\x00\x1bf\x1bw")
        expect.equal("window emacs Ctrl+S beta, Ctrl+Space, Alt+F, Alt+W", got, "beta")


def s26(suite: Suite, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical", "window_copy_mode": False}) as win:
        pane = win.pane_of(0)
        script = win.home / "logger.py"
        script.write_text(LOGGER, encoding="utf-8")
        log = win.home / "chord.log"
        log.write_text("", encoding="utf-8")
        win.input_to(pane, f"python3 {script} {log}\r")
        time.sleep(1)
        front(win)
        win.key("ctrl+shift+x")
        time.sleep(0.8)
        expect.that(not copy_open(win), "copy mode opened with window_copy_mode off")
        expect.that(log.read_text() != "", "Ctrl+Shift+X's bytes did not reach the program")
        expect.that("Copy mode" not in win.palette("Copy mode"), "the palette lists Copy mode while it is off")
        win.key("Escape")
        # The text client's copy mode does not depend on the window's setting.
        reply = raw_call(
            win.owner, 3, "session_new", name="client", argv=["sh", "-c", "echo client-text; exec sleep 600"], cwd="/"
        )
        need(reply.get("ok") is True, f"session_new: {reply.get('error')}")
        env = {
            "TERM": "xterm-256color",
            "HOME": str(win.home),
            "PATH": "/usr/bin:/bin",
            "XDG_CONFIG_HOME": str(win.work / "client-config"),
            "LANG": "C.UTF-8",
        }
        a = Attached(suite.cli_path, ["--socket", str(win.work / "window.sock"), "attach", "client"], env)
        try:
            need(a.shows("client-text"), "the text client did not draw")
            a.write(OPEN)
            expect.that(wait(lambda: in_copy(a), 3), "the text client's copy mode did not open")
            a.write("q")
        finally:
            a.close()


def w9(suite: Suite, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical"}) as win:
        win.open_settings("Terminal")
        labels = json.dumps(list(win.landmark_lines("settings-group-label").values()), ensure_ascii=False)
        expect.that("Copy mode" in labels, "no group label Copy mode")
        for key, title in (("window_copy_mode", "Keyboard copy mode"), ("copy_keys", "Copy mode keys")):
            row = win.settings_row(key)
            if not expect.that(row is not None, f"no {key} row"):
                continue
            drawn = (win.landmark_lines("settings-row-title").get(row[0].get("index")) or {}).get("text")
            expect.equal(f"{key}: title", drawn, title)
        keys_row = need(win.settings_row("copy_keys"), "no copy_keys row")
        segments = [str(c.get("label")) for c in keys_row[1] if c.get("kind") == "segment"]
        expect.equal("copy_keys segments", segments, ["vi", "emacs"])
        emacs = next((c for c in keys_row[1] if c.get("label") == "emacs"), None)
        if expect.that(emacs is not None, "no emacs segment"):
            win.click_control(emacs)
            expect.that(wait(lambda: win.config_values().get("copy_keys") == "emacs", 3), "emacs not written")
            reset = next(
                (c for c in need(win.settings_row("copy_keys"), "no row")[1] if c.get("label") == "Reset to default"),
                None,
            )
            if expect.that(reset is not None, "no Reset to default"):
                win.click_control(reset)
                expect.that(wait(lambda: "copy_keys" not in win.config_values(), 3), "Reset left copy_keys")
        switch = next(
            (c for c in need(win.settings_row("window_copy_mode"), "no row")[1] if c.get("checked") is not None), None
        )
        if expect.that(switch is not None, "no switch"):
            win.click_control(switch)
            expect.that(wait(lambda: win.config_values().get("window_copy_mode") is False, 3), "off not written")


CHECKS: dict[str, tuple[str, Callable[[Suite, Expect], None]]] = {
    "R0": ("rows-op", r0),
    "R0m": ("rows-masked", r0m),
    "CM1": ("vi-table", cm1),
    "CM2": ("selections", cm2),
    "CM3": ("keys-stay", cm3),
    "CM4": ("view-stays", cm4),
    "CM5": ("shared-view-untouched", cm5),
    "CM6": ("messages", cm6),
    "CM7": ("own-copy", cm7),
    "CM8": ("status-line", cm8),
    "S19": ("vi-default", s19),
    "S20": ("emacs-table", s20),
    "S23c": ("copy-keys-strict", s23c),
    "CMW1": ("window-copy", cmw1),
    "S26": ("window-copy-setting", s26),
    "W9": ("settings-rows", w9),
}
# Each planted fault (BOLTTY_CONTROL_FAULT) and the checks it must fail; every other check passes under it.
FAULTS: dict[str, list[str]] = {
    "copy-keys-reach-pane": ["CM3"],
    "copy-vi-excludes-cursor": ["CM1", "CM2"],
    "copy-wrap-newline": ["CM2"],
    "copy-follows-output": ["CM4"],
    "copy-scrolls-shared-view": ["CM5"],
    "rows-unmasked": ["R0m"],
    "copy-mode-off-ignored": ["S26"],
    "session-setting-ignored": ["CMW1", "S26"],
}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--app", required=True, help="the window program")
    parser.add_argument("--server", required=True, help="the boltty-server program")
    parser.add_argument("--cli", required=True, help="the boltty-cli program")
    parser.add_argument("--fault", choices=FAULTS)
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
