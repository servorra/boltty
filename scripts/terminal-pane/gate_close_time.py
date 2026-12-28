#!/usr/bin/env python3
"""Gates C1 to C4 and C6: closing a 70-pane window unmaps/leaves the compositor promptly and exits cleanly.

Usage: gate_close_time.py [--app PATH] [--only C1,C2,C3,C4,C6] [--fault NAME] [--keep]

Fixture (C1 to C4): one 2560 x 1440 window on a private session server and Xvfb, side tabs on (vertical, grouped by
project), tools panel off, change counts on, animations on, cursor blink off, holding 58 tabs across 12 dirty
git repositories with 12 split tabs (70 panes in all). Each check sends WM_DELETE_WINDOW and measures time from
the X11 ClientMessage to (a) the window unmapped/destroyed on X11, and (b) the window process exiting.

Fixture (C6): one 1600 x 1000 window in a private headless sway compositor (Wayland, xwayland disabled) on a
private session server, 70 idle panes across 12 dirty git repositories. Sends `[pid=<pid>] kill` (Wayland
xdg_toplevel.close) over sway IPC and measures time to (a) the window gone from sway's tree, and (b) process exit.

Expected results, fixed before the run:
  C1 idle-70        70 idle panes across 12 repositories: window gone within 0.3 s, process gone within 1.0 s.
  C2 busy-8         C1 plus 8 hidden panes printing nonstop: window gone within 0.3 s, process gone within 1.0 s.
  C3 slow-tree      C1 plus a repository whose change-counts read takes over 5 s, closed while the read runs:
                    window gone within 0.3 s, process gone within 1.0 s.
  C4 busy-and-slow  C2 and C3 together (8 printing panes and an in-flight > 5 s change read): window gone within
                    0.3 s, process gone within 1.0 s.
  C6 wayland-70     Wayland (private headless sway), 70 idle panes: gone from compositor within 0.3 s, process gone
                    within 1.0 s.

Planted fault (BOLTTY_CONTROL_FAULT):
  close-waits-for-links   C1, C2, C3, C4, C6

Prints one "PASS Cn name", "FAIL Cn name: why" or "SKIP Cn name: why" per check, then PASS (exit 0) or FAIL (exit 1).
"""

from __future__ import annotations

import base64
import ctypes
import json
import os
import random
import resource
import shutil
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
for _p in (REPO / "scripts", REPO / "scripts/side-tabs", REPO / "scripts/window-chrome", REPO / "scripts/windows"):
    if str(_p) not in sys.path:
        sys.path.insert(0, str(_p))
import boltty_config_xml
import chrome_harness
from boltty_gate_app import render_env, stop_processes, window_servers
from chrome_harness import Fail, until
from gate_change_counts import committed, git
from side_window import SideWindow
from windows_kit import RawConn

ARGS = sys.argv[1:]


def arg(name: str, default: str | None = None) -> str | None:
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(arg("--app", os.environ.get("BOLTTY_BIN", str(REPO / "target/release/boltty")))).resolve()
FAULT = arg("--fault")
ONLY = set((arg("--only") or "").split(",")) - {""}
KEEP = "--keep" in ARGS

RIG_W, RIG_H = 2560, 1440
REPOS = 12
TABS = 58
SPLIT_TABS = {2, 7, 12, 17, 22, 27, 32, 37, 42, 47, 52, 56}
BUSY_TABS = [3, 4, 5, 6, 8, 9, 10, 11]

UNMAP_LIMIT_S = 0.3
EXIT_LIMIT_S = 1.0
CLOSE_CAP_S = 18.0

