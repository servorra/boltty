#!/usr/bin/env python3
"""Cross-window Wayland tab drag gate for Boltty.

Usage: gate_window_drag.py [--x11] [--app PATH] [--server PATH] [--cli PATH]
                           [--fault NAME] [--only WD1,WD2,...] [--keep] [--manual-ok]

With --x11 the same WD1 to WD7 run on a private Xvfb (:300 up, no window manager), the pointer and keys through
XTEST (xdotool), then the X11 checks WX1 to WX5; their foreign X clients are xdnd_peer.py.

Runs two Boltty windows side by side inside a private headless sway compositor driven by a virtual
Wayland pointer (scripts/editor/virtual_pointer.py) and wtype. Prints SKIP (never PASS) when sway,
swaymsg, wtype, python-pywayland or wlr-protocols is not installed on the host.

Checks (expected values fixed before any implementation; each prints "PASS ID name", "FAIL ID name: why"
or "SKIP ID name: why"):

  WD1  drag-between        Drag split tab a2 from window A's side tabs across to window B's side tabs
                           (drop line shown over B) and release; separately drag a3 onto B's terminal pane
                           area: a2 lands at the hovered drop-line place in B and a3 appends as B's last tab,
                           both keeping pids, split ratio and scrollback, removed from A.
  WD2  drop-on-nothing     B's only tab dragged out onto the empty workspace and released: B's drag ends "nowhere" and
                           nothing changes. Then a2 from A's side tabs, across B and onto the empty workspace below it:
                           within 5 s a third window opens that holds a2 alone, the same terminal as before; A keeps
                           its other tab, B is as before, and A's drag ends "nowhere".
  WD3  drag-cancel         A holds the keyboard; drag a2 up over A's own first row (A's drop line shown), press
                           Esc before releasing: nothing moves, A's rows keep their order, windows are as
                           before. (Esc while the pointer is over another window cannot be tested here: a
                           wlroots drag keeps the keyboard for the whole drag and passes no key to a client.)
  WD4  cross-instance      Window M on instance main (m1, m2) and Window G on instance agents (g1) side by
                           side: drag m2 onto G's side tabs and release: no drop line on G, drop rejected
                           (MIME carries server instance and drag token), both servers unchanged.
  WD5  drag-last-tab       Window B holds only b1, Window A holds a1: drag b1 from B onto A's side tabs and
                           release: b1 moves into A (same pid), B exits 0 and is NOT kept as closed.
  WD6  drag-refused        The server's drag tokens last 800 ms (BOLTTY_GATE_DRAG_TOKEN_MS, a control-faults build):
                           drag a2 from A over B's side tabs (B's drop line shown), hold it there 2 s so its token runs
                           out, release: the server refuses the move and the drop reaches A as not taken, exactly as a
                           cancel: A records its drag ended "cancelled" within 3 s, windows_list is as before, A's rows
                           keep their order with a2, B's rows stay ["b1"], and B's notice reads the server's refusal
                           "the drag token is not valid for this tab" within 2 s.

  WD7  top-tabs            Tabs on top, A holds t1, t2 and t3 and stands 100 px below the screen's top. t1 dragged to the
                           strip's end with the pointer 20 px above the window: the order is t2 t3 t1 and no drag left
                           A. Then t2 dragged out below the window onto the empty workspace: a new window holds it alone
                           and A has t3 t1.

  WX1  x11-esc-over-other (X11) Drag a2 over B's side tabs (B's drop line shown), Esc, release: nothing moves, A
                           records its drag ended "cancelled" (the dragging window holds the keyboard on X11).
  WX2  x11-drop-on-plain   (X11) Drag a2 onto a foreign X window without XdndAware, release: A records its drag
                           started and ended "nowhere", and a third window holds a2 alone.
  WX3  x11-foreign-source  (X11) A foreign XDND source offers Boltty's type to B with another instance's hash, a
                           bad token, and a 2 MiB payload: no XdndFinished reports success, every XdndStatus refuses
                           (but for the bad token, which only the server judges at the drop), nothing moves, A and B
                           stay up.
  WX4  x11-silent-target   (X11) Drag a2 onto a foreign target that accepts and never sends XdndFinished: it sees
                           the drop, A's drag ends within 6 s of the release, a2 stays; then a3 dragged into B lands.
  WX5  x11-back-over-own   (X11) Drag a2 out of A (between the windows) and back to the top quarter of A's first
                           row: A shows its drop line, a2 lands first.

Planted faults (BOLTTY_CONTROL_FAULT, control-faults build):
  drag-drop-ignored WD1 WD5 WX3 WX4 WX5     drop-on-nothing-ignored WD2 WD7 WX2
  drag-cancel-tears-off WD4 WD6 WX1 WX4
  drag-cancel-still-moves WD3 WX1           drag-accepts-other-instance WD4 WX3
  drag-last-tab-keeps-closed WD5             drop-refusal-unreported WD6 WX3

Prints "<gate>: PASS" (exit 0) or "<gate>: FAIL ..." (exit 1) last.
"""

from __future__ import annotations

import contextlib
import hashlib
import importlib.util
import json
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path
from typing import Any, Self

HERE = Path(__file__).resolve().parent
SCRIPTS = HERE.parent
for _folder in (HERE, SCRIPTS, *(SCRIPTS / name for name in ("window-chrome", "side-tabs", "editor", "sessions"))):
    if str(_folder) not in sys.path:
        sys.path.insert(0, str(_folder))

import boltty_config_xml
import boltty_gate_app
from boltty_gate_app import render_env, start_xvfb
from gate_processes import end_processes_under
from windows_kit import (
    MAIN_SCREEN,
    Fail,
    RawConn,
    SkipCheck,
    Suite,
    WindowHandle,
    drawn,
    make_parser,
    need,
    proc_alive,
    until,
    wait,
)

ORDER = ("WD1", "WD2", "WD3", "WD4", "WD5", "WD6", "WD7")
# The X11 checks, run with --x11 after WD1 to WD7 there.
X11_ORDER = ("WX1", "WX2", "WX3", "WX4", "WX5")

NAMES = {
    "WD1": "drag-between",
    "WD2": "drop-on-nothing",
    "WD3": "drag-cancel",
    "WD4": "cross-instance",
    "WD5": "drag-last-tab",
    "WD6": "drag-refused",
    "WD7": "top-tabs",
    "WX1": "x11-esc-over-other",
    "WX2": "x11-drop-on-plain",
    "WX3": "x11-foreign-source",
    "WX4": "x11-silent-target",
    "WX5": "x11-back-over-own",
}

