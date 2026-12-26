#!/usr/bin/env python3
"""A session server with nothing to do uses next to no processor time, however much its panes hold.

Usage: gate_quiet_server.py --server SERVER [--fault NAME] [--only S1,S2] [--keep]

The rig is gate_restore.py's: a private server with its own HOME, XDG folders and socket, a reboot being SIGKILL of the
server and of everything in its panes. The server looks at every pane a few times a second to keep what a restart
brings back; that look must not cost more the longer the panes' histories are, and must still do its work.

Checks (expected values fixed before the build):
  S1  restore_layout on, 20 panes of 160 columns with a full history of 10,000 lines each, all of it saved, nothing
      happening: the server uses at most 3% of one core over 20 s
  S2  a history cleared in a pane is gone from its saved file within 3 s, while the periodic save is 600 s away; the
      pane beside it keeps its saved file as it was
  S3  300 lines printed in a pane are saved within 10 s (restore_save_seconds 5), and after a reboot the pane shows the
      same 300 lines, in order, once

Prints "PASS Sn name" or "FAIL Sn name: why" per check, then "gate-quiet-server: PASS" (exit 0) or
"gate-quiet-server: FAIL Sn ..." (exit 1). FAULTS lists each planted fault and the checks it must fail.
"""

from __future__ import annotations

import argparse
import os
import sys
import time
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "window-chrome"))
sys.path.insert(0, str(HERE))
import gate_restore
from gate_restore import Server, Suite
from pane_gate_kit import Expect, need, take_lock, until, wait

GATE = "gate-quiet-server"
PANES = 20
HISTORY = 10_000
SECONDS = 20.0
MOST_PERCENT = 3.0
LINES = 300
CLEAR = "printf '\\033[H\\033[2J\\033[3J'\r"
TICK = os.sysconf("SC_CLK_TCK")
# Each planted fault and the checks that must fail with it.
FAULTS = {
    "history-size-from-text": ["S1"],
    "history-size-stuck": ["S2"],
}


def settings(seconds: int) -> dict[str, Any]:
    return {"restore_layout": True, "restore_save_seconds": seconds, "scrollback_lines": HISTORY}


def saved_text(server: Server, tab: str) -> str:
    """What the server saved of pane `tab`'s output; empty while there is no file."""
    path = server.restore_folder / f"{tab}.scrollback"
    return path.read_text(encoding="utf-8") if path.exists() else ""


def count_lines(server: Server, tab: str, word: str) -> None:
    """Prints `word`-1 to `word`-300 in pane `tab`; the typed line itself never holds one of them."""
    server.type(tab, f"for i in $(seq {LINES}); do echo {word}-$i; done\r")


def ticks(pid: int) -> int:
    """Processor time process `pid` has used, all its threads and none of its children, in clock ticks."""
    stat = Path(f"/proc/{pid}/stat").read_text(encoding="ascii")
    fields = stat[stat.rindex(")") + 2 :].split()
    return int(fields[11]) + int(fields[12])


def s1(suite: Suite, expect: Expect) -> None:
    with suite.server(settings(5)) as h:
        assert h.owner
        text = h.folder / "lines.txt"
        rows = (f"{n:06d} {'the quick brown fox jumps over the lazy dog ' * 2}{n}\n" for n in range(HISTORY + 500))
        text.write_text("".join(rows) + "filled\n", encoding="utf-8")
        tabs = [h.shell(h.home, rows=45, cols=160) for _ in range(PANES)]
        for tab in tabs:
            h.type(tab, f"cat {text}\r")
        for tab in tabs:
            until(lambda tab=tab: "\nfilled" in saved_text(h, tab), f"the output of {tab} saved", 40)
            total = h.owner.call(3, "history", tab_id=tab, limit=1)["total"]
            need(total == HISTORY, f"{tab} holds {total} lines of history, not {HISTORY}")
        time.sleep(2)
        before, start = ticks(h.pid), time.monotonic()
        time.sleep(SECONDS)
        percent = 100 * (ticks(h.pid) - before) / TICK / (time.monotonic() - start)
        print(f"     S1 the quiet server used {percent:.1f}% of a core", flush=True)
        expect.that(percent <= MOST_PERCENT, f"used {percent:.1f}% of a core, at most {MOST_PERCENT:g}% allowed")


def s2(suite: Suite, expect: Expect) -> None:
    with suite.server(settings(5)) as h:
        cleared, beside = h.shell(h.home), h.shell(h.home)
        count_lines(h, cleared, "gone")
        count_lines(h, beside, "kept")
        last = {cleared: f"gone-{LINES}", beside: f"kept-{LINES}"}
        for tab, line in last.items():
            until(lambda tab=tab, line=line: line in saved_text(h, tab), f"{line} saved", 10)
        # From here on no periodic save falls in the check: a line printed now stays out of the file.
        h.write_settings(settings(600))
        time.sleep(1)
        h.type(cleared, "echo later-$((40+2))\r")
        time.sleep(6)
        need("later-42" not in saved_text(h, cleared), "the periodic save still runs every few seconds")
        before = saved_text(h, beside)
        h.type(cleared, CLEAR)
        gone = wait(lambda: "gone-" not in saved_text(h, cleared), 3)
        expect.that(gone, "the cleared history was still in the saved file after 3 s")
        expect.equal("the other pane's saved file", saved_text(h, beside), before)


def s3(suite: Suite, expect: Expect) -> None:
    with suite.server(settings(5)) as h:
        tab = h.shell(h.home)
        count_lines(h, tab, "kept")
        saved = wait(lambda: f"kept-{LINES}" in saved_text(h, tab), 10)
        need(saved, "the output was not saved within 10 s")
        until(lambda: "state.json" in h.files(), "state.json written", 5)
        h.reboot()
        panes = h.panes()
        need(len(panes) == 1, f"{len(panes)} panes after the reboot, not 1")
        h.live(panes[0])
        shown = [row.strip() for row in h.text(panes[0]) if row.startswith("kept-")]
        expect.equal("the lines after the reboot", shown, [f"kept-{n}" for n in range(1, LINES + 1)])


CHECKS = {
    "S1": ("a quiet server with full histories", s1),
    "S2": ("a cleared history leaves its saved file at once", s2),
    "S3": ("output is saved and comes back", s3),
}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--server", required=True, help="the boltty-server program")
    parser.add_argument("--fault", choices=FAULTS)
    parser.add_argument("--only", help="comma-separated check numbers")
    parser.add_argument("--keep", action="store_true")
    arguments = parser.parse_args()
    wanted = arguments.only.split(",") if arguments.only else list(CHECKS)
    if unknown := [number for number in wanted if number not in CHECKS]:
        parser.error(f"unknown checks: {unknown}")
    take_lock(Path(__file__).resolve(), sys.argv[1:])
    gate_restore.GATE = GATE
    suite = Suite(Path(arguments.server).resolve(), None, arguments.fault, arguments.keep, False)
    for number in wanted:
        name, check = CHECKS[number]
        suite.run(number, name, check)
    return suite.finish()


if __name__ == "__main__":
    sys.exit(main())
