#!/usr/bin/env python3
"""Gates CL1 to CL5: change-count load on a large repository with no commits.

Usage: gate_change_counts_load.py [--app PATH] [--only CL1,CL2,...] [--fault NAME] [--keep]

Fixture (under the gate's own temporary folder):
  big    a git repository with no commits holding:
           - 100,000 small untracked text files in 100 folders (d000..d099, 1,000 files each):
             99,999 files of 5 bytes (1 line, "line\\n") and d000/f000.txt of 8 bytes (4 lines,
             "a\\nb\\nc\\nd\\n"), totalling 100,003 lines and 500,003 bytes;
           - sparse.bin: a 1 GiB sparse file starting with a NUL byte (0 lines, binary);
           - large.txt: a 200 MiB text file of 3,276,496 lines (3,276,495 lines of 64 bytes plus
             one final 19,520-byte line), totalling 209,715,200 bytes.
         In all: 100,002 files, 3,376,499 added lines (+3376k badge, "100002 files +3376k" chip),
         210,215,203 text bytes. Adding 3 lines crosses the k-rounding threshold to 3,376,502
         (+3377k), and replacing d000/f000.txt with an 8-byte 1-line file returns it to +3376k.
  clean  a small committed clean repository (12 tabs for the CL4 draw-time comparison).
  small  a small committed repository with one untracked line (the second shown tree for CL3).

Expected results, fixed before the run:
  CL1 quiet       rchar in the window's /proc/<pid>/io over the 20 s after the second read of big
                  has ended: at most 20 MiB.
  CL2 first-read  rchar over the first read of big: at most TEXT_BYTES + 20 MiB (the 1 GiB sparse
                  binary is not read past its first chunk).
  CL3 cadence     from BOLTTY_CHANGES_LOG, the wait between two starts on big obeys
                  max(2 s, 10 x D) capped at 60 s, and small shown beside it is still read again
                  within 2 s plus any read under way plus 0.5 s.
  CL4 draw-time   200 typed keys: median draw time per key frame (BOLTTY_FRAME_TRACE) in big at
                  most 1.25 x clean's plus 0.5 ms, and p95 at most 1.5 x clean's plus 1.0 ms.
  CL5 exact       badge "+3376k" and chip "100002 files +3376k"; after one untracked file gains
                  3 lines, "+3377k" within the CL3 wait plus one read plus 1 s; after d000/f000.txt
                  is replaced with the same size and mtime (different ctime), "+3376k" within the
                  same bound.

Planted faults (BOLTTY_CONTROL_FAULT), each failing its check:
  untracked-recount   CL1
  binary-read-whole   CL2
  slow-tree-no-wait   CL3
  totals-every-frame  CL4
"""

from __future__ import annotations

import ctypes
import itertools
import os
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(REPO / "scripts/window-chrome"))
import chrome_harness
from chrome_harness import Fail, until
from gate_change_counts import committed, drawn, git, unfold_all, wait
from side_window import SideWindow

chrome_harness.LOGICAL_W, chrome_harness.LOGICAL_H = 1800, 1000

ARGS = sys.argv[1:]


def arg(name: str, default: str | None = None) -> str | None:
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(arg("--app", os.environ.get("BOLTTY_BIN", str(REPO / "target/release/boltty")))).resolve()
FAULT = arg("--fault")
ONLY = set((arg("--only") or "").split(",")) - {""}
KEEP = "--keep" in ARGS

FOLDERS = 100
PER_FOLDER = 1000
SMALL_FILES = FOLDERS * PER_FOLDER
SMALL_CONTENT = b"line\n"
CTIME_TARGET_REL = Path("d000/f000.txt")
CTIME_BEFORE = b"a\nb\nc\nd\n"  # 8 bytes, 4 lines
CTIME_AFTER = b"aaaaaaa\n"  # 8 bytes, 1 line (-3 lines)
APPEND_TARGET_REL = Path("d000/f001.txt")
APPEND_LINES = b"extra 1\nextra 2\nextra 3\n"  # +3 lines

SPARSE_BYTES = 1 << 30
LARGE_BYTES = 200 * 1024 * 1024
LARGE_FULL_LINES = 3_276_495
LARGE_LINE_BYTES = 64
LARGE_TAIL_BYTES = LARGE_BYTES - LARGE_FULL_LINES * LARGE_LINE_BYTES
LARGE_LINES = LARGE_FULL_LINES + 1  # 3,276,496

TOTAL_FILES = SMALL_FILES + 2  # 100,002
TOTAL_LINES = (SMALL_FILES - 1) * 1 + 4 + LARGE_LINES  # 3,376,499
TEXT_BYTES = (SMALL_FILES - 1) * len(SMALL_CONTENT) + len(CTIME_BEFORE) + LARGE_BYTES  # 210,215,203

