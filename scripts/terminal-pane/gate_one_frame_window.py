#!/usr/bin/env python3
"""Gate: a window draws one frame for a program's redraw, none twice and none for a hidden pane (W1 to W5).

Usage:
  gate_one_frame_window.py --app WINDOW --server SERVER [--old-app WINDOW] [--fault NAME] [--only W1,W3] [--keep]

A window of 1800 x 1050 in a private sway without a screen, its pane's program gate_one_frame.py's stand-in; the frames
come from the window's frame trace (BOLTTY_FRAME_TRACE), one `draw` line each. A software display would not do: there a
frame of this size takes about 70 ms, and frames are left out. BOLTTY_GATE_RENDER_NODE names the graphics card's node
(such as /dev/dri/renderD128) when sway should not choose. The cursor does not blink and nothing moves.

Checks, expected results fixed before the run:
  W1  marked      10 marked redraws in 1 s, ten times: 10 or 11 frames each time.
  W2  unmarked    the same without the marks: 10 or 11 frames each time.
  W3  status      a status line changed 10 times in 1 s: 10 or 11 frames, the last after the last change.
  W4  keys        100 keys, one every 50 ms, to a program that echoes them raw, in this window and in --old-app's in
                  turns: a frame for every key and at most 2 more in all, and from the key to the end of its frame the
                  median is at most 2 ms above the old window's. The two are for the window's look at its panes once a
                  second, which learns that the program is busy and draws that; 2.6.7 has one such frame as well.
  W5  hidden      a hidden pane redrawing 10 times a second for 6 s, marked and then unmarked: at most one frame in
                  the first 3 s, in which its tab is marked unread, and none after that.

Planted faults (BOLTTY_CONTROL_FAULT, in the server) and the checks each must fail are in FAULTS below.

Prints "PASS Wn name" or "FAIL Wn name: why", then "gate-one-frame-window: PASS" (exit 0) or "... FAIL Wn ..." (exit 1).
It counts frames, so it runs alone.
"""

from __future__ import annotations

import argparse
import os
import re
import shutil
import statistics
import subprocess
import sys
import time
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from pathlib import Path

HERE = Path(__file__).resolve().parent
for _folder in (HERE, HERE.parent, HERE.parent / "window-chrome", HERE.parent / "sessions"):
    if str(_folder) not in sys.path:
        sys.path.insert(0, str(_folder))

import gate_one_frame as frames
from boltty_config_xml import mark_logo_shown
from gate_restore import Server
from pane_gate_kit import Expect, Fail, need, wait

SIZE = "1800x1050"
SWAY = f"""xwayland disable
output HEADLESS-1 mode --custom {SIZE}@60Hz
default_border none
focus_follows_mouse no
"""
SETTINGS = {
    "post_ai": False,
    "tab_style": "vertical",
    "tools_panel": "off",
    "restore_layout": False,
    "animations": False,
    "cursor_blink": "off",
    "command_input": "classic",
    # It counts the server's minutes, which draws a frame of its own.
    "status_line": "hide",
}