NAMES = {
    "C1": "idle-70",
    "C2": "busy-8",
    "C3": "slow-tree",
    "C4": "busy-and-slow",
    "C6": "wayland-70",
}
FAULTS = {
    "close-waits-for-links": {"C1", "C2", "C3", "C4", "C6"},
}
SWAY_MAGIC = b"i3-ipc"
IPC_RUN_COMMAND = 0
IPC_GET_TREE = 4
SWAY_CONFIG = """\
output HEADLESS-1 resolution 2560x1440 position 0 0 scale 1
default_border none
default_floating_border none
for_window [app_id=".*"] floating enable
focus_follows_mouse no
xwayland disable
"""
results: dict[str, bool] = {}
skipped: set[str] = set()


def check(number: str, passed: bool, why: str = "") -> None:
    if number in results or number in skipped:
        return
    results[number] = bool(passed)
    print(
        f"PASS {number} {NAMES[number]}" if passed else f"FAIL {number} {NAMES[number]}: {why}",
        flush=True,
    )


def skip(number: str, why: str) -> None:
    if number in results or number in skipped:
        return
    skipped.add(number)
    print(f"SKIP {number} {NAMES[number]}: {why}", flush=True)


def chosen() -> list[str]:
    return [n for n in NAMES if not ONLY or n in ONLY]


# ---------------------------------------------------------------- X11 WM_DELETE_WINDOW and map-state watcher


class XWindowAttributes(ctypes.Structure):
    _fields_ = [
        ("x", ctypes.c_int),
        ("y", ctypes.c_int),
        ("width", ctypes.c_int),
        ("height", ctypes.c_int),
        ("border_width", ctypes.c_int),
        ("depth", ctypes.c_int),
        ("visual", ctypes.c_void_p),
        ("root", ctypes.c_ulong),
        ("c_class", ctypes.c_int),
        ("bit_gravity", ctypes.c_int),
        ("win_gravity", ctypes.c_int),
        ("backing_store", ctypes.c_int),
        ("backing_planes", ctypes.c_ulong),
        ("backing_pixel", ctypes.c_ulong),
        ("save_under", ctypes.c_int),
        ("colormap", ctypes.c_ulong),
        ("map_installed", ctypes.c_int),
        ("map_state", ctypes.c_int),
        ("all_event_masks", ctypes.c_long),
        ("your_event_mask", ctypes.c_long),
        ("do_not_propagate_mask", ctypes.c_long),
        ("override_redirect", ctypes.c_int),
        ("screen", ctypes.c_void_p),
    ]


class ClientMessage(ctypes.Structure):
    _fields_ = [
        ("type", ctypes.c_int),
        ("serial", ctypes.c_ulong),
        ("send_event", ctypes.c_int),
        ("display", ctypes.c_void_p),
        ("window", ctypes.c_ulong),
        ("message_type", ctypes.c_ulong),
        ("format", ctypes.c_int),
        ("data", ctypes.c_long * 5),
    ]


class XEvent(ctypes.Union):
    _fields_ = [("client", ClientMessage), ("pad", ctypes.c_long * 24)]


_ERR_HANDLER_TYPE = ctypes.CFUNCTYPE(ctypes.c_int, ctypes.c_void_p, ctypes.c_void_p)