BADGE_INITIAL = "+3376k"
CHIP_INITIAL = f"{TOTAL_FILES} files {BADGE_INITIAL}"
BADGE_PLUS3 = "+3377k"
CHIP_PLUS3 = f"{TOTAL_FILES} files {BADGE_PLUS3}"

TABS = 12
KEYS_COUNT = 200
KEY_GAP_S = 0.03
READ_MARGIN_BYTES = 20 * 1024 * 1024
CL1_WINDOW_S = 20.0
CL1_LIMIT_BYTES = 20 * 1024 * 1024
FIRST_READ_TIMEOUT = 120.0
SMALL_READ_BASE_S = 2.0
SMALL_READ_SLACK_S = 0.5
BACKOFF_MIN_S = 2.0
BACKOFF_MAX_S = 60.0
BACKOFF_FACTOR = 10.0

NAMES = {
    "CL1": "quiet",
    "CL2": "first-read",
    "CL3": "cadence",
    "CL4": "draw-time",
    "CL5": "exact",
}
FAULTS = {
    "untracked-recount": "CL1",
    "binary-read-whole": "CL2",
    "slow-tree-no-wait": "CL3",
    "totals-every-frame": "CL4",
}
results: dict[str, bool] = {}


def check(number: str, passed: bool, why: str = "") -> None:
    if number in results:
        return
    results[number] = bool(passed)
    print(
        f"PASS {number} {NAMES[number]}" if passed else f"FAIL {number} {NAMES[number]}: {why}",
        flush=True,
    )


def chosen() -> list[str]:
    return [n for n in NAMES if not ONLY or n in ONLY]


def percentile(values: list[float], q: float) -> float:
    ordered = sorted(values)
    return ordered[min(len(ordered) - 1, int(q * len(ordered)))]


def backoff_for(duration_s: float) -> float:
    return min(BACKOFF_MAX_S, max(BACKOFF_MIN_S, BACKOFF_FACTOR * duration_s))


def mib(byte_count: int) -> float:
    return byte_count / (1024.0 * 1024.0)


# ---------------------------------------------------------------- XTest keys (after lag_rig.py)


class Keys:
    """Key presses through XTest on one open display connection."""

    def __init__(self, display: str) -> None:
        self.x11 = ctypes.CDLL("libX11.so.6")
        self.xtst = ctypes.CDLL("libXtst.so.6")
        self.x11.XOpenDisplay.restype = ctypes.c_void_p
        self.x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
        self.x11.XStringToKeysym.restype = ctypes.c_ulong
        self.x11.XStringToKeysym.argtypes = [ctypes.c_char_p]
        self.x11.XKeysymToKeycode.restype = ctypes.c_ubyte
        self.x11.XKeysymToKeycode.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
        self.x11.XFlush.argtypes = [ctypes.c_void_p]
        self.x11.XCloseDisplay.argtypes = [ctypes.c_void_p]
        self.xtst.XTestFakeKeyEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_int, ctypes.c_ulong]
        self.display = self.x11.XOpenDisplay(display.encode())
        if not self.display:
            raise Fail(f"cannot open display {display}")
        self._codes: dict[str, int] = {}

    def code(self, name: str) -> int:
        if name not in self._codes:
            self._codes[name] = self.x11.XKeysymToKeycode(
                self.display, self.x11.XStringToKeysym(name.encode())
            )
        return self._codes[name]

    def tap(self, name: str) -> float:
        code = self.code(name)
        self.xtst.XTestFakeKeyEvent(self.display, code, 1, 0)
        self.xtst.XTestFakeKeyEvent(self.display, code, 0, 0)
        self.x11.XFlush(self.display)
        return time.monotonic()

    def close(self) -> None:
        self.x11.XCloseDisplay(self.display)


# ---------------------------------------------------------------- fixtures


def make_big_repo(folder: Path) -> Path:
    """Repository with no commits: 100,000 small untracked files, 1 GiB sparse binary, 200 MiB text."""
    started = time.monotonic()
    folder.mkdir(parents=True, exist_ok=True)
    git(folder, "init", "-q", "-b", "main")
    flags = os.O_WRONLY | os.O_CREAT | os.O_TRUNC
    for d in range(FOLDERS):
        sub = folder / f"d{d:03d}"
        sub.mkdir()
        dir_fd = os.open(sub, os.O_RDONLY)
        try:
            for f in range(PER_FOLDER):
                data = CTIME_BEFORE if (d == 0 and f == 0) else SMALL_CONTENT
                fd = os.open(f"f{f:03d}.txt", flags, 0o644, dir_fd=dir_fd)
                try:
                    os.write(fd, data)
                finally:
                    os.close(fd)
        finally:
            os.close(dir_fd)

    with (folder / "sparse.bin").open("wb") as stream:
        stream.write(b"\x00")
        stream.truncate(SPARSE_BYTES)

    line = b"x" * (LARGE_LINE_BYTES - 1) + b"\n"
    chunk_lines = 16_384  # 1 MiB
    chunk = line * chunk_lines
    full_chunks, remainder_lines = divmod(LARGE_FULL_LINES, chunk_lines)
    with (folder / "large.txt").open("wb") as stream:
        for _ in range(full_chunks):
            stream.write(chunk)
        if remainder_lines:
            stream.write(line * remainder_lines)
        stream.write(b"x" * (LARGE_TAIL_BYTES - 1) + b"\n")

    elapsed = time.monotonic() - started
    print(f"note: built big fixture in {elapsed:.1f} s ({folder})", file=sys.stderr, flush=True)
    return folder.resolve()


