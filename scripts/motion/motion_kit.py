"""What the motion gate and the smooth scrolling gate share: the test clock, the motion lines of the control record,
the rulebook's easing curve worked out on its own, and a window that runs on the test clock.

The contract both gates read is scripts/window-chrome/RECORD.md, section "Motion"; in short:

  BOLTTY_TEST_CLOCK=<file>   (a build with control-faults) the window's motion time is the whole number of
                             milliseconds in <file>, not the monotonic clock. The window draws a frame when the
                             number changes while some motion is in progress, and never because real time passed.
                             Every frame then writes {"record":"frame","n":N,"clock_ms":T} after its other lines.
  {"record":"motion",...}    one line per moving element: name, key, clock_ms, progress (the linear share of the
                             motion's time, 1 at rest), done, animated, and the element's drawn values.

The expected values come from the plan's table and the rulebook's curve, cubic-bezier(0.16, 1, 0.3, 1), computed
here by halving, independently of the window's own code.
"""

from __future__ import annotations

import contextlib
import os
import shutil
import sys
import time
from collections.abc import Callable, Iterator
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
SCRIPTS = HERE.parent
sys.path.insert(0, str(SCRIPTS / "window-chrome"))
sys.path.insert(0, str(SCRIPTS / "side-tabs"))
sys.path.insert(0, str(SCRIPTS))

from pane_gate_kit import BASE_CONFIG, Fail, PaneWindow, Suite, need, shown, wait

CLOCK_VARIABLE = "BOLTTY_TEST_CLOCK"
WHEEL_PIXELS_VARIABLE = "BOLTTY_TEST_WHEEL_PIXELS"
CLOCK_START = 100_000
# How long a window may take to draw the frame a clock step or an input asks for, in real seconds.
FRAME_WAIT = 3.0
# A still clock: how long the gate waits to be sure no frame comes, in real seconds.
QUIET_WAIT = 0.6
PX = 1.0
OPACITY = 0.02
EASING = (0.16, 1.0, 0.3, 1.0)

# Every window of these gates: AI features on (the harness writes that choice), animations on, no blink, one pane.
MOTION_CONFIG: dict[str, Any] = {**BASE_CONFIG, "animations": True, "cursor_blink": "off"}


def _bezier(at: float, first: float, second: float) -> float:
    rest = 1.0 - at
    return 3.0 * rest * rest * at * first + 3.0 * rest * at * at * second + at * at * at


def ease(fraction: float) -> float:
    """The rulebook's curve at `fraction` of the time (0 to 1), as CSS draws cubic-bezier(0.16, 1, 0.3, 1)."""
    if fraction <= 0.0:
        return 0.0
    if fraction >= 1.0:
        return 1.0
    x1, y1, x2, y2 = EASING
    low, high = 0.0, 1.0
    for _ in range(60):
        middle = (low + high) / 2
        if _bezier(middle, x1, x2) < fraction:
            low = middle
        else:
            high = middle
    return _bezier((low + high) / 2, y1, y2)


def linear(fraction: float) -> float:
    return min(1.0, max(0.0, fraction))


class Clock:
    """The test clock's file: whole milliseconds, replaced atomically so the window never reads half a number."""

    def __init__(self, path: Path) -> None:
        self.path = path
        self.now = CLOCK_START
        self._write()

    def _write(self) -> None:
        part = self.path.with_name(self.path.name + ".new")
        part.write_text(f"{self.now}\n", encoding="utf-8")
        os.replace(part, self.path)

    def set(self, value: int) -> None:
        self.now = int(value)
        self._write()


def records_since(win: PaneWindow, mark: int) -> list[dict[str, Any]]:
    return win.records()[mark:]


def frames(lines: list[dict[str, Any]]) -> list[dict[str, Any]]:
    return [line for line in lines if line.get("record") == "frame"]


def motion_lines(lines: list[dict[str, Any]], name: str, key: str | None = None) -> list[dict[str, Any]]:
    return [
        line
        for line in lines
        if line.get("record") == "motion" and line.get("name") == name and (key is None or line.get("key") == key)
    ]


def latest_motion(win: PaneWindow, name: str, key: str) -> dict[str, Any] | None:
    found = motion_lines(win.records(), name, key)
    return found[-1] if found else None