class Window:
    """A window on `server` with `tabs` shells, the last of them in front."""

    def __init__(self, server: Server, app: Path, tabs: int = 1) -> None:
        self.server, self.trace, self.processes = server, server.folder / "frames.csv", []
        self.tabs = [server.shell(server.home) for _ in range(tabs)]
        config = server.folder / "sway.conf"
        config.write_text(SWAY, encoding="utf-8")
        clean = {
            "HOME": str(server.home),
            "PATH": "/usr/bin:/bin",
            "XDG_RUNTIME_DIR": str(server.runtime),
            "WLR_BACKENDS": "headless",
            "WLR_LIBINPUT_NO_DEVICES": "1",
        }
        if node := os.environ.get("BOLTTY_GATE_RENDER_NODE"):
            clean["WLR_RENDER_DRM_DEVICE"] = node
        self.start(["sway", "--unsupported-gpu", "-c", str(config)], clean, "sway.err")
        sockets = lambda: sorted(server.runtime.glob("wayland-*.lock"))
        need(wait(sockets, 15), "sway opened no display")
        mark_logo_shown(str(server.state))
        env = server.env() | {
            "WAYLAND_DISPLAY": sockets()[0].name.removesuffix(".lock"),
            "BOLTTY_FRAME_TRACE": str(self.trace),
            "GSETTINGS_BACKEND": "memory",
        }
        env.pop("BOLTTY_CONTROL_FAULT", None)
        self.start(
            [str(app), "--socket", str(server.sock), "--config", str(server.config), "--size", SIZE], env, "window.err"
        )
        need(wait(lambda: self.trace.exists() and self.draws(), 40), "the window drew no frame")
        time.sleep(4)
        space = server.workspace()
        self.shown = space["groups"][space.get("active", 0)]["focus"]
        self.hidden = [tab for tab in self.tabs if tab != self.shown]

    def start(self, command: list[str], env: dict[str, str], log: str) -> None:
        with (self.server.folder / log).open("wb") as error:
            self.processes.append(
                subprocess.Popen(
                    command, env=env, cwd=self.server.home, stdin=subprocess.DEVNULL, stdout=error, stderr=error
                )
            )

    def draws(self) -> list[float]:
        """When each frame was drawn, on the monotonic clock."""
        rows = [line.split(",") for line in self.trace.read_text().splitlines()]
        zero = next((int(row[1]) for row in rows if row[0] == "clock"), None)
        if zero is None:
            return []
        shift = time.monotonic() - time.time()
        return [(zero + int(row[1])) / 1e6 + shift for row in rows if row[0] == "draw" and len(row) == 4]

    def between(self, begin: float, end: float) -> list[float]:
        return [when for when in self.draws() if begin <= when <= end]

    def runs(self, tab: str, *words: str) -> tuple[float, float]:
        """Runs the stand-in in `tab` and gives when it began and ended."""
        log = self.server.home / "stand.log"
        log.unlink(missing_ok=True)
        self.server.type(tab, f"stand-in {' '.join(words)}\r")
        marks = lambda: dict(reversed(line.split()) for line in log.read_text().splitlines()) if log.exists() else {}
        need(wait(lambda: "end" in marks(), 30, 0.02), f"stand-in {words} did not end")
        found = marks()
        time.sleep(0.4)
        self.server.type(tab, "\x03")
        return float(found["begin"]), float(found["end"])

    def close(self) -> None:
        for process in reversed(self.processes):
            process.terminate()
            try:
                process.wait(10)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()


@contextmanager
def window(suite: frames.Suite, app: Path, program: Path | None = None, tabs: int = 1) -> Iterator[Window]:
    with suite.server(program) as server:
        server.write_settings(SETTINGS)
        win = None
        try:
            win = Window(server, app, tabs)
            yield win
        finally:
            if win:
                win.close()


def counted(suite: frames.Suite, expect: Expect, kind: str) -> None:
    counts = []
    with window(suite, suite.app) as win:
        for _ in range(10):
            begin, end = win.runs(win.shown, "redraws", kind, "10", "0.1")
            counts.append(len(win.between(begin, end + 0.3)))
            time.sleep(0.7)
    print(f"measured {kind}: frames for 10 redraws {counts}", flush=True)
    expect.that(all(count in (10, 11) for count in counts), f"frames for 10 redraws {counts}, want 10 or 11")


def w1(suite: frames.Suite, expect: Expect) -> None:
    counted(suite, expect, "marked")


def w2(suite: frames.Suite, expect: Expect) -> None:
    counted(suite, expect, "unmarked")


def w3(suite: frames.Suite, expect: Expect) -> None:
    with window(suite, suite.app) as win:
        begin, end = win.runs(win.shown, "status", "10", "0.1")
        drawn = win.between(begin, end + 0.3)
    expect.that(len(drawn) in (10, 11), f"{len(drawn)} frames for 10 changes, want 10 or 11")
    # The last change comes one pause before the end.
    expect.that(bool(drawn) and drawn[-1] >= end - 0.1, "no frame after the last change")