def make_clean_repo(folder: Path) -> Path:
    return committed(folder, {"README.md": "clean\n"}).resolve()


def make_small_repo(folder: Path) -> Path:
    repo = committed(folder, {"README.md": "small\n"})
    (repo / "note.txt").write_text("one\n", encoding="utf-8")
    return repo.resolve()


# ---------------------------------------------------------------- process and logs


def proc_rchar(pid: int) -> int:
    for line in Path(f"/proc/{pid}/io").read_text(encoding="ascii").splitlines():
        if line.startswith("rchar:"):
            return int(line.split()[1])
    raise Fail(f"no rchar in /proc/{pid}/io")


def read_draws(trace_path: Path) -> tuple[int | None, list[tuple[int, float, int | None]]]:
    """Returns (clock_unix_us, [(end_us, draw_ms, layout_nodes), ...]) from `trace_path`."""
    try:
        lines = trace_path.read_text(encoding="utf-8", errors="replace").splitlines()
    except OSError:
        return None, []
    zero: int | None = None
    draws: list[tuple[int, float, int | None]] = []
    for raw in lines:
        parts = raw.split(",")
        if parts[0] == "clock" and len(parts) >= 2:
            zero = int(parts[1])
        elif parts[0] == "draw" and len(parts) >= 3:
            nodes = int(parts[3]) if len(parts) >= 4 else None
            draws.append((int(parts[1]), int(parts[2]) / 1000.0, nodes))
    return zero, draws


def draw_count(trace_path: Path) -> int:
    try:
        return sum(
            1
            for raw in trace_path.read_text(encoding="utf-8", errors="replace").splitlines()
            if raw.startswith("draw,")
        )
    except OSError:
        return 0


def parse_changes_log(log_path: Path, tree: Path) -> tuple[list[int], list[tuple[int, int]]]:
    """Returns (start_ms_list, [(end_ms, dur_ms), ...]) for `tree` from BOLTTY_CHANGES_LOG.

    Start lines have the existing format: `<top folder> <start_unix_ms>`.
    Completion lines (when written by the window) have the format:
      `<top folder> end <end_unix_ms> dur=<dur_ms>`.
    """
    target = str(tree.resolve())
    try:
        lines = log_path.read_text(encoding="utf-8", errors="replace").splitlines()
    except OSError:
        return [], []
    starts: list[int] = []
    ends: list[tuple[int, int]] = []
    end_prefix = f"{target} end "
    for raw in lines:
        if raw.startswith(end_prefix):
            rest = raw[len(end_prefix) :].split()
            if len(rest) >= 2 and rest[0].isdigit() and rest[1].startswith("dur="):
                dur_text = rest[1][4:]
                if dur_text.isdigit():
                    ends.append((int(rest[0]), int(dur_text)))
            continue
        parts = raw.rsplit(" ", 1)
        if len(parts) == 2 and parts[0] == target and parts[1].isdigit():
            starts.append(int(parts[1]))
    return starts, ends


# ---------------------------------------------------------------- window helper


