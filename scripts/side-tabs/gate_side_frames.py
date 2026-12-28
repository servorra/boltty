#!/usr/bin/env python3
"""Gates G1 to G7: a frame costs what changed, not how many tabs there are (70 panes, 12 projects, 2560 x 1440),
plus raising the open-files limit while restoring the shells' inherited soft limit.

Usage: gate_side_frames.py [--app PATH] [--only G1,G2,...] [--fault NAME] [--keep]
                           [--save-shot PATH] [--compare-shot PATH]

Fixture: one 2560 x 1440 window, side tabs on (vertical, grouped per project), tools panel off, change counts on,
animations on, cursor blink off, holding 58 tabs across 12 small dirty git repositories with 12 split tabs (70 panes
in all) and all 12 project headers unfolded. A small 1-pane window at the same size gives the G4 baseline.

Expected results, fixed before the run:
  G1 split-idle       split tab with two idle prompts, animations on: 0 frames in 5 s after 1 s of settling.
  G2 hidden-title     one hidden drawn tab changing its OSC title 4 times a second: layout nodes p95 at most the
                      all-idle key frame's p50 + 250; draw p95 at most the all-idle key frame's p95 + 2 ms.
  G3 pointer-move     pointer moving over the side tabs: layout nodes p95 at most idle p50 + 400; draw p95 at most
                      idle p95 + 3 ms.
  G4 key-idle         all-idle key frame on the 70-pane window: draw p50 at most 1.25 x the 1-pane window's + 0.3 ms.
  G5 badges           10 drawn working badges: each shows at least 6 different visual steps in 2 s; layout nodes p95
                      at most idle p50 + 1000; unfocused or animations off: 0 frames.
  G6 cache-and-pixels the six side-tab gates pass with BOLTTY_CACHE_CHECK=1 and 0 stale-cache lines; before and after
                      screenshots of the same side-tabs state (round-trip, cached vs uncached, and optional
                      --compare-shot) are pixel-identical.
  G7 open-files       started with a soft RLIMIT_NOFILE of 1024, 120 panes open and print, and `ulimit -Sn` inside
                      every pane reports 1024.

Planted faults (BOLTTY_CONTROL_FAULT):
  plates-shared               G1
  side-row-key-shared         G2
  side-pointer-in-key         G3
  side-key-every-frame        G4
  badge-frozen                G5
  open-files-default          G7
  side-tabs-uncached          G2, G3, G4, G5
  side-cache-key-misses-state G6
"""

from __future__ import annotations

import base64
import concurrent.futures
import ctypes
import hashlib
import os
import re
import resource
import shutil
import signal
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from typing import Any

import numpy as np
from PIL import Image

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(REPO / "scripts/window-chrome"))
import chrome_harness
from chrome_harness import Fail, until
from gate_change_counts import committed, drawn, wait
from side_window import SideWindow

ARGS = sys.argv[1:]


def arg(name: str, default: str | None = None) -> str | None:
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(arg("--app", os.environ.get("BOLTTY_BIN", str(REPO / "target/release/boltty")))).resolve()
FAULT = arg("--fault")
ONLY = set((arg("--only") or "").split(",")) - {""}
KEEP = "--keep" in ARGS
SAVE_SHOT = arg("--save-shot")
COMPARE_SHOT = arg("--compare-shot")

RIG_W, RIG_H = 2560, 1440
SHOT_W, SHOT_H = 1800, 1000

REPOS = 12
TABS = 58
# Tab 0 = unsplit input-bar tab, Tab 1 = unsplit spare tab, Tab 2 = split tab for G1,
# plus 11 more split tabs (one per repo02..repo12) -> 58 tabs + 12 splits = 70 panes.
SPLIT_TABS = {2, 7, 12, 17, 22, 27, 32, 37, 42, 47, 52, 56}
# 10 non-shown tabs visible in the upper 1440 px of the side-tabs column.
MOVING_TABS = [3, 4, 5, 6, 8, 9, 10, 11, 13, 14]
TITLE_TAB = 3

G4_KEYS = 80
G4_TURNS = 3
KEY_GAP_S = 0.045

G1_SETTLE_S = 1.2
G1_WATCH_S = 5.0
G2_WATCH_S = 5.0
G2_NODES_SLACK = 250.0
G2_DRAW_SLACK_MS = 2.0
G3_NODES_SLACK = 400.0
G3_DRAW_SLACK_MS = 3.0
G4_RATIO = 1.25
G4_SLACK_MS = 0.3
G5_WATCH_S = 2.05
G5_STEP_INTERVAL_S = 0.08
G5_MIN_STEPS = 6
G5_NODES_SLACK = 1000.0
G5_QUIET_S = 2.5
G7_SOFT_NOFILE = 1024
G7_TABS = 60
G7_PANES = 120  # 60 tabs x 2 split panes

CACHE_GATE_RUNS: tuple[tuple[str, str | None], ...] = (
    ("gate_tab_names.py", "N1,N2,N3,N4,N5,N6,N8,N9,N10,N11"),
    ("gate_side_drag.py", "R4,R5,L2,L3"),
    ("gate_side_drag.py", "N2,R1,R2,R3"),
    ("gate_side_drag.py", "D7,D8,D9,D10,D11,D12,O1,F1"),
    ("gate_side_drag.py", "D1,D1@1.5,D2,D3,D3@1.5,D4,D5,D6"),
    ("gate_side_drag.py", "F2,G1,K1,K2,K3,K4,K5,N1"),
    ("gate_split_focus.py", None),
    ("gate_hierarchy_side.py", "H12,H13,H14,H17,H18"),
    ("gate_hierarchy_side.py", "H1,H2,H3,H4,H5,H6,H7,H8,H9,H10,H11,H15,H16"),
    ("gate_tab_names.py", "N7,N12"),
    ("gate_projects.py", None),
    ("gate_tab_switch.py", None),
)