def keys_of(win: PaneWindow, name: str) -> list[str]:
    """Every key that motion `name` has written a line for, in the order first seen."""
    seen: list[str] = []
    for line in motion_lines(win.records(), name):
        if line.get("key") not in seen:
            seen.append(str(line.get("key")))
    return seen


class ClockedWindow:
    """A PaneWindow driven by the test clock (None: the real clock), with the steps the gates take."""

    def __init__(self, win: PaneWindow, clock: Clock | None) -> None:
        self.win = win
        self.clock = clock

    def __getattr__(self, name: str) -> Any:
        return getattr(self.win, name)

    def mark(self) -> int:
        return len(self.win.records())

    def frame_at(self, value: int, mark: int, seconds: float = FRAME_WAIT) -> bool:
        """Whether a frame drawn at clock `value` was written after record line `mark`."""
        return bool(
            wait(lambda: any(f.get("clock_ms") == value for f in frames(records_since(self.win, mark))), seconds)
        )

    def step(self, milliseconds: int, expect_frame: bool = True) -> int:
        """Moves the clock on by `milliseconds`; with `expect_frame`, waits for the frame drawn at the new time and
        fails without one. Returns the new time."""
        assert self.clock is not None
        mark = self.mark()
        self.clock.set(self.clock.now + milliseconds)
        if expect_frame:
            need(self.frame_at(self.clock.now, mark), f"no frame drawn at clock {self.clock.now} (a motion in progress)")
        else:
            time.sleep(QUIET_WAIT)
        return self.clock.now

    def settle(self) -> None:
        """Lets every motion end: two seconds of test time in two steps, frames or not."""
        if self.clock is None:
            time.sleep(0.8)
            return
        for _ in range(2):
            self.clock.set(self.clock.now + 1000)
            time.sleep(0.4)

    def frames_drawn(self, mark: int) -> int:
        return len(frames(records_since(self.win, mark)))

    def act(self, action: Callable[[], None]) -> int:
        """Runs `action` (a click or a key) and returns the record mark taken just before it."""
        mark = self.mark()
        action()
        return mark

    def started(self, name: str, key: str, mark: int, seconds: float = FRAME_WAIT) -> dict[str, Any] | None:
        """The first motion line of (name, key) after `mark` that is not done: the motion's first frame."""

        def first() -> dict[str, Any] | None:
            return next((m for m in motion_lines(records_since(self.win, mark), name, key) if not m.get("done")), None)

        return wait(first, seconds)

    def line_at(self, name: str, key: str, value: int) -> dict[str, Any] | None:
        found = [m for m in motion_lines(self.win.records(), name, key) if m.get("clock_ms") == value]
        return found[-1] if found else None


@contextlib.contextmanager
def clocked_window(
    suite: Suite,
    config: dict[str, Any] | None = None,
    *,
    clock: bool = True,
    prompt: bool = True,
    extra_env: dict[str, str] | None = None,
    **options: Any,
) -> Iterator[ClockedWindow]:
    """A PaneWindow with MOTION_CONFIG plus `config`, on the test clock unless `clock` is false."""
    folder = suite.folder()
    env = dict(extra_env or {})
    test_clock = None
    if clock:
        test_clock = Clock(folder / "clock")
        env[CLOCK_VARIABLE] = str(test_clock.path)
    win = PaneWindow(folder, suite.app, {**MOTION_CONFIG, **(config or {})}, fault=suite.fault, keep=suite.keep,
                     extra_env=env, **options)
    try:
        if prompt:
            # With a still clock the window may hold the first frames' motions at their start; the prompt does not
            # wait for them.
            need(wait(win.at_prompt, 20), "the command input takes the keys")
        time.sleep(0.5)
        clocked = ClockedWindow(win, test_clock)
        clocked.settle()
        yield clocked
    finally:
        try:
            win.close()
        finally:
            if not suite.keep:
                shutil.rmtree(folder, ignore_errors=True)


def close(got: Any, want: float, tolerance: float) -> bool:
    return isinstance(got, (int, float)) and not isinstance(got, bool) and abs(float(got) - want) <= tolerance


def number(line: dict[str, Any] | None, field: str) -> float | None:
    value = (line or {}).get(field)
    return float(value) if isinstance(value, (int, float)) and not isinstance(value, bool) else None