class LoadWindow:
    """One Boltty window with side tabs on, tools panel off, and BOLTTY_CHANGES_LOG enabled."""

    def __init__(self, work: Path, name: str) -> None:
        self.work = work / name
        self.work.mkdir(parents=True, exist_ok=True)
        self.log = self.work / "changes.log"
        settings = {
            "tab_style": "vertical",
            "tab_groups": "project",
            "tools_panel": "off",
            "restore_layout": False,
            "new_window_panes": 1,
            "animations": False,
            "cursor_blink": "off",
        }
        env = {
            "SHELL": "/bin/bash",
            "PATH": "/usr/bin:/bin",
            "BOLTTY_CHANGES_LOG": str(self.log),
        }
        self.win = SideWindow(
            self.work,
            APP,
            settings,
            fault=FAULT,
            extra_env=env,
            keep=KEEP,
        )
        until(lambda: self.win.screen("main-window"), "the window draws", 20)
        self.trace = self.win.work / "frames.csv"

    def close(self) -> None:
        self.win.close()

    def open_tabs(self, count: int) -> list[int]:
        indexes = [0]
        for _ in range(count - 1):
            indexes.append(self.win.new_tab())
        return indexes

    def cd_tabs(self, tab_folders: list[tuple[int, Path]], unfold: bool = True) -> None:
        """Sends `cd` to each `(tab, folder)` pair in parallel and waits until every pane arrives."""
        resolved = [(tab, str(folder.resolve())) for tab, folder in tab_folders]
        for tab, path in resolved:
            self.win.send(tab, f"cd {path}; clear\n")
        for tab, path in resolved:
            pane = self.win.pane_of(tab)
            until(lambda pane=pane, path=path: self.win.cwd(pane) == path, f"tab {tab} in {path}", 20)
        if unfold:
            unfold_all(self.win, seconds=12.0)

    def cd_all(self, folders: list[Path], unfold: bool = True) -> None:
        self.cd_tabs(list(enumerate(folders)), unfold=unfold)

    def row(self, tab: int) -> dict:
        return self.win.rows_by_tab().get(tab) or {}

    def count(self, tab: int) -> str | None:
        return self.row(tab).get("changes")

    def chip(self) -> str | None:
        lines = self.win.landmark_lines("change-chip")
        texts = [lines[i].get("text") for i in sorted(lines) if drawn(lines[i])]
        return texts[0] if texts else None

    def focus_tab(self, index: int) -> None:
        self.win.focus_window()
        if self.win.workspace()["active"] != index:
            box = (self.win.rows_by_tab().get(index) or {}).get("box")
            if box and box != [0, 0, 0, 0]:
                self.win.click_box(box)
            else:
                self.win.key(f"ctrl+{index + 1}")
        until(lambda: self.win.workspace()["active"] == index, f"tab {index} active", 5)

    def focus_pane(self) -> None:
        self.win.focus_window()
        pane = self.win.landmark_box("pane", 0)
        if pane and pane != [0, 0, 0, 0]:
            x, y, w, h = pane
            self.win.click_box([x, y + h - 40, w, 30])
            time.sleep(0.3)

    def log_for(self, tree: Path) -> tuple[list[int], list[tuple[int, int]]]:
        return parse_changes_log(self.log, tree)


# ---------------------------------------------------------------- CL4: draw time


def type_keys_and_measure(lw: LoadWindow, label: str, count: int = KEYS_COUNT) -> dict[str, float]:
    """Types `count` alternating x/BackSpace keys via XTest and returns key-frame draw stats in ms."""
    lw.focus_pane()
    keys = Keys(lw.win.env["DISPLAY"])
    pressed: list[float] = []
    try:
        d0 = draw_count(lw.trace)
        keys.tap("x")
        if not wait(lambda: draw_count(lw.trace) > d0, 3.0, 0.01):
            pane = lw.win.landmark_box("pane", 0)
            if pane and pane != [0, 0, 0, 0]:
                lw.win.click_box(pane)
                time.sleep(0.3)
            d0 = draw_count(lw.trace)
            keys.tap("x")
            if not wait(lambda: draw_count(lw.trace) > d0, 3.0, 0.01):
                raise Fail(f"{label}: probe key produced no draw line in BOLTTY_FRAME_TRACE")
        d1 = draw_count(lw.trace)
        keys.tap("BackSpace")
        wait(lambda: draw_count(lw.trace) > d1, 3.0, 0.01)
        time.sleep(0.2)

        start_draws = draw_count(lw.trace)
        for i in range(count):
            name = "x" if i % 2 == 0 else "BackSpace"
            before = draw_count(lw.trace)
            sent_wall = time.time()
            keys.tap(name)
            pressed.append(sent_wall)
            if not wait(lambda before=before: draw_count(lw.trace) > before, 5.0, 0.002):
                raise Fail(f"{label}: key {i + 1}/{count} ({name}) produced no frame within 5 s")
            time.sleep(KEY_GAP_S)
        time.sleep(0.2)
    finally:
        keys.close()

    zero, draws = read_draws(lw.trace)
    if zero is None:
        raise Fail(f"{label}: the frame trace has no clock line")
    window_draws = draws[start_draws:]
    key_times_us = [int(at * 1_000_000) - zero for at in pressed]
    key_draws: list[float] = []
    key_nodes: list[int] = []
    for idx, start_us in enumerate(key_times_us):
        end_us_limit = key_times_us[idx + 1] if idx + 1 < len(key_times_us) else start_us + 1_000_000
        matched = [dr for dr in window_draws if start_us <= dr[0] < end_us_limit]
        if matched:
            key_draws.append(matched[0][1])
            if matched[0][2] is not None:
                key_nodes.append(matched[0][2])
    if len(key_draws) < count * 9 // 10:
        raise Fail(f"{label}: only matched {len(key_draws)} of {count} key frames")
    all_draw_ms = [dr[1] for dr in window_draws]
    stats = {
        "n": float(len(key_draws)),
        "draw_p50": statistics.median(key_draws),
        "draw_p95": percentile(key_draws, 0.95),
        "draw_p99": percentile(key_draws, 0.99),
        "draw_max": max(key_draws),
        "nodes_p50": statistics.median(key_nodes) if key_nodes else 0.0,
        "all_draws": float(len(all_draw_ms)),
        "all_draw_p50": statistics.median(all_draw_ms) if all_draw_ms else 0.0,
        "all_draw_p95": percentile(all_draw_ms, 0.95) if all_draw_ms else 0.0,
        "all_draw_max": max(all_draw_ms) if all_draw_ms else 0.0,
    }
    print(
        f"note: CL4 {label}: n={int(stats['n'])}/{count} key-frame draw "
        f"p50={stats['draw_p50']:.2f} ms p95={stats['draw_p95']:.2f} ms "
        f"p99={stats['draw_p99']:.2f} ms max={stats['draw_max']:.2f} ms "
        f"(nodes p50={stats['nodes_p50']:.0f}; all {int(stats['all_draws'])} frames "
        f"p50={stats['all_draw_p50']:.2f} ms p95={stats['all_draw_p95']:.2f} ms max={stats['all_draw_max']:.2f} ms)",
        file=sys.stderr,
        flush=True,
    )
    return stats


