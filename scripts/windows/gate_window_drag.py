#!/usr/bin/env python3
"""Cross-window Wayland tab drag gate for Boltty.

Usage: gate_window_drag.py [--app PATH] [--server PATH] [--cli PATH]
                           [--fault NAME] [--only WD1,WD2,...] [--keep] [--manual-ok]

Runs two Boltty windows side by side inside a private headless sway compositor driven by a virtual
Wayland pointer (scripts/editor/virtual_pointer.py) and wtype. Prints SKIP (never PASS) when sway,
swaymsg, wtype, python-pywayland or wlr-protocols is not installed on the host.

Checks (expected values fixed before any implementation; each prints "PASS ID name", "FAIL ID name: why"
or "SKIP ID name: why"):

  WD1  drag-between        Drag split tab a2 from window A's side tabs across to window B's side tabs
                           (drop line shown over B) and release; separately drag a3 onto B's terminal pane
                           area: a2 lands at the hovered drop-line place in B and a3 appends as B's last tab,
                           both keeping pids, split ratio and scrollback, removed from A.
  WD2  drop-on-nothing     Drag a2 from A's side tabs out onto empty Wayland workspace and release: nothing
                           changes, as a cancel (Y318 A: Wayland cannot tell a drop on nothing from Esc, so
                           there is no tear-off by drag; Move tab to new window tears off): windows_list is
                           as before, a2 stays in A and no third window opens.
  WD3  drag-cancel         A holds the keyboard; drag a2 up over A's own first row (A's drop line shown), press
                           Esc before releasing: nothing moves, A's rows keep their order, windows are as
                           before. (Esc while the pointer is over another window cannot be tested here: a
                           wlroots drag keeps the keyboard for the whole drag and passes no key to a client.)
  WD4  cross-instance      Window M on instance main (m1, m2) and Window G on instance agents (g1) side by
                           side: drag m2 onto G's side tabs and release: no drop line on G, drop rejected
                           (MIME carries server instance and drag token), both servers unchanged.
  WD5  drag-last-tab       Window B holds only b1, Window A holds a1: drag b1 from B onto A's side tabs and
                           release: b1 moves into A (same pid), B exits 0 and is NOT kept as closed.

Planted faults (BOLTTY_CONTROL_FAULT, control-faults build):
  drag-drop-ignored WD1 WD5      drop-on-nothing-tears-off WD2 WD4  drag-cancel-still-moves WD3
  drag-accepts-other-instance WD4  drag-last-tab-keeps-closed WD5

Prints "<gate>: PASS" (exit 0) or "<gate>: FAIL ..." (exit 1) last.
"""

from __future__ import annotations

import contextlib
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
for _folder in (HERE, SCRIPTS, SCRIPTS / "window-chrome", SCRIPTS / "side-tabs", SCRIPTS / "editor"):
    if str(_folder) not in sys.path:
        sys.path.insert(0, str(_folder))

import boltty_config_xml
from boltty_gate_app import render_env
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

ORDER = ("WD1", "WD2", "WD3", "WD4", "WD5")

NAMES = {
    "WD1": "drag-between",
    "WD2": "drop-on-nothing",
    "WD3": "drag-cancel",
    "WD4": "cross-instance",
    "WD5": "drag-last-tab",
}

FAULTS: dict[str, tuple[str, ...]] = {
    # WD5 needs a drop into A to be taken as well.
    "drag-drop-ignored": ("WD1", "WD5"),
    # WD4's refused drop is a cancel at the source too, which the fault tears off.
    "drop-on-nothing-tears-off": ("WD2", "WD4"),
    "drag-cancel-still-moves": ("WD3",),
    "drag-accepts-other-instance": ("WD4",),
    "drag-last-tab-keeps-closed": ("WD5",),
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

    def __enter__(self) -> Self:
        return self

    def __exit__(self, *_: object) -> bool:
        self.close()
        return False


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


def require_support(rig: WaylandDragRig) -> None:
    assert rig.owner is not None
    hello = rig.owner.call(3, "hello")
    need(hello.get("window_groups") is True, "server does not advertise window_groups=true")


def check_wd1(suite: Suite) -> None:
    with WaylandDragRig(suite.check_folder("WD1"), suite.app, fault=suite.args.fault) as rig:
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
    with WaylandDragRig(suite.check_folder("WD2"), suite.app, fault=suite.args.fault) as rig:
        a = rig.launch("a", 0, 0)
        require_support(rig)
        rig.launch("b", 1100, 0)
        assert rig.owner is not None
        shell_tab_in(rig.owner, window_of(a), "a2", rig.home)
        need(wait(lambda: "a2" in [r.get("text") for r in a.side_rows()], 5), "a2 missing in A")
        before = placement(rig.owner)

        # Drop into empty workspace area at (500, 820) below both 700 px tall windows, then give a wrong tear-off
        # 3 s to show: nothing may change.
        rig.drag(row_center(a, (0, 0), "a2"), (500, 820))
        time.sleep(3.0)
        after = placement(rig.owner)
        need(after == before, f"a drop on nothing changed the windows: before {before}, after {after}")
        need("a2" in [r.get("text") for r in a.side_rows()], "a2 left A after a drop on nothing")


def check_wd3(suite: Suite) -> None:
    with WaylandDragRig(suite.check_folder("WD3"), suite.app, fault=suite.args.fault) as rig:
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
        # A gets the keyboard: a key gives the headless sway a keyboard at all, then A is focused.
        subprocess.run(["wtype", "-s", "200", "-k", "Shift_L"], env=rig.env, check=False)
        rig.swaymsg(f"[pid={a.process.pid}] focus" if a.process else "nop")
        time.sleep(0.3)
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
    with WaylandDragRig(suite.check_folder("WD4"), suite.app, config=cfg, fault=suite.args.fault) as rig:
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
    with WaylandDragRig(suite.check_folder("WD5"), suite.app, fault=suite.args.fault) as rig:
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


CHECKS = {
    "WD1": check_wd1,
    "WD2": check_wd2,
    "WD3": check_wd3,
    "WD4": check_wd4,
    "WD5": check_wd5,
}


def main() -> int:
    parser = make_parser("Boltty cross-window Wayland tab drag gate", ORDER)
    args = parser.parse_args()
    if args.fault and args.fault not in FAULTS:
        print(f"FAIL: unknown fault {args.fault!r}; known faults: {', '.join(FAULTS)}", flush=True)
        return 1
    suite = Suite("gate-window-drag", "BOLTTY_WINDOW_DRAG_WORK", ORDER, NAMES, FAULTS, args)
    for cid in ORDER:
        if cid in suite.selected:
            suite.run_check(cid, lambda fn=CHECKS[cid]: fn(suite))
    return suite.finish()


if __name__ == "__main__":
    sys.exit(main())