class XCloseWatcher:
    """Sends WM_DELETE_WINDOW and polls XGetWindowAttributes map_state on one X11 display."""

    def __init__(self, display_name: str) -> None:
        self.x11 = ctypes.CDLL("libX11.so.6")
        self.x11.XOpenDisplay.restype = ctypes.c_void_p
        self.x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
        self.x11.XInternAtom.restype = ctypes.c_ulong
        self.x11.XInternAtom.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_int]
        self.x11.XSendEvent.argtypes = [
            ctypes.c_void_p,
            ctypes.c_ulong,
            ctypes.c_int,
            ctypes.c_long,
            ctypes.c_void_p,
        ]
        self.x11.XGetWindowAttributes.restype = ctypes.c_int
        self.x11.XGetWindowAttributes.argtypes = [
            ctypes.c_void_p,
            ctypes.c_ulong,
            ctypes.POINTER(XWindowAttributes),
        ]
        self.x11.XSync.argtypes = [ctypes.c_void_p, ctypes.c_int]
        self.x11.XFlush.argtypes = [ctypes.c_void_p]
        self.x11.XCloseDisplay.argtypes = [ctypes.c_void_p]
        self.x11.XSetErrorHandler.argtypes = [_ERR_HANDLER_TYPE]
        self._err_flag = [False]

        def _handler(_disp: Any, _ev: Any) -> int:
            self._err_flag[0] = True
            return 0

        self._handler_cb = _ERR_HANDLER_TYPE(_handler)
        self.x11.XSetErrorHandler(self._handler_cb)
        self.display = self.x11.XOpenDisplay(display_name.encode())
        if not self.display:
            raise Fail(f"cannot open display {display_name}")
        self.wm_protocols = self.x11.XInternAtom(self.display, b"WM_PROTOCOLS", 0)
        self.wm_delete = self.x11.XInternAtom(self.display, b"WM_DELETE_WINDOW", 0)

    def is_mapped(self, wid: int) -> bool:
        self._err_flag[0] = False
        attrs = XWindowAttributes()
        ok = self.x11.XGetWindowAttributes(self.display, wid, ctypes.byref(attrs))
        self.x11.XSync(self.display, 0)
        if not ok or self._err_flag[0]:
            return False
        return attrs.map_state != 0

    def send_wm_close(self, wid: int) -> float:
        ev = XEvent()
        ev.client.type = 33
        ev.client.window = wid
        ev.client.message_type = self.wm_protocols
        ev.client.format = 32
        ev.client.data[0] = self.wm_delete
        t0 = time.monotonic()
        if not self.x11.XSendEvent(self.display, wid, 0, 0, ctypes.byref(ev)):
            raise Fail("XSendEvent failed")
        self.x11.XFlush(self.display)
        return t0

    def close(self) -> None:
        self.x11.XCloseDisplay(self.display)


# ---------------------------------------------------------------- fixture helpers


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


def make_slow_repo(folder: Path, file_count: int = 35) -> Path:
    """Repository whose boltty_git::changes::read takes over 5 s (35 tracked modified shuffled files)."""
    folder.mkdir(parents=True, exist_ok=True)
    git(folder, "init", "-q", "-b", "main")
    rng = random.Random(42)
    lines_a = [f"L{i:06d} aaaaaaaa\n" for i in range(90000)]
    text_a = "".join(lines_a)
    for k in range(file_count):
        (folder / f"f{k:02d}.txt").write_text(text_a, encoding="utf-8")
    git(folder, "add", ".")
    git(folder, "commit", "-q", "-m", "base")
    lines_b = list(lines_a)
    rng.shuffle(lines_b)
    text_b = "".join(lines_b)
    for k in range(file_count):
        (folder / f"f{k:02d}.txt").write_text(text_b, encoding="utf-8")
    return folder.resolve()


def repo_for_tab(tab_idx: int) -> int:
    if tab_idx < 50:
        return tab_idx // 5
    return 10 + (tab_idx - 50) // 4


def build_70_panes(win: SideWindow, repos: list[Path]) -> list[list[str]]:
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
    return tab_panes