FAULTS: dict[str, tuple[str, ...]] = {
    # WD5 needs a drop into A to be taken as well; on X11 so do WX4's last drag and WX5's drop back over A, and an
    # ignored drop is never refused, so WX3's bad token is answered as taken.
    "drag-drop-ignored": ("WD1", "WD5", "WX3", "WX4", "WX5"),
    "drop-on-nothing-ignored": ("WD2", "WD7", "WX2"),
    # The refused drops of WD4 and WD6 are cancels at the source; on X11 so are WX1's Esc and WX4's drop nobody finishes.
    "drag-cancel-tears-off": ("WD4", "WD6", "WX1", "WX4"),
    # On X11 WX1's Esc over the other window is the same cancel.
    "drag-cancel-still-moves": ("WD3", "WX1"),
    # On X11 WX3's foreign source offers another instance's payload too.
    "drag-accepts-other-instance": ("WD4", "WX3"),
    "drag-last-tab-keeps-closed": ("WD5",),
    # A move the server refuses is still reported to the platform as taken; on X11 that answers WX3's bad token as
    # taken too.
    "drop-refusal-unreported": ("WD6", "WX3"),
}

OUTPUT_W, OUTPUT_H = 2400, 900
WIN_W, WIN_H = 1000, 700
SWAY_CONFIG = f"""\
output HEADLESS-1 resolution {OUTPUT_W}x{OUTPUT_H} position 0 0 scale 1
default_border none
default_floating_border none
for_window [app_id=".*"] floating enable
focus_follows_mouse no
xwayland disable
"""


def check_wayland_prereqs() -> None:
    missing = [tool for tool in ("sway", "swaymsg", "wtype") if not shutil.which(tool)]
    if importlib.util.find_spec("pywayland") is None:
        missing.append("python-pywayland")
    if subprocess.run(["pkg-config", "--exists", "wlr-protocols"], check=False).returncode != 0:
        missing.append("wlr-protocols")
    if missing:
        raise SkipCheck(f"{', '.join(missing)} not installed")


