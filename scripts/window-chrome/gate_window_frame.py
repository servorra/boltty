#!/usr/bin/env python3
"""Window frame gate: on a desktop that draws no window frame, Boltty draws its own buttons, moves and resizes.

Usage: gate_window_frame.py [--app PATH] [--only WF1,...] [--fault NAME] [--shots FOLDER] [--keep]

A private headless GNOME Shell (own runtime folder, buses, home and settings; one 1400x900 virtual monitor) runs one
Boltty window at a time. A small shell extension of the gate's own moves the pointer, and reads where the shell has the
window. WF10 runs a private headless sway instead, which frames windows itself. Prints SKIP (never PASS) for checks
whose compositor is not installed. The desktop's `button-layout` is GNOME's own default, 'appmenu:close', at the start.

Checks (each prints "PASS ID name" or "FAIL ID name: why"); boxes are the control record's, in window pixels:

  WF1  buttons     Minimize, Maximize and Close window, in this order, the last ending 8 px before the right edge, all
                   centred in the 40 px title bar, right of the Settings button and not over it; the landmark
                   window-frame says maximized false, right [minimize, maximize, close], left [].
  WF2  move        A drag of the bar's bare middle by (90, 70) moves the window by (90, 70), its size unchanged.
  WF3  double      A double click on the bare bar maximizes the window to the work area; the button then reads
                   Restore; another double click brings the old place and size back.
  WF4  maximize    The Maximize button maximizes, the same button (Restore) restores; Minimize minimizes.
  WF5  resize      The right edge dragged by 80 makes the window 80 wider in place; the top left corner dragged by
                   (-40, -30) makes it 40 wider and 30 higher and moves it by as much.
  WF6  close       Close window ends the window's process with status 0 within 5 s.
  WF7  menu        A right click on the bare bar opens the shell's window menu.
  WF8  desktop     window_buttons "desktop": only Close, on the right. The desktop's setting changed to
                   'close,minimize:' while the window runs: left [close, minimize], right [], and the app icon starts
                   right of them. The file changed to "all": the three buttons on the right again.
  WF9  settings    With Settings open over the 600 px high window, none of its controls reach into the title bar, Maximize
                   still maximizes and Close window still closes.
  WF10 framed      Under sway, which frames windows: no window-frame landmark, none of the three buttons, and the bar's
                   last control ends where it does without a frame, 8 px before the right edge.
  WF11 full-bar    With 25 tabs on top, more than fit: the three buttons are where WF1 has them, and a drag of the
                   strip left of Minimize moves the window.
  WF12 maximized   In a maximized window a drag from the right edge changes nothing.
  WF13 help        The Help panel's own window has the three buttons, shows its question field whole, and moves by its
                   bar; its Close window closes it and leaves the main window open.
  WF14 connect     A window that is connecting to a host has the three buttons and moves by its bar; Close window ends
                   it.
  WF15 side-tabs   With side tabs the three buttons are where WF1 has them, and the bar's bare middle moves the window.
  WF16 settings-move  With Settings open a drag of the bar's bare middle by (90, 70) moves the window by (90, 70), its
                   size unchanged, and Settings stays open.

Planted faults (BOLTTY_CONTROL_FAULT, a control-faults build):
  frame-ignores-desktop  WF8    frame-over-framed  WF10    frame-under-dialogs  WF9
The other checks fail on 2.8.0, which draws no frame of its own, and WF16 on 2.8.1, where a dialog covers the bar.

Prints "gate_window_frame: PASS" (exit 0) or "gate_window_frame: FAIL ..." (exit 1) last.
"""

from __future__ import annotations

import argparse
import ast
import contextlib
import itertools
import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
SCRIPTS = HERE.parent
for _folder in (SCRIPTS, HERE, SCRIPTS / "windows"):
    if str(_folder) not in sys.path:
        sys.path.insert(0, str(_folder))

import boltty_config_xml
from boltty_gate_app import render_env
from windows_kit import MAIN_SCREEN, Fail, WindowHandle, need, wait