def reopen_window(
    win: SideWindow,
    group_id: str,
    tag: str,
    changes_log: Path,
) -> tuple[subprocess.Popen[bytes], int]:
    sock = win.work / "window.sock"
    rec = win.work / f"record-{tag}.jsonl"
    err = win.work / f"window-{tag}.err"
    env = dict(win.env)
    env["BOLTTY_CONTROL_RECORD"] = str(rec)
    env["BOLTTY_FRAME_TRACE"] = str(win.work / f"frames-{tag}.csv")
    env["BOLTTY_CHANGES_LOG"] = str(changes_log)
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
            "--reopened",
        ],
        env=env,
        cwd=str(win.work / "home"),
        stdout=subprocess.DEVNULL,
        stderr=err.open("wb"),
    )
    win.procs.append(proc)

    def find_wid() -> str | None:
        if proc.poll() is not None:
            raise Fail(f"reopen {tag} exited: {err.read_text(errors='replace')[-300:]}")
        out = subprocess.run(
            ["xdotool", "search", "--pid", str(proc.pid)],
            env=env,
            check=False,
            capture_output=True,
            text=True,
        ).stdout.split()
        return out[0] if out else None

    wid_s = until(find_wid, f"reopen {tag} wid", 30)
    win.x("windowsize", "--sync", wid_s, str(win.pw), str(win.ph))
    win.x("windowmove", "--sync", wid_s, "0", "0")

    def drawn_main() -> bool:
        if proc.poll() is not None:
            raise Fail(f"reopen {tag} exited early: {err.read_text(errors='replace')[-300:]}")
        return rec.exists() and '"main-window"' in rec.read_text(errors="replace")

    until(drawn_main, f"reopen {tag} main-window", 30)
    time.sleep(1.2)
    return proc, int(wid_s)


def slow_read_starts(clog: Path, slow_repo: Path) -> int:
    if not clog.exists():
        return 0
    prefix = str(slow_repo) + " "
    return sum(
        1
        for line in clog.read_text(errors="replace").splitlines()
        if line.startswith(prefix) and " end " not in line
    )


def wait_for_slow_read_start(clog: Path, slow_repo: Path, prev_starts: int, timeout: float = 25.0) -> int:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        count = slow_read_starts(clog, slow_repo)
        if count > prev_starts:
            return count
        time.sleep(0.05)
    raise Fail(f"slow repo {slow_repo} did not start a change read within {timeout:g} s")


def close_and_judge(
    number: str,
    watcher: XCloseWatcher,
    proc: subprocess.Popen[bytes],
    wid: int,
    owner: Any,
    group_id: str,
) -> None:
    if not watcher.is_mapped(wid):
        raise Fail(f"{number}: window {wid} was not mapped before WM_DELETE_WINDOW")
    t0 = watcher.send_wm_close(wid)
    t_unmap: float | None = None
    t_exit: float | None = None
    t_gclosed: float | None = None
    last_poll = 0.0

    while True:
        now = time.monotonic()
        elapsed = now - t0
        if t_unmap is None and not watcher.is_mapped(wid):
            t_unmap = elapsed
        if t_exit is None and proc.poll() is not None:
            t_exit = elapsed
        if t_gclosed is None and now - last_poll >= 0.02:
            last_poll = now
            try:
                wlist = owner.call(3, "windows_list").get("windows", [])
                grp = next((w for w in wlist if w.get("id") == group_id), None)
                if grp and grp.get("state") == "closed":
                    t_gclosed = time.monotonic() - t0
            except (Fail, OSError, KeyError, ValueError):
                t_gclosed = None
        if t_unmap is not None and t_exit is not None:
            break
        if elapsed >= CLOSE_CAP_S:
            proc.kill()
            proc.wait(timeout=5)
            break
        time.sleep(0.005)

    print(
        f"note: {number} {NAMES[number]}: unmap={t_unmap if t_unmap is not None else -1:.3f} s "
        f"(limit {UNMAP_LIMIT_S:g} s), exit={t_exit if t_exit is not None else -1:.3f} s "
        f"(limit {EXIT_LIMIT_S:g} s), group_closed={t_gclosed if t_gclosed is not None else -1:.3f} s",
        file=sys.stderr,
        flush=True,
    )
    problems: list[str] = []
    if t_unmap is None:
        problems.append(f"window stayed mapped past {CLOSE_CAP_S:g} s")
    elif t_unmap > UNMAP_LIMIT_S:
        problems.append(f"window gone in {t_unmap:.3f} s > limit {UNMAP_LIMIT_S:g} s")
    if t_exit is None:
        problems.append(f"process still alive past {CLOSE_CAP_S:g} s")
    elif t_exit > EXIT_LIMIT_S:
        problems.append(f"process gone in {t_exit:.3f} s > limit {EXIT_LIMIT_S:g} s")
    if proc.returncode not in (0, None) and t_exit is not None:
        problems.append(f"window exited with status {proc.returncode}")
    check(number, not problems, "; ".join(problems))