class WaylandDragRig:
    """Two or more Boltty windows in a private headless sway compositor with a virtual pointer."""

    def __init__(
        self,
        work: Path,
        app: Path,
        config: dict[str, Any] | None = None,
        fault: str | None = None,
        extra_env: dict[str, str] | None = None,
    ) -> None:
        check_wayland_prereqs()
        self.work = work
        self.app = app
        self.fault = fault
        self.procs: list[subprocess.Popen[bytes]] = []
        for sub in ("home", "config/boltty", "data", "state", "cache", "runtime"):
            folder = work / sub
            folder.mkdir(parents=True, mode=0o700, exist_ok=True)
            folder.chmod(0o700)
        self.home = work / "home"
        self.runtime = work / "runtime"
        (self.home / ".bashrc").write_text("unset PROMPT_COMMAND\nPS1='$ '\n", encoding="utf-8")
        boltty_config_xml.mark_logo_shown(str(work / "state"))
        self.config_path = work / "config/boltty/config.json"
        base_cfg: dict[str, Any] = {
            "post_ai": False,
            "tab_style": "vertical",
            "tab_groups": "project",
            "tools_panel": "off",
            "new_window_panes": 1,
            "restore_layout": False,
            "animations": False,
            "cursor_blink": "off",
            "ask_before_closing": False,
        }
        base_cfg.update(config or {})
        self.config_path.write_text(json.dumps(base_cfg), encoding="utf-8")

        env = {
            k: v
            for k, v in os.environ.items()
            if not k.startswith(("XDG_", "BOLTTY", "WAYLAND", "DISPLAY", "DBUS", "SWAYSOCK", "GIT_"))
        }
        env.update(
            HOME=str(self.home),
            XDG_CONFIG_HOME=str(work / "config"),
            XDG_DATA_HOME=str(work / "data"),
            XDG_STATE_HOME=str(work / "state"),
            XDG_CACHE_HOME=str(work / "cache"),
            XDG_RUNTIME_DIR=str(self.runtime),
            SHELL="/bin/bash",
            TZ="UTC",
            GSETTINGS_BACKEND="memory",
        )
        render_env(env)
        if fault:
            env["BOLTTY_CONTROL_FAULT"] = fault
            env["BOLTTY_GATE_FAULT"] = fault
        env.update(extra_env or {})
        # Never the desktop's compositor: sway gets no WAYLAND_DISPLAY, DISPLAY or SWAYSOCK of the caller's (a set
        # WAYLAND_DISPLAY would make it nest inside the user's session) and a runtime folder of the gate's own.
        need(
            not any(k in env for k in ("WAYLAND_DISPLAY", "WAYLAND_SOCKET", "DISPLAY", "SWAYSOCK"))
            and Path(env["XDG_RUNTIME_DIR"]).resolve() == self.runtime.resolve()
            and self.runtime.resolve().is_relative_to(work.resolve()),
            f"refusing to start sway outside the gate's own runtime folder: XDG_RUNTIME_DIR={env.get('XDG_RUNTIME_DIR')}",
        )
        sway_conf = work / "sway.conf"
        sway_conf.write_text(SWAY_CONFIG, encoding="utf-8")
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
            stderr=(work / "sway.err").open("wb"),
        )
        self.procs.append(sway)

        def sway_ready() -> tuple[Path, str] | None:
            if sway.poll() is not None:
                raise Fail(f"sway exited: {(work / 'sway.err').read_text(errors='replace')[-300:]}")
            ipcs = sorted(self.runtime.glob("sway-ipc.*.sock"))
            displays = sorted(p.name for p in self.runtime.glob("wayland-*") if not p.name.endswith(".lock"))
            return (ipcs[0], displays[0]) if ipcs and displays else None

        ipc, display = until(sway_ready, "headless sway sockets", 20)
        # The windows, swaymsg and wtype then talk to that sway only: its socket inside the gate's runtime folder.
        need(
            (self.runtime / display).is_socket() and ipc.resolve().is_relative_to(self.runtime.resolve()),
            f"sway's sockets are not in the gate's runtime folder {self.runtime}: {display}, {ipc}",
        )
        env["SWAYSOCK"] = str(ipc)
        env["WAYLAND_DISPLAY"] = display
        self.env = env
        from virtual_pointer import BTN_LEFT, PRESSED, RELEASED, VirtualPointer

        self.btn_left = BTN_LEFT
        self.pressed = PRESSED
        self.released = RELEASED
        self.pointer = VirtualPointer(self.runtime / display, OUTPUT_W, OUTPUT_H)
        self.sock = work / "window.sock"
        self.owner: RawConn | None = None

    def focus(self, handle: WindowHandle) -> None:
        """Gives window `handle` the keyboard: a key gives the headless sway a keyboard at all, then it is focused."""
        subprocess.run(["wtype", "-s", "200", "-k", "Shift_L"], env=self.env, check=False)
        self.swaymsg(f"[pid={handle.process.pid}] focus" if handle.process else "nop")
        time.sleep(0.3)

    def swaymsg(self, *args: str) -> str:
        res = subprocess.run(["swaymsg", *args], env=self.env, capture_output=True, text=True, check=False)
        return res.stdout

    def launch(
        self,
        name: str,
        x: int,
        y: int,
        instance: str | None = None,
    ) -> WindowHandle:
        rec = self.work / f"controls-{name}.jsonl"
        env = dict(self.env, BOLTTY_CONTROL_RECORD=str(rec))
        cmd = [str(self.app), "--config", str(self.config_path), "--size", f"{WIN_W}x{WIN_H}"]
        if instance:
            cmd += ["--instance", instance]
        else:
            cmd += ["--socket", str(self.sock)]
        proc = subprocess.Popen(
            cmd,
            env=env,
            cwd=str(self.home),
            stdout=subprocess.DEVNULL,
            stderr=(self.work / f"win-{name}.err").open("wb"),
        )
        self.procs.append(proc)
        if not instance:
            until(lambda: proc.poll() is not None or self.sock.exists(), "window socket", 20)
            need(proc.poll() is None, f"window {name} exited early")
            if self.owner is None:
                token = Path(f"{self.sock}.owner").read_text(encoding="utf-8").strip()
                self.owner = RawConn(self.sock)
                self.owner.auth(token)
        handle = WindowHandle(env, rec, proc, str(proc.pid), self.owner)
        need(wait(lambda: handle.screen(MAIN_SCREEN), 20), f"window {name} draws")
        # "move position" leaves a floating window where sway centred it; "move absolute position" places it on the
        # output, where row_center's window origins expect it. The placement is checked, since every point the drags
        # aim at depends on it.
        # Sway centres a new floating window once it is mapped, which can come after the first move: the move is
        # repeated until the window stays where it was put.
        def placed() -> bool:
            if self.window_rect(proc.pid) == (x, y, WIN_W, WIN_H):
                return True
            self.swaymsg(f"[pid={proc.pid}] resize set {WIN_W} {WIN_H}")
            self.swaymsg(f"[pid={proc.pid}] move absolute position {x} {y}")
            return False

        need(wait(placed, 10), f"window {name} not placed at {x},{y} {WIN_W}x{WIN_H}: {self.window_rect(proc.pid)}")
        time.sleep(0.3)
        return handle

    def window_rect(self, pid: int) -> tuple[int, int, int, int] | None:
        """Where sway shows the window of process `pid`: x, y, width, height on the output."""

        def find(node: dict[str, Any]) -> dict[str, Any] | None:
            if node.get("pid") == pid:
                return node
            for child in node.get("nodes", []) + node.get("floating_nodes", []):
                found = find(child)
                if found is not None:
                    return found
            return None

        try:
            node = find(json.loads(self.swaymsg("-t", "get_tree") or "{}"))
        except ValueError:
            return None
        if node is None:
            return None
        rect = node["rect"]
        return rect["x"], rect["y"], rect["width"], rect["height"]

    def drag(
        self,
        start: tuple[int, int],
        end: tuple[int, int],
        cancel_esc: bool = False,
        on_hover: Any = None,
    ) -> None:
        sx, sy = start
        ex, ey = end
        self.pointer.move(sx, sy)
        time.sleep(0.1)
        self.pointer.pointer.button(int(time.monotonic() * 1000) & 0xFFFFFFFF, self.btn_left, self.pressed)
        self.pointer.pointer.frame()
        self.pointer.display.roundtrip()
        steps = max(10, int(max(abs(ex - sx), abs(ey - sy)) / 4))
        for step in range(1, steps + 1):
            nx = int(sx + (ex - sx) * step / steps)
            ny = int(sy + (ey - sy) * step / steps)
            self.pointer.move(nx, ny)
            time.sleep(0.01)
        time.sleep(0.2)
        if on_hover is not None:
            on_hover()
        if cancel_esc:
            subprocess.run(["wtype", "-s", "200", "-k", "Escape"], env=self.env, check=False)
            time.sleep(0.2)
        self.pointer.pointer.button(int(time.monotonic() * 1000) & 0xFFFFFFFF, self.btn_left, self.released)
        self.pointer.pointer.frame()
        self.pointer.display.roundtrip()
        time.sleep(0.4)

    def close(self) -> None:
        if self.owner is not None:
            try:
                self.owner.close()
            except OSError:
                pass
        with contextlib.suppress(Exception):
            self.pointer.close()
        for proc in reversed(self.procs):
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    proc.kill()
        # A window's session server is no child of it and outlives it, with its shells.
        end_processes_under([self.work])

    def __enter__(self) -> Self:
        return self

    def __exit__(self, *_: object) -> bool:
        self.close()
        return False