GATE = "gate_window_frame"
MONITOR = (1400, 900)
SIZE = (900, 600)
BAR = 40
SPACE = 8
LEFT, RIGHT = 1, 3
ALL_BUTTONS = ["minimize", "maximize", "close"]
WM = "org.gnome.desktop.wm.preferences"
EXTENSION_ID = "gate@boltty.test"
EXTENSION = """
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
export default class Gate extends Extension {
  enable() {
    global.context.unsafe_mode = true;
    // GNOME 51 has the backend on the stage's context, older ones on Clutter itself.
    const backend = global.stage.context?.get_backend?.() ?? Clutter.get_default_backend();
    const seat = backend.get_default_seat();
    const pointer = seat
      .create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
    const keyboard = seat
      .create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
    const now = () => GLib.get_monotonic_time();
    const windows = () => global.get_window_actors().map(actor => actor.meta_window);
    const of = (pid, title) => windows().find(window => window.get_pid() === pid && (window.title ?? '').startsWith(title));
    globalThis.gate = {
      move: (x, y) => pointer.notify_absolute_motion(now(), x, y),
      button: (button, down) => pointer.notify_button(now(), button, down ? 1 : 0),
      chord: keys => { for (const key of keys) keyboard.notify_keyval(now(), key, Clutter.KeyState.PRESSED);
                       for (const key of keys.reverse()) keyboard.notify_keyval(now(), key, Clutter.KeyState.RELEASED); },
      window: (pid, title = '') => {
        const window = of(pid, title);
        if (!window) return null;
        const {x, y, width, height} = window.get_frame_rect();
        return {x, y, width, height, maximized: window.is_maximized(), minimized: window.minimized};
      },
      place: (pid, title, x, y) => { const window = of(pid, title);
        window.move_frame(true, x, y); window.activate(global.get_current_time()); },
      area: () => { const {x, y, width, height} = Main.layoutManager.getWorkAreaForMonitor(0);
                    return {x, y, width, height}; },
      menu: () => Boolean(Main.wm._windowMenuManager._manager.activeMenu),
      setting: (schema, key, value) => {
        new Gio.Settings({schema_id: schema}).set_string(key, value); Gio.Settings.sync(); },
      shot: path => { global.gateShot = false;
        const file = Gio.File.new_for_path(path).replace(null, false, Gio.FileCreateFlags.NONE, null);
        new imports.gi.Shell.Screenshot().screenshot(false, file, (from, result) => {
          from.screenshot_finish(result); file.close(null); global.gateShot = true; }); },
    };
  }
  disable() {}
}
"""