def start_busy(win: SideWindow, tab_panes: list[list[str]]) -> None:
    for tab_idx in BUSY_TABS:
        send_pane(
            win,
            tab_panes[tab_idx][0],
            'i=0; while :; do printf "busy %d line of output\\n" $i; i=$((i+1)); sleep 0.005; done\n',
        )
    time.sleep(1.5)


def stop_busy(win: SideWindow, tab_panes: list[list[str]]) -> None:
    for tab_idx in BUSY_TABS:
        send_pane(win, tab_panes[tab_idx][0], "\x03")
    time.sleep(0.5)


def run_all(work: Path, wanted: list[str]) -> None:
    repos = make_repos(work / "repos", REPOS)
    slow_repo: Path | None = None
    if any(c in wanted for c in ("C3", "C4")):
        slow_repo = make_slow_repo(work / "slow-repo", file_count=35)

    clog = work / "changes.log"
    chrome_harness.LOGICAL_W, chrome_harness.LOGICAL_H = RIG_W, RIG_H
    settings = {
        "tab_style": "vertical",
        "tab_groups": "project",
        "tools_panel": "off",
        "restore_layout": False,
        "new_window_panes": 1,
        "animations": True,
        "cursor_blink": "off",
        "change_counts": True,
    }
    wdir = work / "win"
    wdir.mkdir(parents=True, exist_ok=True)
    win = SideWindow(
        wdir,
        APP,
        settings,
        fault=FAULT,
        extra_env={
            "SHELL": "/bin/bash",
            "PATH": "/usr/bin:/bin",
            "BOLTTY_CHANGES_LOG": str(clog),
        },
        keep=KEEP,
    )
    until(lambda: win.screen("main-window"), "main window draws", 30)
    watcher = XCloseWatcher(win.env["DISPLAY"])
    try:
        tab_panes = build_70_panes(win, repos)
        wlist = win.owner.call(3, "windows_list").get("windows", [])
        group_id = next((w["id"] for w in wlist if w.get("state") == "open"), None)
        if not group_id:
            raise Fail(f"no open window group in windows_list: {wlist}")

        proc: subprocess.Popen[bytes] = win.process
        wid = int(win.wid)
        need_reopen = False
        busy_running = False
        on_slow = False
        seen_slow_starts = 0

        for number in wanted:
            want_busy = number in ("C2", "C4")
            want_slow = number in ("C3", "C4")

            if not want_busy and busy_running:
                stop_busy(win, tab_panes)
                busy_running = False

            if want_slow and not on_slow and slow_repo is not None:
                # Move tabs 0..2 (never in BUSY_TABS) into the slow repository.
                slow_panes = [p for t in range(3) for p in tab_panes[t]]
                for p in slow_panes:
                    send_pane(win, p, f"cd {slow_repo}; clear\n")
                until(lambda ps=slow_panes: all(win.cwd(p) == str(slow_repo) for p in ps), "panes in slow repo", 25)
                on_slow = True

            if want_busy and not busy_running:
                start_busy(win, tab_panes)
                busy_running = True

            if need_reopen:
                if want_slow and slow_repo is not None:
                    seen_slow_starts = slow_read_starts(clog, slow_repo)
                proc, wid = reopen_window(win, group_id, number.lower(), clog)
            else:
                need_reopen = True

            if want_slow and slow_repo is not None:
                seen_slow_starts = wait_for_slow_read_start(clog, slow_repo, seen_slow_starts, timeout=25.0)
                time.sleep(0.5)
            else:
                time.sleep(0.8)

            close_and_judge(number, watcher, proc, wid, win.owner, group_id)
    finally:
        watcher.close()
        win.close()