def check_curve(
    problems: list[str],
    label: str,
    lines: dict[int, dict[str, Any] | None],
    duration: int,
    curve: Callable[[float], float],
    fields: dict[str, float],
    start: dict[str, Any] | None = None,
) -> None:
    """Checks the motion lines sampled at {elapsed ms: line} against `curve` over `duration`.

    `fields` maps each geometry field to its tolerance. The motion runs from the start line's values (`start`, else
    the line at 0) to the line at `duration`, which must be done with progress 1; every sample in between must hold
    progress elapsed/duration (within 0.02) and from + (to - from) x curve(elapsed / duration)."""
    first = start if start is not None else lines.get(0)
    last = lines.get(duration)
    if first is None:
        problems.append(f"{label}: no line at the motion's start")
        return
    if last is None:
        problems.append(f"{label}: no line at {duration} ms")
        return
    if not last.get("done") or not close(last.get("progress"), 1.0, 0.001):
        problems.append(f"{label}: at {duration} ms done {last.get('done')} progress {last.get('progress')}, want done")
    for field, tolerance in fields.items():
        begin, end = number(first, field), number(last, field)
        if begin is None or end is None:
            problems.append(f"{label}: no number {field!r} in its lines")
            continue
        for elapsed, line in sorted(lines.items()):
            if elapsed in (0, duration) and line is first:
                continue
            if line is None:
                problems.append(f"{label}: no line at {elapsed} ms")
                continue
            if elapsed < duration and line.get("done"):
                problems.append(f"{label}: done already at {elapsed} ms")
            if 0 < elapsed < duration and not close(line.get("progress"), elapsed / duration, 0.02):
                problems.append(f"{label}: progress {line.get('progress')} at {elapsed} ms, want {elapsed / duration:.3f}")
            want = begin + (end - begin) * curve(elapsed / duration)
            if not close(line.get(field), want, tolerance):
                problems.append(f"{label}: {field} {line.get(field)} at {elapsed} ms, want {want:.2f}")


def run_curve(
    win: ClockedWindow,
    name: str,
    key: str,
    action: Callable[[], None],
    duration: int,
    samples: tuple[int, ...],
    at_start: Callable[[dict[str, Any]], list[str]] | None = None,
) -> tuple[dict[int, dict[str, Any] | None], dict[str, Any] | None, list[str]]:
    """Presses (`action`) with the clock still, then steps it to each of `samples` (ms after the press, the last one
    the motion's duration). `at_start`, given the first line, checks what must hold while the clock still stands at
    the press. Returns {elapsed: line}, the line at rest before the press, and what went wrong on the way."""
    problems: list[str] = []
    assert win.clock is not None
    rest = latest_motion(win, name, key)
    mark = win.act(action)
    begin = win.clock.now
    first = win.started(name, key, mark)
    if first is None:
        return {}, rest, [f"{name} {key}: no motion line after the press"]
    if first.get("clock_ms") != begin:
        problems.append(f"{name} {key}: the motion starts at clock {first.get('clock_ms')}, the press was at {begin}")
    if not close(first.get("progress"), 0.0, 0.001):
        problems.append(f"{name} {key}: progress {first.get('progress')} in the press's frame, want 0")
    if at_start is not None:
        problems += at_start(first)
    lines: dict[int, dict[str, Any] | None] = {0: first}
    for elapsed in samples:
        try:
            win.step(begin + elapsed - win.clock.now)  # type: ignore[union-attr]
        except Fail as error:
            problems.append(f"{name} {key}: {error}")
            break
        lines[elapsed] = win.line_at(name, key, begin + elapsed)
    return lines, rest, problems


__all__ = [
    "CLOCK_VARIABLE",
    "MOTION_CONFIG",
    "OPACITY",
    "PX",
    "WHEEL_PIXELS_VARIABLE",
    "Clock",
    "ClockedWindow",
    "Fail",
    "Suite",
    "check_curve",
    "clocked_window",
    "close",
    "ease",
    "frames",
    "keys_of",
    "latest_motion",
    "linear",
    "motion_lines",
    "need",
    "number",
    "records_since",
    "run_curve",
    "shown",
    "wait",
]