class Desktop:
    """A private compositor and what runs in it, all ended with it."""

    def __init__(self, work: Path, app: Path, fault: str | None) -> None:
        self.work, self.app, self.fault = work, app, fault
        self.procs: list[subprocess.Popen[bytes]] = []
        self.log = (work / "desktop.log").open("wb")
        for name in ("home", "run", "config/boltty", "data", "state", "cache"):
            (work / name).mkdir(parents=True, mode=0o700)
        boltty_config_xml.mark_logo_shown(str(work / "state"))
        (work / "home/.bashrc").write_text("unset PROMPT_COMMAND\nPS1='$ '\n", encoding="utf-8")
        run = work / "run"
        self.env = {name: os.environ[name] for name in ("PATH", "LANG", "USER", "LOGNAME") if name in os.environ}
        self.env.update(
            HOME=str(work / "home"),
            SHELL="/bin/bash",
            TMPDIR=str(work),
            XDG_CONFIG_HOME=str(work / "config"),
            XDG_DATA_HOME=str(work / "data"),
            XDG_STATE_HOME=str(work / "state"),
            XDG_CACHE_HOME=str(work / "cache"),
            XDG_RUNTIME_DIR=str(run),
            XDG_SESSION_TYPE="wayland",
            DBUS_SESSION_BUS_ADDRESS=f"unix:path={run}/bus",
            DBUS_SYSTEM_BUS_ADDRESS=f"unix:path={run}/system-bus",
            GSETTINGS_BACKEND="keyfile",
            NO_AT_BRIDGE="1",
        )
        render_env(self.env)

    def start(self, *command: str, **extra: str) -> subprocess.Popen[bytes]:
        process = subprocess.Popen(command, env={**self.env, **extra}, stdin=subprocess.DEVNULL, stdout=self.log,
                                   stderr=self.log, start_new_session=True)
        self.procs.append(process)
        return process

    def boltty(self, name: str, args: tuple[str, ...] = (), **settings: Any) -> Window:
        """A Boltty window with a session server, a settings file and a record of its own."""
        config = {
            "post_ai": False, "tab_style": "horizontal", "tools_panel": "off", "restore_layout": False,
            "animations": False, "cursor_blink": "off", "ask_before_closing": False, **settings,
        }
        path = self.work / f"config/boltty/{name}.json"
        path.write_text(json.dumps(config), encoding="utf-8")
        record, sock = self.work / f"{name}.jsonl", self.work / f"{name}.sock"
        extra = {"BOLTTY_CONTROL_RECORD": str(record)}
        if self.fault:
            extra["BOLTTY_CONTROL_FAULT"] = self.fault
        process = self.start(str(self.app), "--socket", str(sock), "--config", str(path),
                             "--size", f"{SIZE[0]}x{SIZE[1]}", *args, **extra)
        window = Window(self, process, WindowHandle(self.env, record, process, "", None), path)
        need(wait(lambda: window.control("Settings") or (args and window.frame()), 20), f"the window draws (exit status {process.poll()})")
        return window

    def said(self) -> str:
        """The compositor's own errors so far: its script errors, or else the end of its log."""
        lines = (self.work / "desktop.log").read_text(encoding="utf-8", errors="replace").splitlines()
        errors = [n for n, line in enumerate(lines) if "JS ERROR" in line or "xtension" in line]
        return "\n".join(lines[errors[0]:errors[0] + 8] if errors else lines[-8:])

    def close(self) -> None:
        # Session servers leave their window's process group, so everything whose environment names this work folder
        # goes, and nothing else can: the folder's name is this run's alone.
        for process in reversed(self.procs):
            with contextlib.suppress(ProcessLookupError):
                os.killpg(process.pid, signal.SIGTERM)
        mark = f"XDG_RUNTIME_DIR={self.work}/run".encode()

        def left() -> list[int]:
            found = []
            for entry in Path("/proc").iterdir():
                if entry.name.isdigit():
                    with contextlib.suppress(OSError):
                        if mark in (entry / "environ").read_bytes().split(b"\0"):
                            found.append(int(entry.name))
            return found

        for sent in (signal.SIGTERM, signal.SIGKILL):
            for pid in left():
                with contextlib.suppress(ProcessLookupError):
                    os.kill(pid, sent)
            for process in self.procs:
                with contextlib.suppress(subprocess.TimeoutExpired):
                    process.wait(2)
            if wait(lambda: not left(), 3):
                break
        self.log.close()