class SwayIPC:
    """Minimal i3/sway IPC client over a private sway Unix socket."""

    def __init__(self, sock_path: Path) -> None:
        self.sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.sock.connect(str(sock_path))

    def _recv_exact(self, n: int) -> bytes:
        buf = bytearray()
        while len(buf) < n:
            chunk = self.sock.recv(n - len(buf))
            if not chunk:
                raise Fail("sway IPC closed")
            buf.extend(chunk)
        return bytes(buf)

    def request(self, msg_type: int, payload: bytes = b"") -> Any:
        self.sock.sendall(SWAY_MAGIC + struct.pack("<II", len(payload), msg_type) + payload)
        hdr = self._recv_exact(14)
        if hdr[:6] != SWAY_MAGIC:
            raise Fail(f"bad sway IPC header: {hdr!r}")
        length, _reply_type = struct.unpack("<II", hdr[6:])
        return json.loads(self._recv_exact(length).decode("utf-8"))

    def has_pid(self, pid: int) -> bool:
        def walk(node: dict[str, Any]) -> bool:
            if node.get("pid") == pid:
                return True
            return any(walk(child) for child in node.get("nodes", []) + node.get("floating_nodes", []))

        return walk(self.request(IPC_GET_TREE))

    def send_close(self, pid: int) -> float:
        t0 = time.monotonic()
        reply = self.request(IPC_RUN_COMMAND, f"[pid={pid}] kill".encode())
        if not reply or not all(item.get("success") for item in reply):
            raise Fail(f"sway kill failed for pid {pid}: {reply}")
        return t0

    def close(self) -> None:
        self.sock.close()