def run_cl4(work: Path, big: Path, clean: Path) -> None:
    clean_lw: LoadWindow | None = None
    big_lw: LoadWindow | None = None
    try:
        clean_lw = LoadWindow(work, "cl4-clean")
        clean_lw.open_tabs(TABS)
        clean_lw.cd_all([clean] * TABS)
        time.sleep(1.5)
        clean_stats = type_keys_and_measure(clean_lw, "clean")
        clean_lw.close()
        clean_lw = None

        big_lw = LoadWindow(work, "cl4-big")
        big_lw.open_tabs(TABS)
        big_lw.cd_all([big] * TABS)
        if not wait(lambda: big_lw.count(0) == BADGE_INITIAL, FIRST_READ_TIMEOUT, 0.2):
            starts, _ = big_lw.log_for(big)
            raise Fail(
                f"big badge did not reach {BADGE_INITIAL!r} within {FIRST_READ_TIMEOUT:g} s "
                f"(got {big_lw.count(0)!r}, reads={len(starts)})"
            )
        unfold_all(big_lw.win, seconds=6.0)
        drawn_badges = sum(1 for tab in range(TABS) if big_lw.count(tab) == BADGE_INITIAL)
        print(f"note: CL4 big drawn tabs with badge={drawn_badges}/{TABS}", file=sys.stderr, flush=True)
        big_stats = type_keys_and_measure(big_lw, "big")
    finally:
        if clean_lw is not None:
            clean_lw.close()
        if big_lw is not None:
            big_lw.close()

    p50_limit = 1.25 * clean_stats["draw_p50"] + 0.5
    p95_limit = 1.50 * clean_stats["draw_p95"] + 1.0
    wrong: list[str] = []
    if big_stats["draw_p50"] > p50_limit:
        wrong.append(
            f"median draw {big_stats['draw_p50']:.2f} ms > limit {p50_limit:.2f} ms "
            f"(clean {clean_stats['draw_p50']:.2f} ms)"
        )
    if big_stats["draw_p95"] > p95_limit:
        wrong.append(
            f"p95 draw {big_stats['draw_p95']:.2f} ms > limit {p95_limit:.2f} ms "
            f"(clean {clean_stats['draw_p95']:.2f} ms)"
        )
    check("CL4", not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- CL2, CL3, CL1, CL5


def run_io_cadence_exact(work: Path, big: Path, small: Path, wanted: set[str]) -> None:
    """Runs CL2, CL3, CL1, and CL5 in one window so CL2 sees the very first read of big,
    CL3 sees the backoff after that slow first read alongside small, CL1 measures 20 s after
    the second read has ended, and CL5 mutates the tree last."""
    need_small = "CL3" in wanted
    lw = LoadWindow(work, "cl-main")
    try:
        total_tabs = TABS + (1 if need_small else 0)
        lw.open_tabs(total_tabs)
        if need_small:
            # Put tab 12 in small first, unfold every header, then focus tab 0 so big becomes
            # the active tab's project (unfolded and polled immediately) while small stays open.
            lw.cd_tabs([(TABS, small)], unfold=True)
            if not wait(lambda: len(lw.log_for(small)[0]) >= 1, 10.0, 0.1):
                raise Fail("small repository was not read before big opened")
            lw.focus_tab(0)
            unfold_all(lw.win, seconds=6.0)
        else:
            lw.focus_tab(0)
        time.sleep(0.5)
        if lw.log_for(big)[0]:
            raise Fail("big repository was already logged before any tab entered it")

        pid = lw.win.process.pid
        rchar_before = proc_rchar(pid)
        lw.cd_tabs([(tab, big) for tab in range(TABS)], unfold=False)

        # Wait for the first read of big to start and finish.
        if not wait(lambda: len(lw.log_for(big)[0]) >= 1, 15.0, 0.05):
            raise Fail("first read of big did not start within 15 s")

        def read1_done() -> bool:
            starts, ends = lw.log_for(big)
            if ends:
                return True
            if lw.count(0) == BADGE_INITIAL or lw.chip() is not None:
                return True
            return len(starts) >= 2

        if not wait(read1_done, FIRST_READ_TIMEOUT, 0.02):
            raise Fail(f"first read of big did not finish within {FIRST_READ_TIMEOUT:g} s")
        rchar_after_r1 = proc_rchar(pid)
        t_end1_obs_ms = int(time.time() * 1000)

        starts1, ends1 = lw.log_for(big)
        s1_ms = starts1[0]
        if ends1:
            e1_ms, d1_ms = ends1[0]
            d1_source = "log"
        else:
            e1_ms = t_end1_obs_ms
            d1_ms = max(0, e1_ms - s1_ms)
            d1_source = "observed-badge"
        d1_s = d1_ms / 1000.0
        first_read_bytes = rchar_after_r1 - rchar_before
        cl2_limit = TEXT_BYTES + READ_MARGIN_BYTES
        print(
            f"note: CL2 first read rchar={mib(first_read_bytes):.1f} MiB "
            f"(limit {mib(cl2_limit):.1f} MiB, text {mib(TEXT_BYTES):.1f} MiB + 20 MiB); "
            f"D1={d1_s:.2f} s ({d1_source})",
            file=sys.stderr,
            flush=True,
        )
        if "CL2" in wanted:
            check(
                "CL2",
                first_read_bytes <= cl2_limit,
                f"first read rchar {mib(first_read_bytes):.1f} MiB > limit {mib(cl2_limit):.1f} MiB "
                f"(text {mib(TEXT_BYTES):.1f} MiB + 20 MiB)",
            )

        # Unfold all headers (including big and small) so all shown trees stay visible.
        unfold_all(lw.win, seconds=6.0)
        if not (wanted & {"CL1", "CL3", "CL5"}):
            return

        # Wait for the second read of big to start (and end, for CL1 / CL3).
        expected_wait_s = backoff_for(d1_s)
        if wanted & {"CL1", "CL3"}:
            wait_s2_timeout = expected_wait_s + d1_s + 20.0
            if not wait(lambda: len(lw.log_for(big)[0]) >= 2, wait_s2_timeout, 0.05):
                raise Fail(
                    f"second read of big did not start within {wait_s2_timeout:.1f} s "
                    f"(expected wait {expected_wait_s:.2f} s after D1={d1_s:.2f} s)"
                )
            starts2, ends2 = lw.log_for(big)
            s2_ms = starts2[1]
            # Wait for read 2 to finish: exact completion line when logged, else start #3 (old pin).
            has_end_lines = bool(ends2)

            def read2_done() -> bool:
                st, en = lw.log_for(big)
                if len(en) >= 2:
                    return True
                return not has_end_lines and len(st) >= 3

            r2_timeout = max(FIRST_READ_TIMEOUT, d1_s * 3.0 + 10.0)
            if not wait(read2_done, r2_timeout, 0.05):
                raise Fail(f"second read of big did not finish within {r2_timeout:.1f} s")
            _, ends_after_r2 = lw.log_for(big)
            if len(ends_after_r2) >= 2:
                d2_s = ends_after_r2[1][1] / 1000.0
            else:
                d2_s = d1_s
            print(
                f"note: read2 started at +{(s2_ms - s1_ms) / 1000.0:.2f} s "
                f"(after end1 +{(s2_ms - e1_ms) / 1000.0:.2f} s), D2={d2_s:.2f} s, "
                f"expected wait={expected_wait_s:.2f} s",
                file=sys.stderr,
                flush=True,
            )

            if "CL3" in wanted:
                # If the big wait was short (< 8 s), observe small for a few more seconds so we have
                # several small gaps alongside big.
                window_end_ms = max(s2_ms, s1_ms + 8000)
                if int(time.time() * 1000) < window_end_ms:
                    time.sleep((window_end_ms - int(time.time() * 1000)) / 1000.0 + 0.5)
                small_starts, _ = lw.log_for(small)
                big_starts_all, big_ends_all = lw.log_for(big)
                big_intervals: list[tuple[int, int]] = []
                for idx, st_ms in enumerate(big_starts_all):
                    if idx < len(big_ends_all):
                        big_intervals.append((st_ms, big_ends_all[idx][0]))
                    else:
                        est_end = e1_ms if idx == 0 else st_ms + int(d1_s * 1000)
                        big_intervals.append((st_ms, est_end))

                wrong3: list[str] = []
                gap_starts_s = (s2_ms - s1_ms) / 1000.0
                gap_after_end_s = (s2_ms - e1_ms) / 1000.0
                if gap_starts_s < expected_wait_s - 0.15:
                    wrong3.append(
                        f"big wait {gap_starts_s:.2f} s between starts ({gap_after_end_s:.2f} s after end) "
                        f"< expected max(2, 10xD)={expected_wait_s:.2f} s (D1={d1_s:.2f} s via {d1_source})"
                    )
                if gap_after_end_s > expected_wait_s + 2.5:
                    wrong3.append(
                        f"big wait {gap_after_end_s:.2f} s after end > expected {expected_wait_s:.2f} s + 2.5 s"
                    )

                # Small repo reads from just before s1_ms through window_end_ms.
                relevant_small = [t for t in small_starts if t >= s1_ms - 2500 and t <= window_end_ms + 500]
                if not relevant_small:
                    wrong3.append("small repo was never read while big ran")
                else:
                    worst_excess = 0.0
                    worst_detail = ""
                    max_gap_s = 0.0
                    # Check consecutive small gaps and any trailing starvation gap up to window_end_ms.
                    intervals = list(itertools.pairwise(relevant_small))
                    if relevant_small[-1] < window_end_ms:
                        intervals.append((relevant_small[-1], window_end_ms))
                    for a, b in intervals:
                        gap_s = (b - a) / 1000.0
                        max_gap_s = max(max_gap_s, gap_s)
                        in_flight_ms = sum(
                            max(0, min(b, be) - max(a, bs))
                            for bs, be in big_intervals
                            if be > a and bs < b
                        )
                        allowed_s = SMALL_READ_BASE_S + in_flight_ms / 1000.0 + SMALL_READ_SLACK_S
                        if gap_s > allowed_s and (gap_s - allowed_s) > worst_excess:
                            worst_excess = gap_s - allowed_s
                            worst_detail = (
                                f"small gap {gap_s:.2f} s > allowed {allowed_s:.2f} s "
                                f"(2 s + {in_flight_ms / 1000.0:.2f} s in-flight + 0.5 s)"
                            )
                    if len(relevant_small) < 2 and not worst_detail:
                        wrong3.append(
                            f"small repo only read {len(relevant_small)} time while big ran "
                            f"(want at least 2)"
                        )
                    rel_s = [round((t - s1_ms) / 1000.0, 2) for t in relevant_small]
                    print(
                        f"note: CL3 small reads={len(relevant_small)} at {rel_s} s (rel s1) max_gap={max_gap_s:.2f} s; "
                        f"big gap_starts={gap_starts_s:.2f} s gap_after_end={gap_after_end_s:.2f} s "
                        f"(D1={d1_s:.2f} s, expected={expected_wait_s:.2f} s)",
                        file=sys.stderr,
                        flush=True,
                    )
                    if worst_detail:
                        wrong3.append(worst_detail)
                check("CL3", not wrong3, "; ".join(wrong3))

            if "CL1" in wanted:
                # CL1: 20 s after the second read of big has ended (already ended right here).
                rchar_cl1_start = proc_rchar(pid)
                reads_cl1_start = len(lw.log_for(big)[0])
                deadline = time.monotonic() + CL1_WINDOW_S
                while time.monotonic() < deadline:
                    if lw.win.process.poll() is not None:
                        raise Fail("window exited during CL1 20 s observation")
                    time.sleep(0.25)
                rchar_cl1_end = proc_rchar(pid)
                reads_cl1_end = len(lw.log_for(big)[0])
                cl1_bytes = rchar_cl1_end - rchar_cl1_start
                print(
                    f"note: CL1 rchar over {CL1_WINDOW_S:g} s = {mib(cl1_bytes):.1f} MiB "
                    f"(limit {mib(CL1_LIMIT_BYTES):.1f} MiB; big reads during window: "
                    f"{reads_cl1_end - reads_cl1_start})",
                    file=sys.stderr,
                    flush=True,
                )
                check(
                    "CL1",
                    cl1_bytes <= CL1_LIMIT_BYTES,
                    f"rchar {mib(cl1_bytes):.1f} MiB in {CL1_WINDOW_S:g} s after read 2 "
                    f"(limit {mib(CL1_LIMIT_BYTES):.1f} MiB; {reads_cl1_end - reads_cl1_start} big reads)",
                )

        if "CL5" in wanted:
            wrong5: list[str] = []
            if lw.count(0) != BADGE_INITIAL:
                wrong5.append(f"initial badge {lw.count(0)!r}, want {BADGE_INITIAL!r}")
            if lw.chip() != CHIP_INITIAL:
                wrong5.append(f"initial chip {lw.chip()!r}, want {CHIP_INITIAL!r}")

            def cl5_budget_and_idle() -> float:
                _, ends_now = lw.log_for(big)
                if ends_now:
                    # Wait until no read of big is currently in flight.
                    wait(lambda: len(lw.log_for(big)[0]) == len(lw.log_for(big)[1]), FIRST_READ_TIMEOUT, 0.05)
                    _, ends_now = lw.log_for(big)
                    last_d_s = ends_now[-1][1] / 1000.0
                else:
                    last_d_s = d1_s
                return backoff_for(last_d_s) + last_d_s + 1.0

            # Mutation 1: one untracked file gains 3 lines (+3376k -> +3377k).
            budget1 = cl5_budget_and_idle()
            t_mut1 = time.monotonic()
            with (big / APPEND_TARGET_REL).open("ab") as stream:
                stream.write(APPEND_LINES)
            if not wait(
                lambda: lw.count(0) == BADGE_PLUS3 and lw.chip() == CHIP_PLUS3,
                budget1,
                0.1,
            ):
                wrong5.append(
                    f"after +3 lines: badge {lw.count(0)!r} chip {lw.chip()!r} after {budget1:.1f} s, "
                    f"want {BADGE_PLUS3!r} and {CHIP_PLUS3!r}"
                )
            else:
                print(
                    f"note: CL5 +3 lines reflected in {time.monotonic() - t_mut1:.2f} s "
                    f"(budget {budget1:.2f} s)",
                    file=sys.stderr,
                    flush=True,
                )

            # Mutation 2: overwrite d000/f000.txt in place with same size (8 bytes) and restored mtime,
            # so only ctime differs (4 lines -> 1 line, +3377k -> +3376k).
            target = big / CTIME_TARGET_REL
            st_before = target.stat()
            if time.time_ns() - st_before.st_ctime_ns < 50_000_000:
                time.sleep(0.05)
            budget2 = cl5_budget_and_idle()
            t_mut2 = time.monotonic()
            with target.open("r+b") as stream:
                stream.write(CTIME_AFTER)
            os.utime(target, ns=(st_before.st_atime_ns, st_before.st_mtime_ns))
            st_after = target.stat()
            if (
                st_after.st_size != st_before.st_size
                or st_after.st_mtime_ns != st_before.st_mtime_ns
                or st_after.st_ctime_ns == st_before.st_ctime_ns
            ):
                raise Fail(
                    f"CL5 ctime fixture invalid: size {st_before.st_size}->{st_after.st_size}, "
                    f"mtime {st_before.st_mtime_ns}->{st_after.st_mtime_ns}, "
                    f"ctime {st_before.st_ctime_ns}->{st_after.st_ctime_ns}"
                )
            if not wait(
                lambda: lw.count(0) == BADGE_INITIAL and lw.chip() == CHIP_INITIAL,
                budget2,
                0.1,
            ):
                wrong5.append(
                    f"after same-size/mtime ctime-only replace: badge {lw.count(0)!r} chip {lw.chip()!r} "
                    f"after {budget2:.1f} s, want {BADGE_INITIAL!r} and {CHIP_INITIAL!r}"
                )
            else:
                print(
                    f"note: CL5 ctime-only replace reflected in {time.monotonic() - t_mut2:.2f} s "
                    f"(budget {budget2:.2f} s)",
                    file=sys.stderr,
                    flush=True,
                )
            check("CL5", not wrong5, "; ".join(wrong5))
    finally:
        lw.close()


def main() -> int:
    if unknown := [number for number in sorted(ONLY) if number not in NAMES]:
        print(f"no such check: {', '.join(unknown)}; the checks are {', '.join(NAMES)}", file=sys.stderr)
        return 2
    if FAULT and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    wanted = set(chosen())
    work = Path(tempfile.mkdtemp(prefix="boltty-counts-load-"))
    try:
        fixtures = work / "fixtures"
        big = make_big_repo(fixtures / "big")
        if "CL4" in wanted:
            clean = make_clean_repo(fixtures / "clean")
            try:
                run_cl4(work, big, clean)
            except (Fail, KeyError, IndexError, TypeError, ValueError, OSError, subprocess.CalledProcessError) as error:
                check("CL4", False, f"stopped: {error}")
        rest = wanted & {"CL1", "CL2", "CL3", "CL5"}
        if rest:
            small = make_small_repo(fixtures / "small")
            try:
                run_io_cadence_exact(work, big, small, rest)
            except (Fail, KeyError, IndexError, TypeError, ValueError, OSError, subprocess.CalledProcessError) as error:
                for number in sorted(rest):
                    check(number, False, f"stopped: {error}")
        for number in chosen():
            check(number, False, "not run")
    finally:
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)
    passed = all(results.get(n) for n in chosen())
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