def w4(suite: frames.Suite, expect: Expect) -> None:
    old = need(suite.old_app, "W4 needs --old-app")
    with window(suite, suite.app) as new_window, window(suite, old, old.with_name("boltty-server")) as old_window:
        both = {"new": new_window, "old": old_window}
        for win in both.values():
            win.server.type(win.shown, "stand-in echo\r")
        # The window looks at each pane once a second and draws what it learns of a new program, once.
        time.sleep(6)
        keys: dict[str, list[float]] = {"new": [], "old": []}
        for number in range(100):
            for name in ("new", "old") if number % 2 else ("old", "new"):
                keys[name].append(time.monotonic())
                both[name].server.type(both[name].shown, "ab"[number % 2])
                time.sleep(0.05)
        time.sleep(0.5)
        middle = {}
        for name, win in both.items():
            drawn = win.draws()
            steps = [*keys[name][1:], keys[name][-1] + 0.5]
            per_key = [
                [when for when in drawn if key <= when < after] for key, after in zip(keys[name], steps, strict=True)
            ]
            middle[name] = statistics.median(
                (found[0] - key) * 1000 for found, key in zip(per_key, keys[name], strict=True) if found
            )
            counts = [len(found) for found in per_key]
            print(
                f"measured W4: {name}: frames for the keys that had not one { {k + 1: n for k, n in enumerate(counts) if n != 1} }",
                flush=True,
            )
            if name == "new":
                expect.that(0 not in counts, f"{counts.count(0)} keys without a frame")
                expect.that(sum(counts) <= 102, f"{sum(counts)} frames for 100 keys, want at most 102")
    print(f"measured W4: key to frame, median {middle['new']:.1f} ms (old {middle['old']:.1f})", flush=True)
    expect.that(
        middle["new"] <= middle["old"] + 2, f"median {middle['new']:.1f} ms, the old window's {middle['old']:.1f}"
    )


def w5(suite: frames.Suite, expect: Expect) -> None:
    with window(suite, suite.app, tabs=2) as win:
        [hidden] = need(len(win.hidden) == 1 and win.hidden, "one of the two tabs is hidden")
        for kind in ("marked", "unmarked"):
            begin, end = win.runs(hidden, "redraws", kind, "60", "0.1")
            first, drawn = win.between(begin, begin + 3), win.between(begin + 3, end)
            expect.that(len(first) <= 1, f"{len(first)} frames in the first 3 s ({kind}), want at most 1")
            expect.that(not drawn, f"{len(drawn)} frames while a hidden pane redraws ({kind}), want none")
            time.sleep(1)


CHECKS: dict[str, tuple[str, Callable[[frames.Suite, Expect], None]]] = {
    "W1": ("marked", w1),
    "W2": ("unmarked", w2),
    "W3": ("status", w3),
    "W4": ("keys", w4),
    "W5": ("hidden", w5),
}
# held-redraw-is-a-change fails F1 and F2 of the server's gate only: the wait after a large piece hides it from a window.
FAULTS: dict[str, list[str]] = {
    "large-piece-told-at-once": ["W2"],
    "every-piece-waits": ["W4"],
}


def main() -> int:
    parser = argparse.ArgumentParser(description="Gate for one frame per redraw; see the text at the top.")
    parser.add_argument("--app", type=Path, required=True, help="the window")
    parser.add_argument("--server", required=True, help="the boltty-server program")
    parser.add_argument("--old-app", type=Path, help="W4: a window from before this change, its server beside it")
    parser.add_argument("--fault", choices=FAULTS)
    parser.add_argument("--only", default="", help="comma-separated check numbers")
    parser.add_argument("--keep", action="store_true")
    args = parser.parse_args()
    args.old_server = None
    chosen = [name for name in args.only.split(",") if name] or (FAULTS[args.fault] if args.fault else list(CHECKS))
    if unknown := set(chosen) - set(CHECKS):
        parser.error(f"unknown checks: {', '.join(sorted(unknown))}")
    suite, failed = frames.Suite(args), []
    suite.app, suite.old_app = args.app.resolve(), args.old_app and args.old_app.resolve()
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
    print(f"gate-one-frame-window: {'FAIL ' + ' '.join(failed) if failed else 'PASS'}")
    return int(bool(failed))


if __name__ == "__main__":
    sys.exit(main())