def run_c6_wayland(work: Path) -> None:
    if not shutil.which("sway"):
        skip("C6", "sway not installed")
        return

    wdir = work / "wayland"
    wdir.mkdir(mode=0o700, exist_ok=True)
    wdir.chmod(0o700)
    for sub in ("home", "config/boltty", "data", "state", "cache", "runtime"):
        folder = wdir / sub
        folder.mkdir(parents=True, mode=0o700, exist_ok=True)
        folder.chmod(0o700)
    home = wdir / "home"
    runtime = wdir / "runtime"
    (home / ".bashrc").write_text("unset PROMPT_COMMAND\nPS1='$ '\n", encoding="utf-8")
    boltty_config_xml.mark_logo_shown(str(wdir / "state"))
    cfg = wdir / "config/boltty/config.json"
    cfg.write_text(
        json.dumps(
            {
                "post_ai": False,
                "tab_style": "vertical",
                "tab_groups": "project",
                "tools_panel": "off",
                "new_window_panes": 1,
                "restore_layout": False,
                "animations": True,
                "cursor_blink": "off",
                "change_counts": True,
            }
        ),
        encoding="utf-8",
    )
    repos = make_repos(wdir / "repos", REPOS)

    env = {
        k: v
        for k, v in os.environ.items()
        if not k.startswith(("XDG_", "BOLTTY", "WAYLAND", "DISPLAY", "DBUS", "SWAYSOCK", "GIT_"))
    }
    env.update(
        HOME=str(home),
        XDG_CONFIG_HOME=str(wdir / "config"),
        XDG_DATA_HOME=str(wdir / "data"),
        XDG_STATE_HOME=str(wdir / "state"),
        XDG_CACHE_HOME=str(wdir / "cache"),
        XDG_RUNTIME_DIR=str(runtime),
        SHELL="/bin/bash",
        TZ="UTC",
        GSETTINGS_BACKEND="memory",
    )
    render_env(env)
    if FAULT:
        env["BOLTTY_CONTROL_FAULT"] = FAULT

    if any(k in env for k in ("WAYLAND_DISPLAY", "WAYLAND_SOCKET", "DISPLAY", "SWAYSOCK")):
        raise Fail("refusing to start headless sway with inherited display env")

    sway_conf = wdir / "sway.conf"
    sway_conf.write_text(SWAY_CONFIG, encoding="utf-8")
    procs: list[subprocess.Popen[bytes]] = []
    sock = wdir / "window.sock"
    ipc: SwayIPC | None = None
    owner: RawConn | None = None
    try:
        sway = subprocess.Popen(
            ["sway", "--config", str(sway_conf)],
            env={
                **env,
                "WLR_BACKENDS": "headless",
                "WLR_HEADLESS_OUTPUTS": "1",
                "WLR_LIBINPUT_NO_DEVICES": "1",
                "WLR_RENDERER": "pixman",
            },
            stdout=subprocess.DEVNULL,
            stderr=(wdir / "sway.err").open("wb"),
        )
        procs.append(sway)

        def sway_ready() -> tuple[Path, str] | None:
            if sway.poll() is not None:
                raise Fail(f"sway exited: {(wdir / 'sway.err').read_text(errors='replace')[-300:]}")
            ipcs = sorted(runtime.glob("sway-ipc.*.sock"))
            displays = sorted(p.name for p in runtime.glob("wayland-*") if not p.name.endswith(".lock"))
            return (ipcs[0], displays[0]) if ipcs and displays else None

        ipc_path, display = until(sway_ready, "headless sway sockets", 20)
        if not (runtime / display).is_socket() or not ipc_path.resolve().is_relative_to(runtime.resolve()):
            raise Fail(f"sway sockets outside gate runtime folder: {display}, {ipc_path}")
        env["SWAYSOCK"] = str(ipc_path)
        env["WAYLAND_DISPLAY"] = display
        ipc = SwayIPC(ipc_path)

        rec = wdir / "controls-c6.jsonl"
        err = wdir / "win-c6.err"
        wenv = dict(env, BOLTTY_CONTROL_RECORD=str(rec), BOLTTY_FRAME_TRACE=str(wdir / "frames-c6.csv"))
        proc = subprocess.Popen(
            [str(APP), "--socket", str(sock), "--config", str(cfg), "--size", "1600x1000"],
            env=wenv,
            cwd=str(home),
            stdout=subprocess.DEVNULL,
            stderr=err.open("wb"),
        )
        procs.append(proc)
        until(lambda: proc.poll() is not None or sock.exists(), "wayland window socket", 25)
        if proc.poll() is not None:
            raise Fail(f"wayland window exited early: {err.read_text(errors='replace')[-300:]}")
        owner = RawConn(sock)
        owner.auth(Path(f"{sock}.owner").read_text(encoding="utf-8").strip())
        until(lambda: rec.exists() and '"main-window"' in rec.read_text(errors="replace"), "wayland window draws", 25)
        until(lambda: ipc.has_pid(proc.pid), "wayland window in sway tree", 15)

        wlist = owner.call(3, "windows_list")["windows"]
        group_id = next((w["id"] for w in wlist if w.get("state") == "open"), None)
        if not group_id:
            raise Fail(f"no open window group in windows_list: {wlist}")

        for idx in range(1, 70):
            tid = owner.call(1, "open_tab", rows=24, cols=80)["tab_id"]
            owner.call(1, "run", tab_id=tid, argv=["bash", "-i"], cwd=str(repos[idx % len(repos)]))
            owner.call(3, "tab_move", tab_id=tid, window=group_id)
        until(lambda: len(owner.call(1, "list_tabs")["tabs"]) == 70, "70 wayland tabs opened", 30)
        until(
            lambda: Path(f"/proc/{proc.pid}/task").exists()
            and sum(1 for _ in Path(f"/proc/{proc.pid}/task").iterdir()) >= 400,
            "wayland window linked 70 panes",
            30,
        )
        time.sleep(2.0)

        t0 = ipc.send_close(proc.pid)
        t_gone: float | None = None
        t_exit: float | None = None
        t_gclosed: float | None = None
        last_poll = 0.0
        while True:
            now = time.monotonic()
            elapsed = now - t0
            if t_gone is None and not ipc.has_pid(proc.pid):
                t_gone = elapsed
            if t_exit is None and proc.poll() is not None:
                t_exit = elapsed
            if t_gclosed is None and now - last_poll >= 0.02:
                last_poll = now
                try:
                    wl = owner.call(3, "windows_list")["windows"]
                    grp = next((w for w in wl if w.get("id") == group_id), None)
                    if grp and grp.get("state") == "closed":
                        t_gclosed = time.monotonic() - t0
                except (Fail, OSError, KeyError, ValueError):
                    t_gclosed = None
            if t_gone is not None and t_exit is not None:
                break
            if elapsed >= CLOSE_CAP_S:
                proc.kill()
                proc.wait(timeout=5)
                break
            time.sleep(0.005)

        print(
            f"note: C6 wayland-70: compositor_gone={t_gone if t_gone is not None else -1:.3f} s "
            f"(limit {UNMAP_LIMIT_S:g} s), exit={t_exit if t_exit is not None else -1:.3f} s "
            f"(limit {EXIT_LIMIT_S:g} s), group_closed={t_gclosed if t_gclosed is not None else -1:.3f} s",
            file=sys.stderr,
            flush=True,
        )
        problems: list[str] = []
        if t_gone is None:
            problems.append(f"window stayed in compositor past {CLOSE_CAP_S:g} s")
        elif t_gone > UNMAP_LIMIT_S:
            problems.append(f"compositor gone in {t_gone:.3f} s > limit {UNMAP_LIMIT_S:g} s")
        if t_exit is None:
            problems.append(f"process still alive past {CLOSE_CAP_S:g} s")
        elif t_exit > EXIT_LIMIT_S:
            problems.append(f"process gone in {t_exit:.3f} s > limit {EXIT_LIMIT_S:g} s")
        if proc.returncode not in (0, None) and t_exit is not None:
            problems.append(f"window exited with status {proc.returncode}")
        check("C6", not problems, "; ".join(problems))
    finally:
        if ipc is not None:
            ipc.close()
        if owner is not None:
            try:
                owner.close()
            except OSError:
                pass
        for p in reversed(procs):
            if p.poll() is None:
                p.terminate()
                try:
                    p.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    p.kill()
        stop_processes(window_servers(sock))