NAMES = {
    "G1": "split-idle",
    "G2": "hidden-title",
    "G3": "pointer-move",
    "G4": "key-idle",
    "G5": "badges",
    "G6": "cache-and-pixels",
    "G7": "open-files",
}
FAULTS = {
    "plates-shared": {"G1"},
    "side-row-key-shared": {"G2"},
    "side-pointer-in-key": {"G3"},
    "side-key-every-frame": {"G4"},
    "badge-frozen": {"G5"},
    "open-files-default": {"G7"},
    "side-tabs-uncached": {"G2", "G3", "G4", "G5"},
    "side-cache-key-misses-state": {"G6"},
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


# ---------------------------------------------------------------- X11 helpers (keys and fast pixel grab)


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
        sent = time.time()
        code = self.code(name)
        self.xtst.XTestFakeKeyEvent(self.display, code, 1, 0)
        self.xtst.XTestFakeKeyEvent(self.display, code, 0, 0)
        self.x11.XFlush(self.display)
        return sent

    def close(self) -> None:
        self.x11.XCloseDisplay(self.display)


class XImage(ctypes.Structure):
    _fields_ = [
        ("width", ctypes.c_int),
        ("height", ctypes.c_int),
        ("xoffset", ctypes.c_int),
        ("format", ctypes.c_int),
        ("data", ctypes.c_void_p),
        ("byte_order", ctypes.c_int),
        ("bitmap_unit", ctypes.c_int),
        ("bitmap_bit_order", ctypes.c_int),
        ("bitmap_pad", ctypes.c_int),
        ("depth", ctypes.c_int),
        ("bytes_per_line", ctypes.c_int),
    ]


class ScreenGrab:
    """Fast ZPixmap rectangle capture over a single X11 connection (for sampling badge steps at ~12.5 Hz)."""

    def __init__(self, display: str) -> None:
        self.x11 = ctypes.CDLL("libX11.so.6")
        self.x11.XOpenDisplay.restype = ctypes.c_void_p
        self.x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
        self.x11.XDefaultRootWindow.restype = ctypes.c_ulong
        self.x11.XDefaultRootWindow.argtypes = [ctypes.c_void_p]
        self.x11.XGetImage.restype = ctypes.POINTER(XImage)
        self.x11.XGetImage.argtypes = [
            ctypes.c_void_p,
            ctypes.c_ulong,
            ctypes.c_int,
            ctypes.c_int,
            ctypes.c_uint,
            ctypes.c_uint,
            ctypes.c_ulong,
            ctypes.c_int,
        ]
        self.x11.XFree.argtypes = [ctypes.c_void_p]
        self.x11.XCloseDisplay.argtypes = [ctypes.c_void_p]
        self.display = self.x11.XOpenDisplay(display.encode())
        if not self.display:
            raise Fail(f"cannot open display {display} for ScreenGrab")
        self.root = self.x11.XDefaultRootWindow(self.display)

    def grab(self, x: int, y: int, w: int, h: int) -> tuple[bytes, int]:
        image = self.x11.XGetImage(self.display, self.root, x, y, w, h, 0xFFFFFFFF, 2)
        if not image:
            raise Fail(f"XGetImage failed for {(x, y, w, h)}")
        head = image.contents
        stride = head.bytes_per_line
        data = ctypes.string_at(head.data, stride * h)
        self.x11.XFree(head.data)
        self.x11.XFree(image)
        return data, stride

    def close(self) -> None:
        self.x11.XCloseDisplay(self.display)


# ---------------------------------------------------------------- trace and workspace helpers


def read_draws(trace_path: Path) -> tuple[int | None, list[tuple[int, float, int]]]:
    """Returns (clock_unix_us, [(end_us, draw_ms, layout_nodes), ...]) from BOLTTY_FRAME_TRACE."""
    try:
        lines = trace_path.read_text(encoding="utf-8", errors="replace").splitlines()
    except OSError:
        return None, []
    zero: int | None = None
    draws: list[tuple[int, float, int]] = []
    for raw in lines:
        parts = raw.split(",")
        if parts[0] == "clock" and len(parts) >= 2:
            zero = int(parts[1])
        elif parts[0] == "draw" and len(parts) >= 4:
            draws.append((int(parts[1]), int(parts[2]) / 1000.0, int(parts[3])))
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


def leaves(layout: dict[str, Any]) -> list[str]:
    if "Leaf" in layout:
        return [layout["Leaf"]]
    split = layout["Split"]
    return leaves(split["first"]) + leaves(split["second"])


def send_pane(win: SideWindow, pane_id: str, text: str) -> None:
    win.owner.call(3, "input", tab_id=pane_id, data=base64.b64encode(text.encode()).decode())


def make_repos(root: Path, count: int = REPOS) -> list[Path]:
    repos: list[Path] = []
    for i in range(1, count + 1):
        folder = committed(
            root / f"repo{i:02d}",
            {"README.md": f"repo {i}\n", "src/main.rs": "fn main() {}\n"},
        )
        (folder / "notes.txt").write_text("line 1\nline 2\nline 3\n", encoding="utf-8")
        repos.append(folder.resolve())
    return repos


def repo_for_tab(tab_idx: int) -> int:
    if tab_idx < 50:
        return tab_idx // 5
    return 10 + (tab_idx - 50) // 4


def unfold_all_bottom_up(
    win: SideWindow, want_headers: int, seconds: float = 25.0
) -> tuple[int, list[tuple[int, int]]]:
    deadline = time.monotonic() + seconds
    clicks: list[tuple[int, int]] = []
    max_headers = 0
    while time.monotonic() < deadline:
        headers = [line for line in win.landmark_lines("side-tab-group").values() if drawn(line)]
        max_headers = max(max_headers, len(headers))
        folded = [h for h in headers if h.get("folded") is True]
        if folded:
            folded.sort(key=lambda h: h["box"][1], reverse=True)
            bx, by, bw, bh = folded[0]["box"]
            cx, cy = int(bx + bw / 2), int(by + bh / 2)
            clicks.append((cx, cy))
            win.click_box(folded[0]["box"])
            time.sleep(0.25)
            continue
        if max_headers >= want_headers:
            time.sleep(0.8)
            again = [
                line
                for line in win.landmark_lines("side-tab-group").values()
                if drawn(line) and line.get("folded") is True
            ]
            if not again:
                return len(headers), clicks
        time.sleep(0.2)
    return len([line for line in win.landmark_lines("side-tab-group").values() if drawn(line)]), clicks


def open_window(
    work: Path,
    name: str,
    width: int,
    height: int,
    settings: dict[str, Any],
    fault: str | None = None,
    extra_env: dict[str, str] | None = None,
) -> SideWindow:
    chrome_harness.LOGICAL_W, chrome_harness.LOGICAL_H = width, height
    wdir = work / name
    wdir.mkdir(parents=True, exist_ok=True)
    env = {"SHELL": "/bin/bash", "PATH": "/usr/bin:/bin"}
    if extra_env:
        env.update(extra_env)
    win = SideWindow(
        wdir,
        APP,
        settings,
        fault=fault,
        extra_env=env,
        keep=KEEP,
    )
    until(lambda: win.screen("main-window"), f"{name} window draws", 30)
    return win


def pointer_pos(win: SideWindow) -> tuple[int, int]:
    out = subprocess.run(
        ["xdotool", "getmouselocation", "--shell"],
        env=win.env,
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    vals: dict[str, int] = {}
    for line in out.splitlines():
        if "=" in line:
            k, v = line.split("=", 1)
            if v.lstrip("-").isdigit():
                vals[k] = int(v)
    return vals["X"], vals["Y"]


def move_checked(win: SideWindow, x: int, y: int, label: str) -> tuple[int, int]:
    win.move(x, y)
    ax, ay = pointer_pos(win)
    if abs(ax - int(x)) > 2 or abs(ay - int(y)) > 2:
        raise Fail(f"{label}: pointer clamped to ({ax}, {ay}), wanted ({int(x)}, {int(y)})")
    return ax, ay


def away_checked(win: SideWindow, label: str) -> tuple[int, int]:
    tx, ty = int(0.9 * win.pw), int(0.5 * win.ph)
    win.away()
    ax, ay = pointer_pos(win)
    if abs(ax - tx) > 2 or abs(ay - ty) > 2:
        raise Fail(f"{label}: away pointer clamped to ({ax}, {ay}), wanted ({tx}, {ty})")
    return ax, ay


def show_tab(win: SideWindow, index: int) -> None:
    win.focus_window()
    if win.workspace()["active"] != index:
        row = win.rows_by_tab().get(index)
        if row and drawn(row):
            win.click_box(row["box"])
        else:
            win.key(f"ctrl+{index + 1}")
    until(lambda: win.workspace()["active"] == index, f"tab {index} active", 10)
    time.sleep(0.35)


def focus_pane_at(win: SideWindow, x: int, y: int, label: str = "focus_pane") -> tuple[int, int]:
    win.focus_window()
    pos = move_checked(win, x, y, label)
    time.sleep(0.1)
    win.x("click", "1")
    time.sleep(0.25)
    away_checked(win, f"{label} away")
    time.sleep(0.4)
    return pos


def pane_click_xy(win: SideWindow, left: bool = True) -> tuple[int, int]:
    panes = win.landmark_lines("pane")
    boxes = sorted((line["box"] for line in panes.values() if drawn(line)), key=lambda b: b[0])
    if not boxes:
        raise Fail("no drawn pane landmark")
    x, y, w, h = boxes[0] if left else boxes[-1]
    return int(x + w // 2), int(y + h - 40)


def focus_pane(win: SideWindow, left: bool = True, label: str = "focus_pane") -> tuple[int, int]:
    tx, ty = pane_click_xy(win, left=left)
    return focus_pane_at(win, tx, ty, label=label)


def switch_window(
    win: SideWindow,
    tag: str,
    expected_panes: int,
    record_on: bool,
    fault: str | None = None,
) -> Path:
    """Replaces `win`'s boltty process on the same Xvfb and session server (with or without
    BOLTTY_CONTROL_RECORD / BOLTTY_CONTROL_FAULT), preserving the open window group and persisted folds."""
    wlist = win.owner.call(3, "windows_list").get("windows", [])
    group_id = next((w["id"] for w in wlist if w.get("state") == "open"), None)
    if not group_id:
        raise Fail(f"{tag}: no open window group in windows_list")
    win.owner.call(3, "window_close", window=group_id)
    if win.process.poll() is None:
        win.process.kill()
        win.process.wait(timeout=5)
    until(
        lambda: any(
            w.get("id") == group_id and w.get("state") == "closed"
            for w in win.owner.call(3, "windows_list").get("windows", [])
        ),
        f"{tag} group closed",
        10,
    )

    trace = win.work / f"frames-{tag}.csv"
    err = win.work / f"window-{tag}.err"
    wenv = dict(win.env)
    wenv["BOLTTY_FRAME_TRACE"] = str(trace)
    if record_on:
        rec = win.work / f"record-{tag}.jsonl"
        wenv["BOLTTY_CONTROL_RECORD"] = str(rec)
        win.record_path = rec
        if hasattr(win, "_parsed"):
            win._parsed, win._offset, win._partial = [], 0, b""
    else:
        wenv.pop("BOLTTY_CONTROL_RECORD", None)
    if fault:
        wenv["BOLTTY_CONTROL_FAULT"] = fault
    else:
        wenv.pop("BOLTTY_CONTROL_FAULT", None)

    sock = win.work / "window.sock"
    proc = subprocess.Popen(
        [
            str(APP),
            "--socket",
            str(sock),
            "--config",
            str(win.config_path),
            "--size",
            f"{win.pw}x{win.ph}",
            "--window",
            group_id,
        ],
        env=wenv,
        cwd=str(win.work / "home"),
        stdout=subprocess.DEVNULL,
        stderr=err.open("wb"),
    )
    win.procs.append(proc)
    win.process = proc

    def find_wid() -> str | None:
        if proc.poll() is not None:
            raise Fail(f"{tag} window exited: {err.read_text(errors='replace')[-300:]}")
        out = subprocess.run(
            ["xdotool", "search", "--pid", str(proc.pid)],
            env=wenv,
            check=False,
            capture_output=True,
            text=True,
        ).stdout.split()
        return out[0] if out else None

    win.wid = until(find_wid, f"{tag} wid", 30)
    win.x("windowsize", "--sync", win.wid, str(win.pw), str(win.ph))
    win.x("windowmove", "--sync", win.wid, "0", "0")
    if record_on:
        until(lambda: win.screen("main-window"), f"{tag} main-window draws", 30)
    until(lambda: draw_count(trace) >= 1, f"{tag} first draw", 30)
    if expected_panes >= 50:
        until(
            lambda: Path(f"/proc/{proc.pid}/task").exists()
            and sum(1 for _ in Path(f"/proc/{proc.pid}/task").iterdir()) >= expected_panes * 4,
            f"{tag} linked {expected_panes} panes",
            30,
        )
    win.focus_window()
    win.key("ctrl+1")
    until(lambda: win.workspace()["active"] == 0, f"{tag} tab 0 active", 10)
    # Wait for initial status_poll / git project grouping before unfolding headers.
    time.sleep(3.0 if expected_panes >= 50 else 1.5)

    if record_on and expected_panes >= 50:
        unfold_all_bottom_up(win, REPOS)
    away_checked(win, f"{tag} away")
    time.sleep(2.5 if expected_panes >= 50 else 1.5)
    record_state = "ON" if record_on else "OFF"
    fault_note = f", fault={fault}" if fault else ""
    print(
        f"note: {tag} window ready (control record {record_state}{fault_note})",
        file=sys.stderr,
        flush=True,
    )
    return trace


def side_column_shot(win: SideWindow, name: str, box: tuple[int, int, int, int]) -> np.ndarray:
    x0, y0, x1, y1 = box
    return np.asarray(win.shot(name))[y0:y1, x0:x1, :3].copy()


def diff_pixel_count(a: np.ndarray, b: np.ndarray) -> int:
    if a.shape != b.shape:
        return -1
    return int(np.count_nonzero(np.any(a != b, axis=2)))


def summarize_draws(label: str, ms: list[float], nodes: list[float], log: bool = True) -> dict[str, float]:
    stats = {
        "n": float(len(ms)),
        "draw_p50": statistics.median(ms),
        "draw_p95": percentile(ms, 0.95),
        "draw_max": max(ms),
        "nodes_p50": statistics.median(nodes),
        "nodes_p95": percentile(nodes, 0.95),
    }
    if log:
        print(
            f"note: {label}: n={int(stats['n'])} draw p50={stats['draw_p50']:.2f} ms "
            f"p95={stats['draw_p95']:.2f} ms max={stats['draw_max']:.2f} ms | "
            f"nodes p50={stats['nodes_p50']:.0f} p95={stats['nodes_p95']:.0f}",
            file=sys.stderr,
            flush=True,
        )
    return stats


def collect_idle_keys(
    win: SideWindow,
    keys: Keys,
    label: str,
    trace: Path,
    click_xy: tuple[int, int],
    count: int = G4_KEYS,
) -> tuple[list[float], list[float]]:
    focus_pane_at(win, click_xy[0], click_xy[1], label=f"{label} focus")
    d0 = draw_count(trace)
    keys.tap("x")
    wait(lambda: draw_count(trace) > d0, 2.0, 0.005)
    time.sleep(0.05)
    d1 = draw_count(trace)
    keys.tap("BackSpace")
    wait(lambda: draw_count(trace) > d1, 2.0, 0.005)
    time.sleep(0.3)

    _, before = read_draws(trace)
    start_idx = len(before)
    for i in range(count):
        keys.tap("x" if i % 2 == 0 else "BackSpace")
        time.sleep(KEY_GAP_S)
    time.sleep(0.35)

    zero, after = read_draws(trace)
    if zero is None:
        raise Fail(f"{label}: no clock line in {trace.name}")
    new_draws = after[start_idx:]
    ms = [d[1] for d in new_draws]
    nodes = [float(d[2]) for d in new_draws]
    min_draws = count * 8 // 10
    # When a planted fault makes each frame slower than KEY_GAP_S, keys coalesce into fewer draws.
    slow_fault = FAULT is not None and len(new_draws) >= 10 and statistics.median(ms) > KEY_GAP_S * 1000.0
    if len(new_draws) < min_draws and not slow_fault:
        raise Fail(f"{label}: only {len(new_draws)} draw lines for {count} keys")
    return ms, nodes


def type_idle_keys(
    win: SideWindow,
    keys: Keys,
    label: str,
    trace: Path,
    click_xy: tuple[int, int],
    count: int = G4_KEYS,
) -> dict[str, float]:
    ms, nodes = collect_idle_keys(win, keys, label, trace, click_xy, count=count)
    return summarize_draws(label, ms, nodes)


def build_70_panes(win: SideWindow, repos: list[Path]) -> tuple[list[list[str]], list[tuple[int, int]]]:
    started = time.monotonic()
    win.focus_window()
    pane_count = 1
    for tab_idx in range(1, TABS):
        win.x("key", "ctrl+shift+t")
        until(lambda n=tab_idx + 1: len(win.workspace()["groups"]) >= n, f"tab {tab_idx}", 20)
        pane_count += 1
        if tab_idx in SPLIT_TABS:
            time.sleep(0.05)
            win.x("key", "ctrl+shift+d")
            pane_count += 1
            until(lambda p=pane_count: len(win.panes()) >= p, f"split tab {tab_idx}", 20)
            time.sleep(0.05)

    tab_panes = [leaves(g["layout"]) for g in win.workspace()["groups"]]
    all_panes = [p for ps in tab_panes for p in ps]
    until(lambda: all((win.cwd(p) or "").endswith("/HIH") for p in all_panes), "all 70 shells ready", 45)
    expected_cwd: dict[str, str] = {}
    for tab_idx, ps in enumerate(tab_panes):
        rpath = str(repos[repo_for_tab(tab_idx)])
        for p in ps:
            expected_cwd[p] = rpath
            send_pane(win, p, f"cd {rpath}; clear\n")
    until(lambda: all(win.cwd(p) == expected_cwd[p] for p in all_panes), "all 70 panes in repos", 45)

    win.focus_window()
    win.key("ctrl+1")
    until(lambda: win.workspace()["active"] == 0, "tab 0 active", 10)
    time.sleep(1.5)
    n_headers, unfold_clicks = unfold_all_bottom_up(win, REPOS)
    show_tab(win, 0)
    time.sleep(2.5)
    print(
        f"note: 70-pane rig ready in {time.monotonic() - started:.1f} s "
        f"(headers={n_headers}/{REPOS}, unfold_clicks={len(unfold_clicks)})",
        file=sys.stderr,
        flush=True,
    )
    return tab_panes, unfold_clicks


def measure_g2(
    win: SideWindow,
    trace: Path,
    tab0_click: tuple[int, int],
    title_pane: str,
    side_box: tuple[int, int, int, int],
    tag: str,
) -> tuple[list[tuple[int, float, int]], int]:
    focus_pane_at(win, tab0_click[0], tab0_click[1], label=f"{tag} focus")
    before_shot = side_column_shot(win, f"{tag}-before", side_box)
    send_pane(
        win,
        title_pane,
        'i=0; while :; do printf "\\033]0;step %d\\007" $i; i=$((i+1)); sleep 0.25; done\n',
    )
    time.sleep(0.6)
    _, before_g2 = read_draws(trace)
    time.sleep(G2_WATCH_S)
    _, after_g2 = read_draws(trace)
    during_shot = side_column_shot(win, f"{tag}-during", side_box)
    send_pane(win, title_pane, "\x03")
    time.sleep(0.4)
    send_pane(win, title_pane, "true\n")
    time.sleep(0.6)
    return after_g2[len(before_g2) :], diff_pixel_count(before_shot, during_shot)


def measure_g3(
    win: SideWindow,
    trace: Path,
    g3_start_x: int,
    g3_start_y: int,
    g3_last_y: int,
    side_box: tuple[int, int, int, int],
    tag: str,
) -> tuple[list[tuple[int, float, int]], int, tuple[int, int], tuple[int, int], tuple[int, int]]:
    away_pos = away_checked(win, f"{tag} away start")
    time.sleep(0.5)
    before_shot = side_column_shot(win, f"{tag}-before", side_box)
    _, before_g3 = read_draws(trace)
    ys = list(range(g3_start_y, g3_last_y, 48)) + [g3_last_y]
    first_pos = move_checked(win, g3_start_x, ys[0], f"{tag} first move")
    time.sleep(0.10)
    for y in ys[1:-1]:
        win.move(g3_start_x, y)
        time.sleep(0.10)
    last_pos = move_checked(win, g3_start_x, ys[-1], f"{tag} last move")
    time.sleep(0.25)
    _, after_g3 = read_draws(trace)
    hover_shot = side_column_shot(win, f"{tag}-hover", side_box)
    away_checked(win, f"{tag} away end")
    time.sleep(0.4)
    return after_g3[len(before_g3) :], diff_pixel_count(before_shot, hover_shot), away_pos, first_pos, last_pos


# ---------------------------------------------------------------- G1..G5


def run_g1_to_g5(work: Path, wanted: set[str]) -> None:
    repos = make_repos(work / "repos", REPOS)
    base_settings = {
        "tab_style": "vertical",
        "tab_groups": "project",
        "tools_panel": "off",
        "restore_layout": False,
        "new_window_panes": 1,
        "animations": True,
        "cursor_blink": "off",
        "change_counts": True,
    }

    # 1-pane clean baseline window at 2560 x 1440 (kept open alongside the 70-pane window for G4 so the
    # 1-pane and 70-pane 80-key series run in turns, three times each, under the same machine load).
    # In a fault run, the clean baseline keeps the control record on as well (without the fault) so record
    # cost matches the faulty window.
    win1: SideWindow | None = None
    keys1: Keys | None = None
    click1: tuple[int, int] | None = None
    trace1: Path | None = None
    if "G4" in wanted:
        win1 = open_window(work, "one-pane", RIG_W, RIG_H, base_settings, fault=None)
        keys1 = Keys(win1.env["DISPLAY"])
        try:
            p0 = win1.panes()[0]
            until(lambda: (win1.cwd(p0) or "").endswith("/HIH"), "1-pane shell", 15)
            send_pane(win1, p0, f"cd {repos[0]}; clear\n")
            until(lambda: win1.cwd(p0) == str(repos[0]), "1-pane in repo", 15)
            time.sleep(1.5)
            click1 = pane_click_xy(win1, left=True)
            trace1 = switch_window(
                win1,
                "one-pane-timed",
                expected_panes=1,
                record_on=FAULT is not None,
                fault=None,
            )
        except BaseException:
            keys1.close()
            win1.close()
            raise

    # Main 70-pane window: recorded window finds geometry, verifies setup, and runs G1 and G5;
    # timed window (without BOLTTY_CONTROL_RECORD when clean) runs G4, G2, and G3 on the same session.
    win = open_window(work, "seventy-panes", RIG_W, RIG_H, base_settings, fault=FAULT)
    keys = Keys(win.env["DISPLAY"])
    rec_trace = win.work / "frames.csv"
    try:
        tab_panes, _unfold_clicks = build_70_panes(win, repos)
        show_tab(win, 0)
        tab0_click = pane_click_xy(win, left=True)
        row0 = win.rows_by_tab().get(0) or {}
        if not drawn(row0):
            raise Fail("tab 0 side row not drawn")
        rx, ry, rw, _ = row0["box"]
        g3_start_x, g3_start_y = int(rx + rw / 2), int(ry + 10)
        drawn_rows = [line for line in win.rows_by_tab().values() if drawn(line)]
        deep_rows = [line for line in drawn_rows if 1040 <= line["box"][1] + line["box"][3] // 2 <= RIG_H - 40]
        if deep_rows:
            target_row = max(deep_rows, key=lambda line: line["box"][1])
            g3_last_y = int(target_row["box"][1] + target_row["box"][3] // 2)
        else:
            g3_last_y = min(RIG_H - 40, g3_start_y + 1050)
        col_box = win.landmark_box("side-tabs-list") or [0, 72, 240, RIG_H - 108]
        side_box = (
            max(0, int(col_box[0])),
            max(0, int(col_box[1])),
            min(RIG_W, int(col_box[0] + col_box[2])),
            min(RIG_H, int(col_box[1] + col_box[3])),
        )

        # G1: split tab with two idle prompts, animations on -> 0 frames in 5 s after 1 s of settling.
        if "G1" in wanted:
            show_tab(win, 2)
            right_pos = focus_pane(win, left=False, label="G1 split right")
            until(lambda: win.pane_of(2) == tab_panes[2][1], "G1 right split pane focused", 5)
            left_pos = focus_pane(win, left=True, label="G1 split left")
            until(lambda: win.pane_of(2) == tab_panes[2][0], "G1 left split pane focused", 5)
            time.sleep(G1_SETTLE_S)
            _, before_g1 = read_draws(rec_trace)
            time.sleep(G1_WATCH_S)
            _, after_g1 = read_draws(rec_trace)
            g1_draws = after_g1[len(before_g1) :]
            print(
                f"note: G1 split-idle: {len(g1_draws)} frames in {G1_WATCH_S:g} s "
                f"({len(g1_draws) / G1_WATCH_S:.2f} fps) [clicked right={right_pos} left={left_pos}]",
                file=sys.stderr,
                flush=True,
            )
            check(
                "G1",
                len(g1_draws) == 0,
                f"{len(g1_draws)} frames in {G1_WATCH_S:g} s on idle split tab ({len(g1_draws) / G1_WATCH_S:.1f} fps)",
            )
            show_tab(win, 0)

        # Timed parts (G4, G2, G3): reopen same clean 70-pane session without BOLTTY_CONTROL_RECORD (when clean).
        # When a planted fault is given, first measure a clean recorded 70-pane baseline on the same session
        # (record ON, fault OFF) so the faulty window (record ON, fault ON) is compared against a matching record.
        idle_stats: dict[str, float] | None = None
        if wanted & {"G2", "G3", "G4"}:
            clean_rec_idle: dict[str, float] | None = None
            clean_g2_draw_p95: float | None = None
            clean_g3_draw_p95: float | None = None
            if FAULT is not None:
                clean_trace = switch_window(
                    win,
                    "seventy-clean-rec",
                    expected_panes=70,
                    record_on=True,
                    fault=None,
                )
                clean_rec_idle = type_idle_keys(win, keys, "G4 70-pane clean-rec", clean_trace, tab0_click)
                if "G2" in wanted:
                    cg2_draws, _ = measure_g2(win, clean_trace, tab0_click, tab_panes[TITLE_TAB][0], side_box, "g2-clean")
                    if len(cg2_draws) >= 3:
                        clean_g2_draw_p95 = percentile([d[1] for d in cg2_draws], 0.95)
                        print(
                            f"note: G2 clean-rec baseline: n={len(cg2_draws)} draw p95={clean_g2_draw_p95:.2f} ms",
                            file=sys.stderr,
                            flush=True,
                        )
                if "G3" in wanted:
                    cg3_draws, _, _, _, _ = measure_g3(
                        win, clean_trace, g3_start_x, g3_start_y, g3_last_y, side_box, "g3-clean"
                    )
                    if len(cg3_draws) >= 5:
                        clean_g3_draw_p95 = percentile([d[1] for d in cg3_draws], 0.95)
                        print(
                            f"note: G3 clean-rec baseline: n={len(cg3_draws)} draw p95={clean_g3_draw_p95:.2f} ms",
                            file=sys.stderr,
                            flush=True,
                        )

            show_tab(win, 0)
            away_checked(win, "ref-side away")
            time.sleep(0.4)
            ref_side = side_column_shot(win, "ref-side", side_box)
            timed_trace = switch_window(
                win,
                "seventy-timed",
                expected_panes=70,
                record_on=FAULT is not None,
                fault=FAULT,
            )
            timed_side = side_column_shot(win, "timed-side", side_box)
            setup_diff = diff_pixel_count(ref_side, timed_side)
            print(
                f"note: timed 70-pane side-column check vs recorded setup: diff_px={setup_diff} (box={side_box})",
                file=sys.stderr,
                flush=True,
            )

            if "G4" in wanted and win1 is not None and keys1 is not None and trace1 is not None and click1 is not None:
                one_ms_all: list[float] = []
                one_nodes_all: list[float] = []
                sev_ms_all: list[float] = []
                sev_nodes_all: list[float] = []
                turn_notes: list[str] = []
                for turn in range(1, G4_TURNS + 1):
                    oms, onodes = collect_idle_keys(win1, keys1, f"G4 1-pane t{turn}", trace1, click1)
                    one_ms_all.extend(oms)
                    one_nodes_all.extend(onodes)
                    sms, snodes = collect_idle_keys(win, keys, f"G4 70-pane t{turn}", timed_trace, tab0_click)
                    sev_ms_all.extend(sms)
                    sev_nodes_all.extend(snodes)
                    turn_notes.append(f"t{turn}={statistics.median(oms):.2f}/{statistics.median(sms):.2f}")
                keys1.close()
                win1.close()
                keys1 = None
                win1 = None
                print(
                    f"note: G4 turns (1p/70p p50 ms): {' '.join(turn_notes)}",
                    file=sys.stderr,
                    flush=True,
                )
                one_stats = summarize_draws("G4 1-pane", one_ms_all, one_nodes_all)
                idle_stats = summarize_draws("G4 70-pane", sev_ms_all, sev_nodes_all)
                base_limit = G4_RATIO * one_stats["draw_p50"] + G4_SLACK_MS
                rec_excess = (
                    max(0.0, clean_rec_idle["draw_p50"] - base_limit)
                    if clean_rec_idle is not None
                    else 0.0
                )
                limit = base_limit + rec_excess
                check(
                    "G4",
                    idle_stats["draw_p50"] <= limit,
                    f"70-pane median draw {idle_stats['draw_p50']:.2f} ms > limit {limit:.2f} ms "
                    f"(1-pane {one_stats['draw_p50']:.2f} ms"
                    + (f", clean-rec 70-pane {clean_rec_idle['draw_p50']:.2f} ms)" if clean_rec_idle else ")"),
                )
            else:
                idle_stats = type_idle_keys(win, keys, "G4 70-pane", timed_trace, tab0_click)

            # G2: one hidden drawn tab changing its OSC title 4 times a second.
            if "G2" in wanted:
                g2_draws, g2_diff_px = measure_g2(
                    win, timed_trace, tab0_click, tab_panes[TITLE_TAB][0], side_box, "g2"
                )
                wrong2: list[str] = []
                if g2_diff_px <= 0:
                    wrong2.append("side-tabs column pixels did not change during G2 title updates")
                if len(g2_draws) < 3:
                    wrong2.append(f"only {len(g2_draws)} frames in {G2_WATCH_S:g} s during 4 Hz title updates")
                else:
                    g2_nodes_p95 = percentile([float(d[2]) for d in g2_draws], 0.95)
                    g2_draw_p95 = percentile([d[1] for d in g2_draws], 0.95)
                    base_nodes = clean_rec_idle["nodes_p50"] if clean_rec_idle is not None else idle_stats["nodes_p50"]
                    nodes_limit = base_nodes + G2_NODES_SLACK
                    if clean_g2_draw_p95 is not None and clean_rec_idle is not None:
                        draw_base = max(clean_rec_idle["draw_p95"], clean_g2_draw_p95)
                        draw_base_label = f"clean-rec {draw_base:.2f} ms"
                    else:
                        draw_base = idle_stats["draw_p95"]
                        draw_base_label = f"idle p95 {draw_base:.2f} ms"
                    draw_limit = draw_base + G2_DRAW_SLACK_MS
                    print(
                        f"note: G2 hidden-title: n={len(g2_draws)} nodes p95={g2_nodes_p95:.0f} "
                        f"(limit {nodes_limit:.0f}), draw p95={g2_draw_p95:.2f} ms (limit {draw_limit:.2f} ms) "
                        f"[side_diff_px={g2_diff_px}]",
                        file=sys.stderr,
                        flush=True,
                    )
                    if g2_nodes_p95 > nodes_limit:
                        wrong2.append(
                            f"nodes p95 {g2_nodes_p95:.0f} > limit {nodes_limit:.0f} "
                            f"(idle p50 {base_nodes:.0f} + {G2_NODES_SLACK:g})"
                        )
                    if g2_draw_p95 > draw_limit:
                        wrong2.append(
                            f"draw p95 {g2_draw_p95:.2f} ms > limit {draw_limit:.2f} ms "
                            f"({draw_base_label} + {G2_DRAW_SLACK_MS:g})"
                        )
                check("G2", not wrong2, "; ".join(wrong2))

            # G3: pointer moving over the side tabs.
            if "G3" in wanted:
                g3_draws, g3_diff_px, away_pos, first_pos, last_pos = measure_g3(
                    win, timed_trace, g3_start_x, g3_start_y, g3_last_y, side_box, "g3"
                )
                wrong3: list[str] = []
                if g3_diff_px <= 0:
                    wrong3.append("side-tabs column pixels did not change while hovering side tabs")
                if len(g3_draws) < 5:
                    wrong3.append(f"only {len(g3_draws)} frames while moving pointer over side tabs")
                else:
                    g3_nodes_p95 = percentile([float(d[2]) for d in g3_draws], 0.95)
                    g3_draw_p95 = percentile([d[1] for d in g3_draws], 0.95)
                    base_nodes = clean_rec_idle["nodes_p50"] if clean_rec_idle is not None else idle_stats["nodes_p50"]
                    nodes_limit = base_nodes + G3_NODES_SLACK
                    if clean_g3_draw_p95 is not None and clean_rec_idle is not None:
                        draw_base = max(clean_rec_idle["draw_p95"], clean_g3_draw_p95)
                        draw_base_label = f"clean-rec {draw_base:.2f} ms"
                    else:
                        draw_base = idle_stats["draw_p95"]
                        draw_base_label = f"idle p95 {draw_base:.2f} ms"
                    draw_limit = draw_base + G3_DRAW_SLACK_MS
                    print(
                        f"note: G3 pointer-move: n={len(g3_draws)} nodes p95={g3_nodes_p95:.0f} "
                        f"(limit {nodes_limit:.0f}), draw p95={g3_draw_p95:.2f} ms (limit {draw_limit:.2f} ms) "
                        f"[away={away_pos} sweep={first_pos}->{last_pos} side_diff_px={g3_diff_px}]",
                        file=sys.stderr,
                        flush=True,
                    )
                    if g3_nodes_p95 > nodes_limit:
                        wrong3.append(
                            f"nodes p95 {g3_nodes_p95:.0f} > limit {nodes_limit:.0f} "
                            f"(idle p50 {base_nodes:.0f} + {G3_NODES_SLACK:g})"
                        )
                    if g3_draw_p95 > draw_limit:
                        wrong3.append(
                            f"draw p95 {g3_draw_p95:.2f} ms > limit {draw_limit:.2f} ms "
                            f"({draw_base_label} + {G3_DRAW_SLACK_MS:g})"
                        )
                check("G3", not wrong3, "; ".join(wrong3))

            if "G5" in wanted:
                rec_trace = switch_window(win, "seventy-g5", expected_panes=70, record_on=True, fault=FAULT)
                g5_idle_stats = type_idle_keys(win, keys, "G5 idle baseline", rec_trace, tab0_click, count=12)
            else:
                g5_idle_stats = None
        elif "G5" in wanted:
            show_tab(win, 0)
            g5_idle_stats = type_idle_keys(win, keys, "G5 idle baseline", rec_trace, tab0_click, count=12)
        else:
            g5_idle_stats = None

        # G5: 10 working badges (control record on so badge row landmarks and states are checked).
        if "G5" in wanted and g5_idle_stats is not None:
            show_tab(win, 0)
            for tab_idx in MOVING_TABS:
                send_pane(win, tab_panes[tab_idx][0], "sleep 3600\n")

            def all_working() -> bool:
                rows = win.rows_by_tab()
                return all(
                    drawn(rows.get(t)) and (rows.get(t) or {}).get("state") == "working"
                    for t in MOVING_TABS
                )

            if not wait(all_working, 10.0, 0.2):
                rows = win.rows_by_tab()
                states = {t: (rows.get(t) or {}).get("state") for t in MOVING_TABS}
                raise Fail(f"G5: not all 10 tabs entered working state ({states})")

            rows = win.rows_by_tab()
            badge_boxes: dict[int, tuple[int, int, int, int]] = {}
            for t in MOVING_TABS:
                bx, by, bw, bh = rows[t]["box"]
                if by + bh > RIG_H:
                    raise Fail(f"G5: working tab {t} row box {[bx, by, bw, bh]} is below viewport {RIG_H}")
                badge_boxes[t] = (int(bx), int(by), min(72, int(bw)), int(bh))

            min_x = min(b[0] for b in badge_boxes.values())
            min_y = min(b[1] for b in badge_boxes.values())
            max_x = max(b[0] + b[2] for b in badge_boxes.values())
            max_y = max(b[1] + b[3] for b in badge_boxes.values())
            grab_w, grab_h = max_x - min_x, max_y - min_y

            win.focus_window()
            win.away()
            time.sleep(0.5)

            seen_hashes: dict[int, set[bytes]] = {t: set() for t in MOVING_TABS}
            grabber = ScreenGrab(win.env["DISPLAY"])
            try:
                _, before_g5 = read_draws(rec_trace)
                end_at = time.monotonic() + G5_WATCH_S
                samples = 0
                while time.monotonic() < end_at:
                    t_step = time.monotonic()
                    raw, stride = grabber.grab(min_x, min_y, grab_w, grab_h)
                    bpp = stride // grab_w
                    for t, (bx, by, bw, bh) in badge_boxes.items():
                        ox, oy = bx - min_x, by - min_y
                        h = hashlib.blake2b(digest_size=16)
                        for row_y in range(oy, oy + bh):
                            start = row_y * stride + ox * bpp
                            h.update(raw[start : start + bw * bpp])
                        seen_hashes[t].add(h.digest())
                    samples += 1
                    rest = G5_STEP_INTERVAL_S - (time.monotonic() - t_step)
                    if rest > 0:
                        time.sleep(rest)
                _, after_g5 = read_draws(rec_trace)
            finally:
                grabber.close()

            g5_draws = after_g5[len(before_g5) :]
            step_counts = {t: len(seen_hashes[t]) for t in MOVING_TABS}
            min_steps = min(step_counts.values())
            g5_nodes_p95 = percentile([float(d[2]) for d in g5_draws], 0.95) if g5_draws else 0.0
            nodes_limit = g5_idle_stats["nodes_p50"] + G5_NODES_SLACK

            # Unfocused quiet check while the 10 badges are still working.
            win.unfocus()
            win.away()
            time.sleep(0.8)
            _, before_unf = read_draws(rec_trace)
            time.sleep(G5_QUIET_S)
            _, after_unf = read_draws(rec_trace)
            unfocused_frames = len(after_unf) - len(before_unf)

            # Stop the 10 working processes.
            for tab_idx in MOVING_TABS:
                send_pane(win, tab_panes[tab_idx][0], "\x03")
            time.sleep(0.5)

            # Animations-off quiet check (separate tiny 2-tab window: tab 0 active idle, tab 1 working
            # so tab 1's badge is drawn without tab 0's active command timer ticking at 1 Hz).
            anim_off_settings = {**base_settings, "animations": False}
            win_off = open_window(work, "g5-anim-off", SHOT_W, SHOT_H, anim_off_settings, fault=FAULT)
            try:
                win_off.focus_window()
                win_off.new_tab()
                show_tab(win_off, 0)
                p1 = win_off.pane_of(1)
                send_pane(win_off, p1, "sleep 3600\n")
                until(
                    lambda: drawn(win_off.rows_by_tab().get(1))
                    and (win_off.rows_by_tab().get(1) or {}).get("state") == "working",
                    "anim-off working badge",
                    10,
                )
                win_off.away()
                time.sleep(1.0)
                _, before_off = read_draws(win_off.work / "frames.csv")
                time.sleep(G5_QUIET_S)
                _, after_off = read_draws(win_off.work / "frames.csv")
                anim_off_frames = len(after_off) - len(before_off)
            finally:
                win_off.close()

            print(
                f"note: G5 badges: samples={samples}, draws={len(g5_draws)}, min_steps={min_steps} "
                f"(per tab {list(step_counts.values())}), nodes p95={g5_nodes_p95:.0f} (limit {nodes_limit:.0f}), "
                f"unfocused={unfocused_frames}, anim_off={anim_off_frames}",
                file=sys.stderr,
                flush=True,
            )
            wrong5: list[str] = []
            if min_steps < G5_MIN_STEPS:
                wrong5.append(
                    f"min visual steps {min_steps} < {G5_MIN_STEPS} in 2 s "
                    f"(per tab {list(step_counts.values())})"
                )
            if g5_draws and g5_nodes_p95 > nodes_limit:
                wrong5.append(
                    f"nodes p95 {g5_nodes_p95:.0f} > limit {nodes_limit:.0f} "
                    f"(idle p50 {g5_idle_stats['nodes_p50']:.0f} + {G5_NODES_SLACK:g})"
                )
            if unfocused_frames != 0:
                wrong5.append(f"{unfocused_frames} frames in {G5_QUIET_S:g} s while unfocused")
            if anim_off_frames != 0:
                wrong5.append(f"{anim_off_frames} frames in {G5_QUIET_S:g} s with animations off")
            check("G5", not wrong5, "; ".join(wrong5))
    finally:
        if keys1 is not None:
            keys1.close()
        if win1 is not None:
            win1.close()
        keys.close()
        win.close()


# ---------------------------------------------------------------- G6: cache check + pixel identity


def run_one_cache_gate(
    gate: str,
    only: str | None,
    work: Path,
    shard_id: int,
) -> tuple[str, int, str, list[str], float]:
    started = time.monotonic()
    label = f"{gate}[{only.split(',')[0]}..]" if only else gate
    stale_log = work / f"stale-{shard_id}-{gate}.jsonl"
    env = {
        **os.environ,
        "BOLTTY_CACHE_CHECK": "1",
        "BOLTTY_GATE_STALE_LOG": str(stale_log),
        "BOLTTY_GATE_LOCK_HELD": "1",
    }
    argv = [sys.executable, "-B", str(HERE / gate), "--app", str(APP)]
    if only:
        argv += ["--only", only]
    done = subprocess.run(argv, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, check=False)
    fails = [line for line in done.stdout.splitlines() if line.startswith("FAIL")]
    stale = stale_log.read_text(encoding="utf-8", errors="replace").splitlines() if stale_log.exists() else []
    summary = fails[0][:160] if fails else (done.stdout.splitlines()[-1][:160] if done.stdout.splitlines() else "")
    return label, done.returncode, summary, stale, time.monotonic() - started


def capture_side_column(
    work: Path,
    name: str,
    repos: list[Path],
    fault: str | None,
    round_trip: bool,
) -> tuple[np.ndarray, np.ndarray | None, list[str]]:
    """Opens a deterministic 4-tab, 2-repo (1 split) window and captures the side-tabs column.
    When `round_trip` is true, mutates and restores the exact same state, captures `after`, and exercises
    a pane command exit under BOLTTY_CACHE_CHECK=1 to catch missed state inputs."""
    settings = {
        "tab_style": "vertical",
        "tab_groups": "project",
        "tools_panel": "off",
        "restore_layout": False,
        "new_window_panes": 1,
        "animations": False,
        "cursor_blink": "off",
        "change_counts": True,
    }
    extra_env = {"BOLTTY_CACHE_CHECK": "1"} if round_trip else None
    win = open_window(work, name, SHOT_W, SHOT_H, settings, fault=fault, extra_env=extra_env)
    try:
        win.focus_window()
        for idx in range(1, 4):
            win.x("key", "ctrl+shift+t")
            until(lambda n=idx + 1: len(win.workspace()["groups"]) >= n, f"g6 tab {idx}", 15)
            if idx == 1:
                time.sleep(0.05)
                win.x("key", "ctrl+shift+d")
                until(lambda: len(win.panes()) >= 3, "g6 tab 1 split", 15)
        tab_panes = [leaves(g["layout"]) for g in win.workspace()["groups"]]
        all_panes = [p for ps in tab_panes for p in ps]
        until(lambda: all((win.cwd(p) or "").endswith("/HIH") for p in all_panes), "g6 shells", 20)
        targets = [repos[0], repos[0], repos[1], repos[1]]
        for t_idx, ps in enumerate(tab_panes):
            for p in ps:
                send_pane(win, p, f"cd {targets[t_idx]}; clear\n")
        until(
            lambda: all(
                win.cwd(p) == str(targets[t_idx]) for t_idx, ps in enumerate(tab_panes) for p in ps
            ),
            "g6 repos",
            20,
        )
        unfold_all_bottom_up(win, 2, seconds=12.0)
        # Show every tab once so none starts with a post-cd unread/attention dot before the baseline shot.
        for t in (1, 2, 3, 0):
            show_tab(win, t)
        # Wait for +3 badges on all 4 tabs.
        until(
            lambda: all((win.rows_by_tab().get(t) or {}).get("changes") == "+3" for t in range(4)),
            "g6 badges settled",
            10,
        )
        focus_pane(win, left=True, label="g6 focus")
        time.sleep(0.8)

        col = win.landmark_box("side-tabs-list") or [0, 0, 240, SHOT_H]
        col_w = int(col[0] + col[2]) + 8
        shot_before = np.asarray(win.shot("before"))[:, :col_w, :3].copy()

        shot_after: np.ndarray | None = None
        stale: list[str] = []
        if round_trip:
            # Round-trip mutations: switch tab & back, fold & unfold beta, hover side tabs & away, rename & clear.
            show_tab(win, 2)
            show_tab(win, 0)
            headers = [line for line in win.landmark_lines("side-tab-group").values() if drawn(line)]
            beta = next((h for h in headers if (h.get("project") or "").endswith("repo02")), None)
            if beta:
                win.click_box(beta["box"])
                time.sleep(0.3)
                headers2 = [line for line in win.landmark_lines("side-tab-group").values() if drawn(line)]
                beta2 = next((h for h in headers2 if (h.get("project") or "").endswith("repo02")), None)
                if beta2:
                    win.click_box(beta2["box"])
                    time.sleep(0.3)
            row1 = win.rows_by_tab().get(1)
            if row1 and drawn(row1):
                rx, ry, rw, rh = row1["box"]
                win.move(int(rx + rw / 2), int(ry + rh / 2))
                time.sleep(0.2)
            win.owner.call(3, "tab_rename", tab_id=tab_panes[2][0], name="temp-g6")
            time.sleep(0.3)
            win.owner.call(3, "tab_rename", tab_id=tab_panes[2][0], name="")
            time.sleep(0.3)
            show_tab(win, 0)
            focus_pane(win, left=True, label="g6 focus after")
            win.key("x", "BackSpace")
            away_checked(win, "g6 away after")
            time.sleep(0.8)
            shot_after = np.asarray(win.shot("after"))[:, :col_w, :3].copy()

            # State transition check under BOLTTY_CACHE_CHECK=1 (catches side-cache-key-misses-state).
            send_pane(win, tab_panes[0][0], "sh -c 'sleep 0.5; exit 3'\n")
            wait(
                lambda: (win.rows_by_tab().get(0) or {}).get("state") == "failed",
                4.0,
                0.1,
            )
            time.sleep(0.4)
            stale = [str(line) for line in win.records() if line.get("record") == "stale-cache"]

        return shot_before, shot_after, stale
    finally:
        win.close()


def run_g6_shots(work: Path) -> tuple[list[str], list[str]]:
    problems: list[str] = []
    repos = make_repos(work / "g6-repos", 2)
    before, after, stale = capture_side_column(work, "g6-cached", repos, fault=FAULT, round_trip=True)
    if SAVE_SHOT:
        out = Path(SAVE_SHOT)
        out.parent.mkdir(parents=True, exist_ok=True)
        Image.fromarray(before.astype(np.uint8)).save(out)
        print(f"note: G6 saved before shot to {out}", file=sys.stderr, flush=True)
    if after is None or before.shape != after.shape or not np.array_equal(before, after):
        diff = (
            int(np.count_nonzero(np.any(before != after, axis=2)))
            if after is not None and before.shape == after.shape
            else -1
        )
        problems.append(f"round-trip screenshot differs ({diff} pixels)")
    if FAULT is None:
        uncached, _, _ = capture_side_column(work, "g6-uncached", repos, fault="side-tabs-uncached", round_trip=False)
        if before.shape != uncached.shape or not np.array_equal(before, uncached):
            diff = (
                int(np.count_nonzero(np.any(before != uncached, axis=2)))
                if before.shape == uncached.shape
                else -1
            )
            problems.append(f"cached vs uncached screenshot differs ({diff} pixels)")
    if COMPARE_SHOT:
        ref = np.asarray(Image.open(COMPARE_SHOT).convert("RGB"))
        if before.shape != ref.shape or not np.array_equal(before, ref):
            diff = (
                int(np.count_nonzero(np.any(before != ref, axis=2)))
                if before.shape == ref.shape
                else -1
            )
            problems.append(f"screenshot differs from {COMPARE_SHOT} ({diff} pixels)")
    return problems, stale


def run_g6(work: Path) -> None:
    problems: list[str] = []
    stale_all: list[str] = []
    with concurrent.futures.ThreadPoolExecutor(max_workers=8) as pool:
        shot_fut = pool.submit(run_g6_shots, work)
        gate_futs = [
            pool.submit(run_one_cache_gate, gate, only, work, idx)
            for idx, (gate, only) in enumerate(CACHE_GATE_RUNS)
        ]
        for fut in concurrent.futures.as_completed(gate_futs):
            label, rc, summary, stale, elapsed = fut.result()
            print(
                f"note: G6 {label}: exit={rc} stale={len(stale)} in {elapsed:.1f} s",
                file=sys.stderr,
                flush=True,
            )
            if stale:
                print(f"note: G6 {label} stale[0]: {stale[0][:240]}", file=sys.stderr, flush=True)
            if rc != 0:
                problems.append(f"{label} exit {rc} ({summary})")
            stale_all.extend(stale)
        shot_problems, shot_stale = shot_fut.result()
        problems.extend(shot_problems)
        stale_all.extend(shot_stale)
    if stale_all:
        problems.append(f"{len(stale_all)} stale-cache lines, first {stale_all[0][:180]}")
    check("G6", not problems, "; ".join(problems))


# ---------------------------------------------------------------- G7: open files (RLIMIT_NOFILE = 1024)


def run_g7(work: Path) -> None:
    """Starts boltty (and its boltty-server) with soft RLIMIT_NOFILE = 1024, opens 120 panes,
    verifies all 120 print, and verifies `ulimit -Sn` inside every pane reports 1024."""
    orig_soft, orig_hard = resource.getrlimit(resource.RLIMIT_NOFILE)
    if orig_hard < G7_SOFT_NOFILE:
        raise Fail(f"G7: hard RLIMIT_NOFILE {orig_hard} < {G7_SOFT_NOFILE}")
    resource.setrlimit(resource.RLIMIT_NOFILE, (G7_SOFT_NOFILE, orig_hard))
    settings = {
        "tab_style": "vertical",
        "tab_groups": "project",
        "tools_panel": "off",
        "restore_layout": False,
        "new_window_panes": 1,
        "animations": False,
        "cursor_blink": "off",
        "change_counts": False,
    }
    win: SideWindow | None = None
    opened = 0
    try:
        win = open_window(work, "g7-nofile", SHOT_W, SHOT_H, settings, fault=FAULT)
        win.focus_window()
        win.x("key", "ctrl+shift+d")
        until(lambda: len(win.panes()) >= 2, "g7 tab 0 split", 15)
        opened = len(win.panes())
        for tab_idx in range(1, G7_TABS):
            win.x("key", "ctrl+shift+t")
            until(lambda n=tab_idx + 1: len(win.workspace()["groups"]) >= n, f"g7 tab {tab_idx}", 15)
            opened = len(win.panes())
            win.x("key", "ctrl+shift+d")
            want_panes = (tab_idx + 1) * 2
            until(lambda p=want_panes: len(win.panes()) >= p, f"g7 split tab {tab_idx}", 15)
            opened = len(win.panes())

        all_panes = win.panes()
        if len(all_panes) != G7_PANES:
            raise Fail(f"opened {len(all_panes)} panes, want {G7_PANES}")
        until(lambda: all((win.cwd(p) or "").endswith("/HIH") for p in all_panes), "all 120 shells ready", 45)

        for idx, pane_id in enumerate(all_panes):
            send_pane(win, pane_id, f'printf "G7-P{idx:03d} ""ULIMIT=%s\\n" "$(ulimit -Sn)"\n')

        deadline = time.monotonic() + 30.0
        seen_ulimit: dict[int, str] = {}
        while time.monotonic() < deadline and len(seen_ulimit) < G7_PANES:
            for idx, pane_id in enumerate(all_panes):
                if idx in seen_ulimit:
                    continue
                text = win.pane_text(pane_id)
                match = re.search(rf"(?m)^G7-P{idx:03d} ULIMIT=(\d+)\s*$", text)
                if match:
                    seen_ulimit[idx] = match.group(1)
            if len(seen_ulimit) < G7_PANES:
                time.sleep(0.2)

        wrong7: list[str] = []
        if len(seen_ulimit) != G7_PANES:
            wrong7.append(f"only {len(seen_ulimit)} of {G7_PANES} panes printed their marker")
        bad_limits = {i: v for i, v in seen_ulimit.items() if v != str(G7_SOFT_NOFILE)}
        if bad_limits:
            sample = list(bad_limits.items())[:5]
            wrong7.append(
                f"{len(bad_limits)} panes reported ulimit -Sn != {G7_SOFT_NOFILE} (e.g. {sample})"
            )
        print(
            f"note: G7 open-files: opened={len(all_panes)}, printed={len(seen_ulimit)}, "
            f"ulimit_ok={len(seen_ulimit) - len(bad_limits)}/{G7_PANES}",
            file=sys.stderr,
            flush=True,
        )
        check("G7", not wrong7, "; ".join(wrong7))
    except (Fail, KeyError, IndexError, TypeError, ValueError, OSError, subprocess.CalledProcessError) as error:
        check("G7", False, f"at {opened} panes: {error}")
    finally:
        if win is not None:
            win.close()
        resource.setrlimit(resource.RLIMIT_NOFILE, (orig_soft, orig_hard))


def main() -> int:
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))
    if unknown := [number for number in sorted(ONLY) if number not in NAMES]:
        print(f"no such check: {', '.join(unknown)}; the checks are {', '.join(NAMES)}", file=sys.stderr)
        return 2
    if FAULT and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1

    wanted = set(chosen())
    work = Path(tempfile.mkdtemp(prefix="boltty-side-frames-"))
    try:
        main_checks = wanted & {"G1", "G2", "G3", "G4", "G5"}
        if main_checks:
            # Raise soft RLIMIT_NOFILE only around G1..G5 so 70 panes can run even on pre-F7 builds;
            # G7 never raises it and explicitly tests soft RLIMIT_NOFILE = 1024.
            orig_soft, orig_hard = resource.getrlimit(resource.RLIMIT_NOFILE)
            target_nofile = min(65536, orig_hard)
            raised = orig_soft < target_nofile
            if raised:
                resource.setrlimit(resource.RLIMIT_NOFILE, (target_nofile, orig_hard))
                print(
                    f"note: raised soft RLIMIT_NOFILE from {orig_soft} to {target_nofile} for G1..G5 (hard {orig_hard})",
                    file=sys.stderr,
                    flush=True,
                )
            try:
                run_g1_to_g5(work, main_checks)
            except (Fail, KeyError, IndexError, TypeError, ValueError, OSError, subprocess.CalledProcessError) as error:
                for number in sorted(main_checks):
                    check(number, False, f"stopped: {error}")
            finally:
                if raised:
                    resource.setrlimit(resource.RLIMIT_NOFILE, (orig_soft, orig_hard))
        if "G6" in wanted:
            try:
                run_g6(work)
            except (Fail, KeyError, IndexError, TypeError, ValueError, OSError, subprocess.CalledProcessError) as error:
                check("G6", False, f"stopped: {error}")
        if "G7" in wanted:
            run_g7(work)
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