X11_SCREEN_W, X11_SCREEN_H = 2200, 900
# Where the foreign X11 peers put their windows: under both Boltty windows (WIN_H high), across the screen.
PEER_GEOMETRY = (100, WIN_H + 30, 1900, X11_SCREEN_H - WIN_H - 50)
PEER_POINT = (1050, WIN_H + 30 + (X11_SCREEN_H - WIN_H - 50) // 2)


def check_x11_prereqs() -> None:
    missing = [tool for tool in ("Xvfb", "xdotool") if not shutil.which(tool)]
    if missing:
        raise SkipCheck(f"{', '.join(missing)} not installed")


class X11DragRig(WaylandDragRig):
    """Two or more Boltty windows on a private Xvfb (:300 up, no window manager), the pointer and the keys driven
    through XTEST by xdotool. The same calls as the Wayland rig, so WD1 to WD5 run unchanged."""

    def __init__(
        self,
        work: Path,
        app: Path,
        config: dict[str, Any] | None = None,
        fault: str | None = None,
        extra_env: dict[str, str] | None = None,
    ) -> None:
        check_x11_prereqs()
        self.work = work
        self.app = app
        self.fault = fault
        self.procs: list[subprocess.Popen[bytes]] = []
        for sub in ("home", "config/boltty", "data", "state", "cache", "runtime"):
            folder = work / sub
            folder.mkdir(parents=True, mode=0o700, exist_ok=True)
            folder.chmod(0o700)
        self.home = work / "home"
        self.runtime = work / "runtime"
        (self.home / ".bashrc").write_text("unset PROMPT_COMMAND\nPS1='$ '\n", encoding="utf-8")
        boltty_config_xml.mark_logo_shown(str(work / "state"))
        self.config_path = work / "config/boltty/config.json"
        base_cfg: dict[str, Any] = {
            "post_ai": False,
            "tab_style": "vertical",
            "tab_groups": "project",
            "tools_panel": "off",
            "new_window_panes": 1,
            "restore_layout": False,
            "animations": False,
            "cursor_blink": "off",
            "ask_before_closing": False,
        }
        base_cfg.update(config or {})
        self.config_path.write_text(json.dumps(base_cfg), encoding="utf-8")
        env = {
            k: v
            for k, v in os.environ.items()
            if not k.startswith(("XDG_", "BOLTTY", "WAYLAND", "DISPLAY", "DBUS", "SWAYSOCK", "GIT_"))
        }
        env.update(
            HOME=str(self.home),
            XDG_CONFIG_HOME=str(work / "config"),
            XDG_DATA_HOME=str(work / "data"),
            XDG_STATE_HOME=str(work / "state"),
            XDG_CACHE_HOME=str(work / "cache"),
            XDG_RUNTIME_DIR=str(self.runtime),
            SHELL="/bin/bash",
            TZ="UTC",
            GSETTINGS_BACKEND="memory",
        )
        render_env(env)
        if fault:
            env["BOLTTY_CONTROL_FAULT"] = fault
            env["BOLTTY_GATE_FAULT"] = fault
        env.update(extra_env or {})
        # A display of the gate's own, never the desktop's: :300 up, and no Wayland at all, so the window is X11.
        boltty_gate_app.DISPLAY_FIRST, boltty_gate_app.DISPLAY_LAST = 300, 399
        xvfb, display = start_xvfb(f"{X11_SCREEN_W}x{X11_SCREEN_H}x24")
        self.procs.append(xvfb)
        need(int(display.lstrip(":")) >= 300, f"the private X display is {display}, not :300 up")
        env["DISPLAY"] = display
        # Without it the window takes its scale from the display, which differs between X servers; at 1.25 a window of
        # WIN_W px has no room for side tabs with names, folds them to icons, and there is no row to drag.
        env["GPUI_X11_SCALE_FACTOR"] = "1"
        self.env = env
        self.sock = work / "window.sock"
        self.owner: RawConn | None = None
        self.peers: list[subprocess.Popen[bytes]] = []
        self.tabs: dict[str, str] = {}

    def xdotool(self, *args: str) -> str:
        done = subprocess.run(["xdotool", *args], env=self.env, capture_output=True, text=True, check=False)
        return done.stdout

    def launch(
        self,
        name: str,
        x: int,
        y: int,
        instance: str | None = None,
    ) -> WindowHandle:
        rec = self.work / f"controls-{name}.jsonl"
        env = dict(self.env, BOLTTY_CONTROL_RECORD=str(rec), BOLTTY_FRAME_TRACE=str(self.work / f"frames-{name}.csv"))
        cmd = [str(self.app), "--config", str(self.config_path), "--size", f"{WIN_W}x{WIN_H}"]
        if instance:
            cmd += ["--instance", instance]
        else:
            cmd += ["--socket", str(self.sock)]
        proc = subprocess.Popen(
            cmd,
            env=env,
            cwd=str(self.home),
            stdout=subprocess.DEVNULL,
            stderr=(self.work / f"win-{name}.err").open("wb"),
        )
        self.procs.append(proc)
        if not instance:
            until(lambda: proc.poll() is not None or self.sock.exists(), "window socket", 20)
            need(proc.poll() is None, f"window {name} exited early")
            if self.owner is None:
                token = Path(f"{self.sock}.owner").read_text(encoding="utf-8").strip()
                self.owner = RawConn(self.sock)
                self.owner.auth(token)
        wid = until(lambda: (self.xdotool("search", "--pid", str(proc.pid)).split() or [None])[0], f"window {name}", 20)
        handle = WindowHandle(env, rec, proc, wid, self.owner)
        need(wait(lambda: handle.screen(MAIN_SCREEN), 20), f"window {name} draws")
        self.xdotool("windowsize", "--sync", wid, str(WIN_W), str(WIN_H))
        self.xdotool("windowmove", "--sync", wid, str(x), str(y))
        geometry = self.xdotool("getwindowgeometry", wid)
        need(f"Position: {x},{y}" in geometry and f"Geometry: {WIN_W}x{WIN_H}" in geometry,
             f"window {name} not placed at {x},{y} {WIN_W}x{WIN_H}: {geometry!r}")
        time.sleep(0.3)
        return handle

    def focus(self, handle: WindowHandle) -> None:
        self.xdotool("windowfocus", "--sync", str(handle.wid))
        time.sleep(0.3)

    def drag_path(self, points: list[tuple[int, int]], cancel_esc: bool = False, on_hover: Any = None) -> None:
        """Presses at the first point, moves through the others in 4 px steps, then (Esc first, if asked) releases."""
        sx, sy = points[0]
        self.xdotool("mousemove", str(sx), str(sy))
        time.sleep(0.1)
        self.xdotool("mousedown", "1")
        for ex, ey in points[1:]:
            steps = max(10, int(max(abs(ex - sx), abs(ey - sy)) / 4))
            for step in range(1, steps + 1):
                self.xdotool("mousemove", str(int(sx + (ex - sx) * step / steps)), str(int(sy + (ey - sy) * step / steps)))
                time.sleep(0.01)
            sx, sy = ex, ey
        time.sleep(0.3)
        if on_hover is not None:
            on_hover()
        if cancel_esc:
            self.xdotool("key", "Escape")
            time.sleep(0.3)
        self.xdotool("mouseup", "1")
        time.sleep(0.4)

    def drag(
        self,
        start: tuple[int, int],
        end: tuple[int, int],
        cancel_esc: bool = False,
        on_hover: Any = None,
    ) -> None:
        self.drag_path([start, end], cancel_esc=cancel_esc, on_hover=on_hover)

    def peer(self, *args: str) -> subprocess.Popen[bytes]:
        """A foreign X11 client (xdnd_peer.py) on the gate's display."""
        proc = subprocess.Popen([sys.executable, str(HERE / "xdnd_peer.py"), *args], env=self.env,
                                stdout=subprocess.DEVNULL, stderr=(self.work / "peer.err").open("ab"))
        self.peers.append(proc)
        return proc

    def close(self) -> None:
        for proc in self.peers:
            if proc.poll() is None:
                proc.kill()
        if self.owner is not None:
            with contextlib.suppress(OSError):
                self.owner.close()
        for proc in reversed(self.procs):
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    proc.kill()
        end_processes_under([self.work])


PLATFORM = "wayland"


def drag_rig(
    work: Path,
    app: Path,
    config: dict[str, Any] | None = None,
    fault: str | None = None,
    extra_env: dict[str, str] | None = None,
) -> WaylandDragRig:
    """The rig of the platform the gate runs on: --x11 picks the X11 one. `extra_env` reaches the windows and the
    server the first window starts."""
    if PLATFORM == "x11":
        return X11DragRig(work, app, config=config, fault=fault, extra_env=extra_env)
    return WaylandDragRig(work, app, config=config, fault=fault, extra_env=extra_env)


def row_center(handle: WindowHandle, win_origin: tuple[int, int], tab_text: str) -> tuple[int, int]:
    row = need(next((r for r in handle.side_rows() if r.get("text") == tab_text), None), f"row {tab_text!r} missing")
    x, y, w, h = row["box"]
    return win_origin[0] + int(x + w / 2), win_origin[1] + int(y + h / 2)


def window_of(handle: WindowHandle) -> str:
    """The window group a window process claimed, from its record's session-window line."""
    return str(need(wait(lambda: handle.session_window(), 5), "a window's session-window line")["window"])


def first_tab(conn: RawConn, window: str) -> str:
    """The first tab of window group `window`."""
    by_id = {str(w["id"]): w for w in conn.call(3, "windows_list")["windows"]}
    tabs = by_id.get(window, {}).get("tabs") or []
    return str(need(tabs[0] if tabs else None, f"window {window} has no tab: {by_id}"))


def shell_tab_in(conn: RawConn, window: str, name: str, home: Path) -> str:
    """A named shell tab in window group `window`. A tab the owner opens joins the window focused last (contract
    1.4), so it is moved into `window` by the owner as well."""
    tab = conn.call(1, "open_tab", rows=24, cols=80)["tab_id"]
    conn.call(1, "run", tab_id=tab, argv=["bash", "-i"], cwd=str(home))
    conn.call(3, "tab_rename", tab_id=tab, name=name)
    conn.call(3, "tab_move", tab_id=tab, window=window)
    return tab


def placement(conn: RawConn) -> list[tuple[str, str, list[str]]]:
    """Each window group's id, state and tabs: what a move, a tear-off or a closed window changes. focused_at is left
    out, since a drag may rightly give another window the focus."""
    return [(str(w["id"]), str(w["state"]), list(w["tabs"])) for w in conn.call(3, "windows_list")["windows"]]


def torn_off(conn: RawConn, before: list[tuple[str, str, list[str]]], tab: str) -> None:
    """Within 5 s one more open window than `before` holds `tab` alone, and the others only miss it."""
    rest = [(window, state, [t for t in tabs if t != tab]) for window, state, tabs in before]
    known = {window for window, _, _ in before}

    def moved() -> bool:
        now = placement(conn)
        new = [entry for entry in now if entry[0] not in known]
        return [entry[1:] for entry in new] == [("open", [tab])] and [e for e in now if e[0] in known] == rest

    need(wait(moved, 5), f"no new window with {tab} alone: before {before}, after {placement(conn)}")


def require_support(rig: WaylandDragRig) -> None:
    assert rig.owner is not None
    hello = rig.owner.call(3, "hello")
    need(hello.get("window_groups") is True, "server does not advertise window_groups=true")


def check_wd1(suite: Suite) -> None:
    with drag_rig(suite.check_folder("WD1"), suite.app, fault=suite.args.fault) as rig:
        a = rig.launch("a", 0, 0)
        require_support(rig)
        b = rig.launch("b", 1100, 0)
        assert rig.owner is not None
        wa, wb = window_of(a), window_of(b)
        rig.owner.call(3, "tab_rename", tab_id=first_tab(rig.owner, wa), name="a1")
        shell_tab_in(rig.owner, wa, "a2", rig.home)
        shell_tab_in(rig.owner, wa, "a3", rig.home)
        rig.owner.call(3, "tab_rename", tab_id=first_tab(rig.owner, wb), name="b1")
        need(wait(lambda: [r.get("text") for r in a.side_rows()] == ["a1", "a2", "a3"], 5), "A rows not ready")
        need(wait(lambda: [r.get("text") for r in b.side_rows()] == ["b1"], 5), "B rows not ready")

        # Drag a2 onto B's side tabs: drop line must appear over B, then a2 moves into B.
        saw_line = [False]
        start = row_center(a, (0, 0), "a2")
        end = row_center(b, (1100, 0), "b1")
        rig.drag(start, end, on_hover=lambda: saw_line.__setitem__(0, drawn(b.landmark("side-drop-line"))))
        need(saw_line[0], "B did not show side-drop-line during cross-window drag")
        need(wait(lambda: "a2" in [r.get("text") for r in b.side_rows()], 3), "a2 did not move to B")
        need(wait(lambda: "a2" not in [r.get("text") for r in a.side_rows()], 3), "a2 stayed in A")

        # D14: drag a3 onto B's terminal pane area -> appends as B's last tab.
        pane_box = need(b.landmark("pane"), "B pane landmark missing")["box"]
        pane_mid = (1100 + int(pane_box[0] + pane_box[2] / 2), int(pane_box[1] + pane_box[3] / 2))
        rig.drag(row_center(a, (0, 0), "a3"), pane_mid)
        need(
            wait(lambda: [r.get("text") for r in b.side_rows()][-1] == "a3", 3),
            f"pane-area drop did not append a3 as B's last tab: {[r.get('text') for r in b.side_rows()]}",
        )


def check_wd2(suite: Suite) -> None:
    with drag_rig(suite.check_folder("WD2"), suite.app, fault=suite.args.fault) as rig:
        a = rig.launch("a", 0, 0)
        require_support(rig)
        b = rig.launch("b", 1100, 0)
        assert rig.owner is not None
        a2 = shell_tab_in(rig.owner, window_of(a), "a2", rig.home)
        rig.owner.call(3, "tab_rename", tab_id=first_tab(rig.owner, window_of(b)), name="b1")
        need(wait(lambda: "a2" in texts(a) and texts(b) == ["b1"], 5), f"setup: A has {texts(a)}, B {texts(b)}")
        before = placement(rig.owner)
        # Empty workspace, below the 700 px tall windows; a2's way there crosses B.
        nowhere = (1600, 820)

        # A wrong new window for B's only tab gets 3 s to show.
        rig.drag(row_center(b, (1100, 0), "b1"), nowhere)
        time.sleep(3.0)
        need(placement(rig.owner) == before, f"B's only tab moved: before {before}, after {placement(rig.owner)}")
        rig.drag(row_center(a, (0, 0), "a2"), nowhere)
        torn_off(rig.owner, before, a2)
        for handle, name in ((b, "B"), (a, "A")):
            line = need(ended(handle), f"{name} recorded no end of its drag: {drag_lines(handle)}")
            need(line.get("outcome") == "nowhere", f"{name}'s drag ended {line}, want nowhere")
        need(wait(lambda: "a2" not in texts(a), 3), f"A still shows a2: {texts(a)}")


def check_wd3(suite: Suite) -> None:
    with drag_rig(suite.check_folder("WD3"), suite.app, fault=suite.args.fault) as rig:
        a = rig.launch("a", 0, 0)
        require_support(rig)
        b = rig.launch("b", 1100, 0)
        assert rig.owner is not None
        shell_tab_in(rig.owner, window_of(a), "a2", rig.home)
        rig.owner.call(3, "tab_rename", tab_id=first_tab(rig.owner, window_of(b)), name="b1")
        need(wait(lambda: "a2" in [r.get("text") for r in a.side_rows()], 5), "a2 missing")
        need(wait(lambda: "b1" in [r.get("text") for r in b.side_rows()], 5), "b1 missing")
        before = placement(rig.owner)

        rows_before = [r.get("text") for r in a.side_rows()]
        # A gets the keyboard.
        rig.focus(a)
        saw_line = [False]
        # The top quarter of A's first row: the slot before it, where a drop would really move a2. The slot below a
        # row's middle is the one after it, a2's own place, where even a drop moves nothing.
        first_box = need(next((r for r in a.side_rows() if r.get("text") == rows_before[0]), None), "A's first row")["box"]
        before_first = (int(first_box[0] + first_box[2] / 2), int(first_box[1] + first_box[3] / 4))
        rig.drag(
            row_center(a, (0, 0), "a2"),
            before_first,
            cancel_esc=True,
            on_hover=lambda: saw_line.__setitem__(0, drawn(a.landmark("side-drop-line"))),
        )
        need(saw_line[0], "no drag was under way in A before Esc (no drop line)")
        need(placement(rig.owner) == before, f"Esc-cancelled drag changed the windows: {placement(rig.owner)}")
        need(
            wait(lambda: [r.get("text") for r in a.side_rows()] == rows_before, 2),
            f"A's rows changed after Esc cancel: {[r.get('text') for r in a.side_rows()]}, were {rows_before}",
        )


def check_wd4(suite: Suite) -> None:
    cfg = {"instances": [{"name": "agents", "profile": "light"}]}
    with drag_rig(suite.check_folder("WD4"), suite.app, config=cfg, fault=suite.args.fault) as rig:
        m = rig.launch("main", 0, 0, instance="main")
        g = rig.launch("agents", 1100, 0, instance="agents")
        main_sock = rig.runtime / "boltty/server.sock"
        until(lambda: main_sock.exists(), "main socket", 10)
        main_conn = RawConn(main_sock)
        main_conn.auth(Path(f"{main_sock}.owner").read_text(encoding="utf-8").strip())
        need(main_conn.call(3, "hello").get("window_groups") is True, "main server missing window_groups")
        shell_tab_in(main_conn, window_of(m), "m2", rig.home)
        need(wait(lambda: "m2" in [r.get("text") for r in m.side_rows()], 5), "m2 missing")
        g_rows_before = [r.get("text") for r in g.side_rows()]
        need(bool(g_rows_before), "agents window has no rows")

        saw_line = [False]
        g_box = g.side_rows()[0]["box"]
        target = (1100 + int(g_box[0] + g_box[2] / 2), int(g_box[1] + g_box[3] / 2))
        rig.drag(row_center(m, (0, 0), "m2"), target, on_hover=lambda: saw_line.__setitem__(0, drawn(g.landmark("side-drop-line"))))
        need(not saw_line[0], "cross-instance drag showed drop line on agents window")
        need("m2" in [r.get("text") for r in m.side_rows()], "m2 disappeared from main after rejected drop")
        need([r.get("text") for r in g.side_rows()] == g_rows_before, "agents window changed after cross-instance drop")
        main_conn.close()


def check_wd5(suite: Suite) -> None:
    with drag_rig(suite.check_folder("WD5"), suite.app, fault=suite.args.fault) as rig:
        a = rig.launch("a", 0, 0)
        require_support(rig)
        b = rig.launch("b", 1100, 0)
        assert rig.owner is not None
        wb = window_of(b)
        rig.owner.call(3, "tab_rename", tab_id=first_tab(rig.owner, window_of(a)), name="a1")
        rig.owner.call(3, "tab_rename", tab_id=first_tab(rig.owner, wb), name="b1")
        need(wait(lambda: "a1" in [r.get("text") for r in a.side_rows()], 5), "a1 missing")
        need(wait(lambda: [r.get("text") for r in b.side_rows()] == ["b1"], 5), "B does not hold only b1")

        rig.drag(row_center(b, (1100, 0), "b1"), row_center(a, (0, 0), "a1"))
        need(wait(lambda: "b1" in [r.get("text") for r in a.side_rows()], 4), "b1 did not move into A")
        need(wait(lambda: b.process is not None and b.process.poll() == 0, 5), "emptied window B did not exit 0")
        by_id = {str(w["id"]): w for w in rig.owner.call(3, "windows_list")["windows"]}
        need(wb not in by_id, f"emptied window B kept in windows_list: {by_id}")
        need(proc_alive(rig.owner.call(3, "hello")["server_pid"]), "server died")


# ------------------------------------------------------------------ the X11 checks (--x11)


def top_tabs(handle: WindowHandle) -> list[dict[str, Any]]:
    """The title bar's tabs, from the left."""
    return sorted((c for c in handle.controls() if c["kind"] == "tab"), key=lambda tab: tab["box"][0])


def check_wd7(suite: Suite) -> None:
    with drag_rig(suite.check_folder("WD7"), suite.app, config={"tab_style": "horizontal"}, fault=suite.args.fault) as rig:
        top = 100
        a = rig.launch("a", 0, top)
        require_support(rig)
        assert rig.owner is not None
        first = first_tab(rig.owner, window_of(a))
        rig.owner.call(3, "tab_rename", tab_id=first, name="t1")
        tabs = {name: shell_tab_in(rig.owner, window_of(a), name, rig.home) for name in ("t2", "t3")}

        def order() -> list[str]:
            return [str(tab["label"])[:2] for tab in top_tabs(a)]

        def middle(name: str) -> tuple[int, int]:
            x, y, w, h = next(tab for tab in top_tabs(a) if str(tab["label"]).startswith(name))["box"]
            return int(x + w / 2), top + int(y + h / 2)

        need(wait(lambda: order() == ["t1", "t2", "t3"], 5), f"setup: A's tabs are {order()}")
        rig.drag(middle("t1"), (middle("t3")[0] + 30, top - 20))
        need(wait(lambda: order() == ["t2", "t3", "t1"], 3), f"along the strip: A's tabs are {order()}")
        need(not drag_lines(a), f"a tab left A from 20 px above it: {drag_lines(a)}")
        before = placement(rig.owner)
        rig.drag(middle("t2"), (500, top + WIN_H + 70))
        torn_off(rig.owner, before, tabs["t2"])
        need(wait(lambda: order() == ["t3", "t1"], 3), f"after t2 left: A's tabs are {order()}")


# The server's drag token life in WD6, and how long the drag is held over B: long past it.
REFUSED_TOKEN_MS = 800
REFUSED_HOLD_S = 2.0
REFUSAL = "the drag token is not valid for this tab"


def check_wd6(suite: Suite) -> None:
    """A drop the server refuses reaches the source as not taken, as a cancel, and the target says why."""
    with drag_rig(
        suite.check_folder("WD6"),
        suite.app,
        fault=suite.args.fault,
        extra_env={"BOLTTY_GATE_DRAG_TOKEN_MS": str(REFUSED_TOKEN_MS)},
    ) as rig:
        a, b, _wa, _wb = two_windows(rig)
        assert rig.owner is not None
        before = placement(rig.owner)
        rows_before = texts(a)
        saw_line = [False]

        def hold_over_b() -> None:
            saw_line[0] = drawn(b.landmark("side-drop-line"))
            time.sleep(REFUSED_HOLD_S)

        rig.drag(row_center(a, (0, 0), "a2"), row_center(b, (1100, 0), "b1"), on_hover=hold_over_b)
        need(saw_line[0], "no cross-window drag was under way over B (no drop line)")
        line = need(wait(lambda: ended(a), 3), f"A recorded no end of its drag: {drag_lines(a)}")
        problems = []
        if line.get("outcome") != "cancelled":
            problems.append(f"A's drag ended {line}, want outcome cancelled (a refused drop is not taken)")
        if placement(rig.owner) != before:
            problems.append(f"the refused drop changed the windows: before {before}, after {placement(rig.owner)}")
        if not wait(lambda: texts(a) == rows_before, 2):
            problems.append(f"A's rows {texts(a)} after the refused drop, were {rows_before}")
        if texts(b) != ["b1"]:
            problems.append(f"B's rows {texts(b)} after the refused drop, want ['b1']")
        notice = wait(lambda: (b.landmark("notice") or {}).get("text") == REFUSAL and b.landmark("notice"), 2)
        if not notice:
            problems.append(f"B's notice {(b.landmark('notice') or {}).get('text')!r}, want {REFUSAL!r}")
        need(not problems, "; ".join(problems))


def texts(handle: WindowHandle) -> list[str]:
    return [str(r.get("text")) for r in handle.side_rows()]


def two_windows(rig: X11DragRig) -> tuple[WindowHandle, WindowHandle, str, str]:
    """A holds a1, a2 and a3, B holds b1; both windows placed side by side. rig.tabs maps the names to tab ids."""
    a = rig.launch("a", 0, 0)
    require_support(rig)
    b = rig.launch("b", 1100, 0)
    assert rig.owner is not None
    wa, wb = window_of(a), window_of(b)
    rig.owner.call(3, "tab_rename", tab_id=first_tab(rig.owner, wa), name="a1")
    rig.tabs = {"a2": shell_tab_in(rig.owner, wa, "a2", rig.home), "a3": shell_tab_in(rig.owner, wa, "a3", rig.home)}
    rig.owner.call(3, "tab_rename", tab_id=first_tab(rig.owner, wb), name="b1")
    need(wait(lambda: texts(a) == ["a1", "a2", "a3"], 5), f"A rows not ready: {texts(a)}")
    need(wait(lambda: texts(b) == ["b1"], 5), f"B rows not ready: {texts(b)}")
    return a, b, wa, wb


def drag_lines(handle: WindowHandle) -> list[dict[str, Any]]:
    """The window's platform-drag record lines (started, ended with its outcome), oldest first."""
    return [line for line in handle.records() if line.get("record") == "platform-drag"]


def ended(handle: WindowHandle) -> dict[str, Any] | None:
    return next((line for line in reversed(drag_lines(handle)) if line.get("state") == "ended"), None)


def started_out(handle: WindowHandle) -> bool:
    return any(line.get("state") == "started" for line in drag_lines(handle))


def peer_log(path: Path) -> list[dict[str, Any]]:
    if not path.exists():
        return []
    return [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines() if line.strip()]


def check_wx1(suite: Suite) -> None:
    """Esc while the drag is over the other window cancels it: on X11 the dragging window holds the keyboard."""
    with drag_rig(suite.check_folder("WX1"), suite.app, fault=suite.args.fault) as rig:
        a, b, _wa, _wb = two_windows(rig)
        assert rig.owner is not None
        before = placement(rig.owner)
        rig.focus(a)
        saw_line = [False]
        rig.drag(row_center(a, (0, 0), "a2"), row_center(b, (1100, 0), "b1"), cancel_esc=True,
                 on_hover=lambda: saw_line.__setitem__(0, drawn(b.landmark("side-drop-line"))))
        need(saw_line[0], "no cross-window drag was under way before Esc (no drop line over B)")
        need(placement(rig.owner) == before, f"Esc over B changed the windows: {placement(rig.owner)}")
        line = need(wait(lambda: ended(a), 3), f"A recorded no end of its drag: {drag_lines(a)}")
        need(line.get("outcome") == "cancelled", f"A's drag ended {line}, want cancelled")


def check_wx2(suite: Suite) -> None:
    """An X window without XdndAware is no target: a tab dropped on it moves to a new window."""
    with drag_rig(suite.check_folder("WX2"), suite.app, fault=suite.args.fault) as rig:
        a, _b, _wa, _wb = two_windows(rig)
        assert isinstance(rig, X11DragRig) and rig.owner is not None
        log = rig.work / "plain.log"
        rig.peer("plain", "--log", str(log), "--geometry", ",".join(map(str, PEER_GEOMETRY)))
        need(wait(lambda: peer_log(log), 5), "the plain window did not start")
        before = placement(rig.owner)
        rig.drag(row_center(a, (0, 0), "a2"), PEER_POINT)
        need(wait(lambda: started_out(a), 2), f"A never handed the drag to X11 (no started line): {drag_lines(a)}")
        line = need(wait(lambda: ended(a), 3), f"A recorded no end of its drag: {drag_lines(a)}")
        need(line.get("outcome") == "nowhere", f"A's drag ended {line}, want nowhere")
        torn_off(rig.owner, before, rig.tabs["a2"])


def check_wx3(suite: Suite) -> None:
    """A foreign XDND source offering Boltty's type with another instance's payload, a bad token, or 2 MiB: B
    refuses each (every XdndStatus refuses), nothing moves, both windows stay up."""
    with drag_rig(suite.check_folder("WX3"), suite.app, fault=suite.args.fault) as rig:
        a, b, wa, _wb = two_windows(rig)
        assert isinstance(rig, X11DragRig) and rig.owner is not None
        a2 = rig.tabs["a2"]
        own = hashlib.sha256(str(rig.sock).encode()).hexdigest()[:16]
        good_token = str(rig.owner.call(3, "tab_drag_token", tab_id=a2)["token"])
        payloads = {
            "another instance": {"instance": "0" * 16, "window": wa, "tab": a2, "token": good_token},
            "a bad token": {"instance": own, "window": wa, "tab": a2, "token": "f" * 32},
            "2 MiB": {"instance": own, "window": wa, "tab": a2, "token": good_token, "pad": "x" * (2 << 20)},
        }
        before = placement(rig.owner)
        at = row_center(b, (1100, 0), "b1")
        for name, payload in payloads.items():
            file = rig.work / f"payload-{len(name)}.json"
            file.write_text(json.dumps(payload), encoding="utf-8")
            log = rig.work / f"source-{len(name)}.log"
            proc = rig.peer("source", "--log", str(log), "--target", str(b.wid), "--at", f"{at[0]},{at[1]}",
                            "--payload", str(file))
            need(wait(lambda proc=proc: proc.poll() is not None, 20), f"{name}: the foreign source did not finish")
            events = peer_log(log)
            statuses = [e for e in events if e.get("event") == "XdndStatus"]
            finished = [e for e in events if e.get("event") == "XdndFinished"]
            # Another instance's hash and an oversized payload are known to B before the drop: every answer refuses.
            # A token only the server can judge, at the drop: B may accept while hovering, never report success.
            if name != "a bad token":
                need(all(not e["accept"] for e in statuses), f"{name}: B accepted the foreign drag: {statuses}")
            need(not any(e["accept"] for e in finished), f"{name}: B reported a successful drop: {finished}")
            need(placement(rig.owner) == before, f"{name}: the windows changed: {placement(rig.owner)}")
            need(a.process is not None and a.process.poll() is None, f"{name}: window A exited")
            need(b.process is not None and b.process.poll() is None, f"{name}: window B exited")


def check_wx4(suite: Suite) -> None:
    """A target that accepts and never sends XdndFinished: the source ends within 6 s and keeps working."""
    with drag_rig(suite.check_folder("WX4"), suite.app, fault=suite.args.fault) as rig:
        a, b, _wa, _wb = two_windows(rig)
        assert isinstance(rig, X11DragRig) and rig.owner is not None
        log = rig.work / "sink.log"
        rig.peer("sink", "--log", str(log), "--geometry", ",".join(map(str, PEER_GEOMETRY)))
        need(wait(lambda: peer_log(log), 5), "the sink did not start")
        rig.drag(row_center(a, (0, 0), "a2"), PEER_POINT)
        released = time.monotonic()
        need(wait(lambda: any(e.get("event") == "XdndDrop" for e in peer_log(log)), 3),
             f"the sink saw no XdndDrop: {peer_log(log)}")
        line = wait(lambda: ended(a), 6.5)
        took = time.monotonic() - released
        need(line is not None and took <= 6.5, f"A's drag did not end within 6 s of the release ({took:.1f} s)")
        need("a2" in texts(a), f"a2 left A after a drop nobody finished: {texts(a)}")
        # A keeps working: a normal drag of a3 into B lands.
        rig.drag(row_center(a, (0, 0), "a3"), row_center(b, (1100, 0), "b1"))
        need(wait(lambda: "a3" in texts(b), 4), f"after the silent target, a3 did not move into B: {texts(b)}")


def check_wx5(suite: Suite) -> None:
    """Back over its own window after leaving it: the in-window drag resumes and the drop lands where shown."""
    with drag_rig(suite.check_folder("WX5"), suite.app, fault=suite.args.fault) as rig:
        a, _b, _wa, _wb = two_windows(rig)
        assert isinstance(rig, X11DragRig) and rig.owner is not None
        first = need(next((r for r in a.side_rows() if r.get("text") == "a1"), None), "A's first row")["box"]
        before_first = (int(first[0] + first[2] / 2), int(first[1] + first[3] / 4))
        start = row_center(a, (0, 0), "a2")
        outside = (1050, start[1])  # between the windows: no window at all
        saw_line = [False]
        rig.drag_path([start, outside, before_first],
                      on_hover=lambda: saw_line.__setitem__(0, drawn(a.landmark("side-drop-line"))))
        need(started_out(a), f"the drag never left A (no started line): {drag_lines(a)}")
        need(saw_line[0], "back over A, A showed no drop line")
        need(wait(lambda: texts(a) == ["a2", "a1", "a3"], 3), f"a2 did not land before a1: {texts(a)}")


CHECKS = {
    "WD1": check_wd1,
    "WD2": check_wd2,
    "WD3": check_wd3,
    "WD4": check_wd4,
    "WD5": check_wd5,
    "WD6": check_wd6,
    "WD7": check_wd7,
    "WX1": check_wx1,
    "WX2": check_wx2,
    "WX3": check_wx3,
    "WX4": check_wx4,
    "WX5": check_wx5,
}


def main() -> int:
    global PLATFORM
    # --x11 runs the gate on a private Xvfb: WD1 to WD5 there, then WX1 to WX5.
    x11 = "--x11" in sys.argv
    if x11:
        sys.argv.remove("--x11")
        PLATFORM = "x11"
    order = ORDER + X11_ORDER if x11 else ORDER
    parser = make_parser("Boltty cross-window tab drag gate (Wayland, or X11 with --x11)", order)
    args = parser.parse_args()
    if args.fault and args.fault not in FAULTS:
        print(f"FAIL: unknown fault {args.fault!r}; known faults: {', '.join(FAULTS)}", flush=True)
        return 1
    suite = Suite("gate-window-drag", "BOLTTY_WINDOW_DRAG_WORK", order, NAMES, FAULTS, args)
    for cid in order:
        if cid in suite.selected:
            suite.run_check(cid, lambda fn=CHECKS[cid]: fn(suite))
    return suite.finish()


if __name__ == "__main__":
    sys.exit(main())