def main() -> int:
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))
    if unknown := [number for number in sorted(ONLY) if number not in NAMES]:
        print(f"no such check: {', '.join(unknown)}; the checks are {', '.join(NAMES)}", file=sys.stderr)
        return 2
    if FAULT and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    wanted = chosen()
    if not wanted:
        print("FAIL: no checks selected")
        return 1

    orig_soft, orig_hard = resource.getrlimit(resource.RLIMIT_NOFILE)
    target_nofile = min(65536, orig_hard)
    raised = orig_soft < target_nofile
    if raised:
        resource.setrlimit(resource.RLIMIT_NOFILE, (target_nofile, orig_hard))

    work = Path(tempfile.mkdtemp(prefix="boltty-close-time-"))
    try:
        x11_wanted = [n for n in wanted if n != "C6"]
        if x11_wanted:
            try:
                run_all(work, x11_wanted)
            except (Fail, KeyError, IndexError, TypeError, ValueError, OSError, subprocess.CalledProcessError) as error:
                for number in x11_wanted:
                    check(number, False, f"stopped: {error}")
        if "C6" in wanted:
            try:
                run_c6_wayland(work)
            except (Fail, KeyError, IndexError, TypeError, ValueError, OSError, subprocess.CalledProcessError) as error:
                check("C6", False, f"stopped: {error}")
        for number in wanted:
            if number not in skipped:
                check(number, False, "not run")
    finally:
        if raised:
            resource.setrlimit(resource.RLIMIT_NOFILE, (orig_soft, orig_hard))
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)
    if skipped and not results:
        print("SKIP")
        return 0
    passed = all(results.get(n) for n in wanted if n not in skipped) and bool(results)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