class Gnome(Desktop):
    """GNOME Shell without a screen."""

    ready = False

    def __init__(self, work: Path, app: Path, fault: str | None) -> None:
        super().__init__(work, app, fault)
        extension = work / f"data/gnome-shell/extensions/{EXTENSION_ID}"
        extension.mkdir(parents=True)
        version = subprocess.run(["gnome-shell", "--version"], capture_output=True, text=True, check=True).stdout
        (extension / "metadata.json").write_text(json.dumps({
            "uuid": EXTENSION_ID, "name": "gate", "description": "gate",
            "shell-version": [version.split()[-1].split(".")[0]],
        }), encoding="utf-8")
        (extension / "extension.js").write_text(EXTENSION, encoding="utf-8")
        settings = work / "config/glib-2.0/settings"
        settings.mkdir(parents=True)
        (settings / "keyfile").write_text(
            f"[org/gnome/shell]\nenabled-extensions=['{EXTENSION_ID}']\nwelcome-dialog-last-shown-version='999'\n"
            "[org/gnome/desktop/interface]\nenable-animations=false\nenable-hot-corners=false\n"
            # The shell announces the extension's unsafe mode in a banner over the window's title bar.
            "[org/gnome/desktop/notifications]\nshow-banners=false\n"
            "[org/gnome/desktop/wm/preferences]\nbutton-layout='appmenu:close'\n", encoding="utf-8")
        self.env["XDG_CURRENT_DESKTOP"] = "GNOME"
        # The system bus is an empty one of the gate's own: the shell never reaches the user's login session.
        for bus in ("bus", "system-bus"):
            self.start("dbus-daemon", "--session", f"--address=unix:path={work}/run/{bus}", "--nofork")
        need(wait(lambda: all((work / "run" / bus).exists() for bus in ("bus", "system-bus")), 5), "the buses start")
        self.shell = self.start("gnome-shell", "--headless", "--wayland", "--no-x11", "--wayland-display=gate-0",
                                "--virtual-monitor", "x".join(map(str, MONITOR)))
        need(wait(lambda: self.ask("typeof gate") == "object", 15, 0.2), f"GNOME Shell starts: {self.said()}")
        self.ready = True
        # A session starts in the overview, which would take every click: it is closed once the start is over, and
        # until it stays closed.
        def closed() -> bool:
            if self.ask("Main.layoutManager._startingUp || Main.overview.visible || Main.overview.animationInProgress"):
                self.ask("Main.layoutManager._startingUp || Main.overview.hide()")
                return False
            time.sleep(0.5)
            return self.ask("Main.overview.visible") is False

        need(wait(closed, 10, 0.2), "the overview closes")
        self.env["WAYLAND_DISPLAY"] = "gate-0"

    def ask(self, script: str) -> Any:
        """What `script` gives in the shell; None when the shell cannot say."""
        reply = subprocess.run(
            ["gdbus", "call", "--session", "-d", "org.gnome.Shell", "-o", "/org/gnome/Shell", "-m",
             "org.gnome.Shell.Eval", script],
            env=self.env, capture_output=True, text=True, check=False).stdout.strip()
        if not reply.startswith("(true, "):
            if reply and self.ready:
                raise Fail(f"the shell refuses {script}: {reply[:300]}")
            return None
        # GVariant's text form of the string that holds the result as JSON; its quoting is Python's.
        value = ast.literal_eval(reply.removeprefix("(true, ").removesuffix(")"))
        return json.loads(value) if value else None

    def drag(self, start: tuple[int, int], by: tuple[int, int]) -> None:
        self.point(*start)
        self.press(True)
        for step in range(1, 11):
            self.point(start[0] + by[0] * step // 10, start[1] + by[1] * step // 10)
        self.press(False)

    def point(self, x: int, y: int) -> None:
        self.ask(f"gate.move({x}, {y})")
        time.sleep(0.03)

    def press(self, down: bool, button: int = LEFT) -> None:
        self.ask(f"gate.button({button}, {json.dumps(down)})")
        time.sleep(0.03)

    def click(self, x: int, y: int, button: int = LEFT, times: int = 1) -> None:
        self.point(x, y)
        time.sleep(0.1)
        for _ in range(times):
            self.press(True, button)
            self.press(False, button)


class Window:
    """One Boltty window: the one of its process whose title starts with `title`, its controls those of `screen`."""

    title = ""
    screen = MAIN_SCREEN

    def __init__(self, desktop: Any, process: subprocess.Popen[bytes], handle: WindowHandle, config: Path) -> None:
        self.desktop, self.process, self.handle, self.config = desktop, process, handle, config

    def control(self, label: str) -> dict[str, Any] | None:
        return next((c for c in self.controls() if c["label"] == label), None)

    def controls(self) -> list[dict[str, Any]]:
        return self.handle.controls(self.screen)

    def tabs(self) -> int:
        return sum(c["kind"] == "tab" for c in self.handle.controls())

    def frame(self) -> dict[str, Any] | None:
        return self.handle.landmark("window-frame")

    def place(self) -> dict[str, Any]:
        return need(self.desktop.ask(f"gate.window({self.process.pid}, {json.dumps(self.title)})"), "the shell has the window")

    def box(self) -> tuple[int, int, int, int]:
        place = self.place()
        return place["x"], place["y"], place["width"], place["height"]

    def settle(self, at: tuple[int, int] = (200, 120)) -> tuple[int, int, int, int]:
        """The window put at `at`, in front, and drawn there."""
        # The shell places a new window itself, maybe after the first move, so it is moved until it stays.
        def placed() -> bool:
            need(self.desktop.ask("Main.overview.visible") is False, "the overview is closed")
            if self.box()[:2] == at:
                time.sleep(0.3)
                return self.box()[:2] == at
            self.desktop.ask(f"gate.place({self.process.pid}, {json.dumps(self.title)}, {at[0]}, {at[1]})")
            return False

        need(wait(placed, 5), f"the window is at {at}: {self.box()}")
        return self.box()

    def click_box(self, box: list[int], button: int = LEFT) -> None:
        x, y, _, _ = self.box()
        self.desktop.click(x + box[0] + box[2] // 2, y + box[1] + box[3] // 2, button)

    def press_button(self, label: str) -> None:
        self.click_box(need(wait(lambda: self.control(label), 5), f"a {label} button")["box"])

    def bare(self) -> tuple[int, int]:
        """A point on the screen over the title bar's bare middle: halfway from New tab's arrow to the search box."""
        controls = [c["box"] for c in self.controls() if c["box"][1] < BAR]
        search = need(next((c["box"] for c in self.handle.controls() if c["label"].startswith("Search")), None),
                      f"the search box among {[c['label'] for c in self.handle.controls()]}")
        ends = max(box[0] + box[2] for box in controls if box[0] < search[0])
        need(search[0] - ends > 40, f"the bar has bare room between {ends} and {search[0]}")
        x, y, _, _ = self.box()
        return x + (ends + search[0]) // 2, y + BAR // 2


def near(found: tuple[int, ...], expected: tuple[int, ...], slack: int = 2) -> bool:
    return all(abs(a - b) <= slack for a, b in zip(found, expected, strict=True))


def three_on_the_right(window: Window) -> list[list[int]]:
    """The three buttons where WF1 says they are; their boxes."""
    frame = need(wait(window.frame, 5), "the window draws its frame")
    need((frame["maximized"], frame["left"], frame["right"]) == (False, [], ALL_BUTTONS), f"the frame says {frame}")
    boxes = [need(window.control(label), f"a {label} button")["box"]
             for label in ("Minimize", "Maximize", "Close window")]
    width = window.box()[2]
    need(boxes[2][0] + boxes[2][2] == width - SPACE, f"Close ends 8 px before {width}: {boxes[2]}")
    for before, after in itertools.pairwise(boxes):
        need(before[0] + before[2] <= after[0], f"in order, not overlapping: {boxes}")
    need(all(2 * box[1] + box[3] == BAR for box in boxes), f"centred in the bar: {boxes}")
    return boxes


def wf1(desktop: Gnome) -> None:
    window = desktop.boltty("wf1")
    window.settle()
    boxes = three_on_the_right(window)
    gear = need(window.control("Settings"), "the Settings button")["box"]
    need(gear[0] + gear[2] <= boxes[0][0], f"Settings {gear} is left of Minimize {boxes[0]}")


def wf2(desktop: Gnome) -> None:
    window = desktop.boltty("wf2")
    x, y, width, height = window.settle()
    desktop.drag(window.bare(), (90, 70))
    expected = (x + 90, y + 70, width, height)
    need(wait(lambda: near(window.box(), expected, 12) and window.box()[2:] == (width, height), 3),
         f"moved to {expected}: {window.box()}")


def wf3(desktop: Gnome) -> None:
    window = desktop.boltty("wf3")
    before = window.settle()
    area = desktop.ask("gate.area()")
    desktop.click(*window.bare(), times=2)
    need(wait(lambda: window.box() == tuple(area[k] for k in ("x", "y", "width", "height")), 3),
         f"fills the work area {area}: {window.box()}")
    need(wait(lambda: window.control("Restore") and window.frame()["maximized"], 3), "the button reads Restore")
    time.sleep(0.6)
    desktop.click(*window.bare(), times=2)
    need(wait(lambda: window.box() == before, 3), f"back at {before}: {window.box()}")
    need(wait(lambda: window.control("Maximize"), 3), "the button reads Maximize")


def wf4(desktop: Gnome) -> None:
    window = desktop.boltty("wf4")
    before = window.settle()
    window.press_button("Maximize")
    need(wait(lambda: window.place()["maximized"], 3), "Maximize maximizes")
    window.press_button("Restore")
    need(wait(lambda: window.box() == before, 3), f"Restore brings {before} back: {window.box()}")
    window.press_button("Minimize")
    need(wait(lambda: window.place()["minimized"], 3), "Minimize minimizes")


def wf5(desktop: Gnome) -> None:
    window = desktop.boltty("wf5")
    x, y, width, height = window.settle()
    desktop.drag((x + width - 2, y + height // 2), (80, 0))
    wider = (x, y, width + 80, height)
    need(wait(lambda: near(window.box(), wider), 3), f"the right edge gives {wider}: {window.box()}")
    time.sleep(0.3)
    x, y, width, height = window.box()
    desktop.drag((x + 2, y + 2), (-40, -30))
    larger = (x - 40, y - 30, width + 40, height + 30)
    need(wait(lambda: near(window.box(), larger), 3), f"the corner gives {larger}: {window.box()}")


def closes(window: Window) -> None:
    window.press_button("Close window")
    need(wait(lambda: window.process.poll() is not None, 5), "the window's process ends")
    need(window.process.returncode == 0, f"with status 0: {window.process.returncode}")


def wf6(desktop: Gnome) -> None:
    window = desktop.boltty("wf6")
    window.settle()
    closes(window)


def wf7(desktop: Gnome) -> None:
    window = desktop.boltty("wf7")
    window.settle()
    need(desktop.ask("gate.menu()") is False, "no menu before")
    desktop.click(*window.bare(), button=RIGHT)
    need(wait(lambda: desktop.ask("gate.menu()") is True, 3), "the shell's window menu opens")
    desktop.ask("Main.wm._windowMenuManager._manager.activeMenu.close()")


def sides(window: Window) -> tuple[list[str], list[str]]:
    frame = window.frame() or {}
    return frame.get("left", []), frame.get("right", [])


def wf8(desktop: Gnome) -> None:
    window = desktop.boltty("wf8", window_buttons="desktop")
    window.settle()
    need(wait(lambda: sides(window) == ([], ["close"]), 5), f"only Close: {sides(window)}")
    try:
        desktop.ask(f"gate.setting('{WM}', 'button-layout', 'close,minimize:')")
        need(wait(lambda: sides(window) == (["close", "minimize"], []), 5), f"on the left: {sides(window)}")
        last = need(window.control("Minimize"), "a Minimize button")["box"]
        first = min(c["box"][0] for c in window.handle.controls()
                    if c["box"][1] < BAR and c["label"] not in ("Minimize", "Close window"))
        need(last[0] + last[2] <= first, f"the bar starts right of the buttons: {last}, {first}")
    finally:
        desktop.ask(f"gate.setting('{WM}', 'button-layout', 'appmenu:close')")
    config = json.loads(window.config.read_text(encoding="utf-8"))
    window.config.write_text(json.dumps({**config, "window_buttons": "all"}), encoding="utf-8")
    need(wait(lambda: sides(window) == ([], ALL_BUTTONS), 5), f"all three again: {sides(window)}")


def wf9(desktop: Gnome) -> None:
    window = desktop.boltty("wf9")
    window.settle()
    window.press_button("Settings")
    need(wait(lambda: window.handle.controls("settings"), 5), "Settings opens")
    time.sleep(0.3)
    top = min(c["box"][1] for c in window.handle.controls("settings") if c["box"][3])
    need(top >= BAR, f"Settings stays below the title bar: its first control is at {top}")
    window.press_button("Maximize")
    need(wait(lambda: window.place()["maximized"], 3), "Maximize maximizes")
    need(wait(lambda: window.control("Restore"), 3), "the button reads Restore")
    closes(window)


def wf11(desktop: Gnome) -> None:
    window = desktop.boltty("wf11")
    window.settle()
    for count in range(2, 26):
        desktop.ask("gate.chord([0xffe3, 0xffe1, 0x74])")
        need(wait(lambda n=count: window.tabs() == n, 10), f"Ctrl+Shift+T opens tab {count}: {window.tabs()}")
    boxes = three_on_the_right(window)
    x, y, width, height = window.box()
    desktop.drag((x + boxes[0][0] - 12, y + BAR // 2), (60, 50))
    need(wait(lambda: near(window.box(), (x + 60, y + 50, width, height), 12), 3), f"moved: {window.box()}")


def moves(desktop: Gnome, window: Window, start: tuple[int, int]) -> None:
    x, y, width, height = window.box()
    desktop.drag((x + start[0], y + start[1]), (60, 50))
    expected = (x + 60, y + 50, width, height)
    need(wait(lambda: near(window.box(), expected, 12), 3), f"moved to {expected}: {window.box()}")


def wf13(desktop: Gnome) -> None:
    main_window = desktop.boltty("wf13")
    main_window.settle()
    main_window.press_button("Help panel")
    main_window.press_button("Open in its own window")
    window = Window(desktop, main_window.process, main_window.handle, main_window.config)
    window.title, window.screen = "Help", "help-window"
    need(wait(lambda: window.control("Close window"), 5), "the Help window opens")
    height = window.settle((300, 100))[3]
    three_on_the_right(window)
    field = need(window.handle.landmark("help-composer"), "the question field")["box"]
    need(field[3] > 0 and field[1] + field[3] <= height, f"the question field {field} is inside {height}")
    moves(desktop, window, (150, BAR // 2))
    window.press_button("Close window")
    need(wait(lambda: desktop.ask(f"gate.window({window.process.pid}, 'Help')") is None, 5), "the Help window closes")
    need(window.process.poll() is None and main_window.place(), "the main window stays")


def wf14(desktop: Gnome) -> None:
    folder = desktop.work / "bin"
    folder.mkdir(exist_ok=True)
    (folder / "ssh").write_text("#!/bin/sh\nexec sleep 60\n", encoding="utf-8")
    (folder / "ssh").chmod(0o755)
    path = desktop.env["PATH"]
    desktop.env["PATH"] = f"{folder}:{path}"
    try:
        window = desktop.boltty("wf14", args=("--connect", "host.test"))
    finally:
        desktop.env["PATH"] = path
    window.screen = next(line["screen"] for line in reversed(window.handle.records()) if line.get("record") == "screen")
    need(wait(lambda: window.control("Close window"), 5), f"buttons on the screen {window.screen}")
    window.settle()
    three_on_the_right(window)
    moves(desktop, window, (400, BAR // 2))
    closes(window)


def wf15(desktop: Gnome) -> None:
    window = desktop.boltty("wf15", tab_style="vertical")
    x, y, _, _ = window.settle()
    three_on_the_right(window)
    bare = window.bare()
    moves(desktop, window, (bare[0] - x, bare[1] - y))


def wf16(desktop: Gnome) -> None:
    window = desktop.boltty("wf16")
    x, y, width, height = window.settle()
    # The bar's own controls are read before the dialog covers them; the bare place between them stays the same.
    bare = window.bare()
    window.press_button("Settings")
    need(wait(lambda: window.handle.controls("settings"), 5), "Settings opens")
    time.sleep(0.3)
    desktop.drag(bare, (90, 70))
    expected = (x + 90, y + 70, width, height)
    need(wait(lambda: near(window.box(), expected, 12) and window.box()[2:] == (width, height), 3),
         f"moved to {expected}: {window.box()}")
    need(window.handle.controls("settings"), "Settings is still open")


def wf12(desktop: Gnome) -> None:
    window = desktop.boltty("wf12")
    window.settle()
    window.press_button("Maximize")
    need(wait(lambda: window.control("Restore"), 3), "maximized")
    time.sleep(0.3)
    x, y, width, height = window.box()
    desktop.drag((x + width - 2, y + height // 2), (-80, 0))
    time.sleep(0.5)
    need(window.box() == (x, y, width, height) and window.place()["maximized"], f"still maximized: {window.box()}")


class Sway(Desktop):
    """sway without a screen: it draws the windows' frames."""

    def __init__(self, work: Path, app: Path, fault: str | None) -> None:
        super().__init__(work, app, fault)
        (work / "sway.conf").write_text("output HEADLESS-1 resolution 1400x900\nxwayland disable\n", encoding="utf-8")
        self.start("sway", "--config", str(work / "sway.conf"), WLR_BACKENDS="headless", WLR_LIBINPUT_NO_DEVICES="1",
                   WLR_RENDERER="pixman")
        found = need(wait(lambda: [p for p in (work / "run").glob("wayland-*") if p.suffix != ".lock"], 15), "sway")
        self.env["WAYLAND_DISPLAY"] = found[0].name


def wf10(desktop: Sway) -> None:
    window = desktop.boltty("wf10")
    time.sleep(1)
    need(window.frame() is None, f"no frame of its own: {window.frame()}")
    shown = [label for label in ("Minimize", "Maximize", "Restore", "Close window") if window.control(label)]
    need(not shown, f"none of its buttons: {shown}")
    screen = need(window.handle.landmark("title-bar"), "the title bar")["box"]
    last = max(c["box"][0] + c["box"][2] for c in window.handle.controls() if c["box"][1] < BAR)
    need(last == screen[0] + screen[2] - SPACE, f"the last control ends 8 px before {screen}: {last}")


CHECKS: dict[str, tuple[str, type[Desktop], Callable[[Any], None]]] = {
    "WF1": ("buttons", Gnome, wf1),
    "WF2": ("move", Gnome, wf2),
    "WF3": ("double", Gnome, wf3),
    "WF4": ("maximize", Gnome, wf4),
    "WF5": ("resize", Gnome, wf5),
    "WF6": ("close", Gnome, wf6),
    "WF7": ("menu", Gnome, wf7),
    "WF8": ("desktop", Gnome, wf8),
    "WF9": ("settings", Gnome, wf9),
    "WF11": ("full-bar", Gnome, wf11),
    "WF12": ("maximized", Gnome, wf12),
    "WF13": ("help", Gnome, wf13),
    "WF14": ("connect", Gnome, wf14),
    "WF15": ("side-tabs", Gnome, wf15),
    "WF16": ("settings-move", Gnome, wf16),
    "WF10": ("framed", Sway, wf10),
}
NEEDS = {Gnome: ("gnome-shell", "gdbus", "dbus-daemon"), Sway: ("sway",)}


def main() -> int:
    parser = argparse.ArgumentParser(description="Window frame gate")
    parser.add_argument("--app", type=Path, default=Path("target/release/boltty"))
    parser.add_argument("--only", default=",".join(CHECKS))
    parser.add_argument("--fault")
    parser.add_argument("--shots", type=Path, help="a folder for a picture of the screen at each check's end")
    parser.add_argument("--keep", action="store_true", help="keep the work folders")
    args = parser.parse_args()
    wanted = args.only.split(",")
    unknown = [name for name in wanted if name not in CHECKS]
    if unknown:
        parser.error(f"no check {', '.join(unknown)}")
    failed: list[str] = []
    base = os.environ.get("BOLTTY_GATE_TMP") or os.environ.get("TMPDIR") or "/tmp"
    for kind in (Gnome, Sway):
        checks = [name for name in wanted if CHECKS[name][1] is kind]
        missing = [tool for tool in NEEDS[kind] if not shutil.which(tool)]
        if missing:
            for name in checks:
                print(f"SKIP {name} {CHECKS[name][0]}: {', '.join(missing)} not installed")
            continue
        if not checks:
            continue
        work = Path(tempfile.mkdtemp(prefix="wf-", dir=base))
        desktop = None
        try:
            desktop = kind.__new__(kind)
            desktop.__init__(work, args.app.resolve(), args.fault)
            for name in checks:
                title, _, check = CHECKS[name]
                started = time.monotonic()
                try:
                    check(desktop)
                    print(f"PASS {name} {title} ({time.monotonic() - started:.1f} s)", flush=True)
                except Fail as why:
                    print(f"FAIL {name} {title}: {why}", flush=True)
                    failed.append(name)
                if args.shots and isinstance(desktop, Gnome):
                    args.shots.mkdir(parents=True, exist_ok=True)
                    desktop.ask(f"gate.shot({json.dumps(str(args.shots.resolve() / f'{name}.png'))})")
                    wait(lambda d=desktop: d.ask("global.gateShot"), 5)
                for process in desktop.procs[(3 if kind is Gnome else 1):]:
                    if process.poll() is None:
                        process.terminate()
                        process.wait(10)
        finally:
            if desktop is not None and hasattr(desktop, "procs"):
                desktop.close()
            if args.keep:
                print(f"kept {work}")
            else:
                shutil.rmtree(work, ignore_errors=True)
    print(f"{GATE}: FAIL {', '.join(failed)}" if failed else f"{GATE}: PASS")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
