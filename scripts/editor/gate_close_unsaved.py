#!/usr/bin/env python3
"""Gates U1 to U14: a close never loses unsaved editor files (mockups/close-confirm.html, "Rules: when it asks";
Marc's Y135 A for the shell after exit).

Usage: gate_close_unsaved.py [--app PATH] [--only U1,U2,...] [--fault NAME] [--keep]

Windows: boltty (--app, else $BOLTTY_BIN, else target/release/boltty, built with control-faults) in the
side tabs harness (side_window.py) at scale 1, 2000 x 1000, tools panel on, one fresh window per check. ~/HIH/edit.txt
holds "alpha\\nbeta\\n"; it is opened from the Files tree beside the only terminal and "kept-me-7391 " is typed at the
start of line 1, so its tab is unsaved and the disk unchanged. The shell's `exit` and Ctrl+D reach it through the
owner API's input, whatever has the keyboard.

Record contract (to go into scripts/window-chrome/RECORD.md):
  close-notice     (index 0) the notice that stops a close while editors hold unsaved files: "text" (below) and a
                   main-window button "Show" that brings the editor's close question for the next unsaved file;
                   absent otherwise.
  the question     the editor's own close question: main-window buttons "Save", "Don't save" and "Cancel" (as
                   scripts/editor/gate_tabs.py T4 reads them), one file at a time.
  texts            window close: "Save or discard first: edit.txt has unsaved changes."; the last terminal: "Closing
                   this closes the window. Save or discard first: edit.txt."; after exit or Ctrl+D: "The shell ended.
                   Save or discard first: edit.txt.". With two files, "edit.txt, two.txt" in place of the name and
                   "have" in place of "has".
  setting          ask_before_closing (Settings > Terminal, "Ask before closing") false does not turn the guard off.
  close-question   (index 0) the close question about running programs (mockups/close-confirm.html's card; the same
                   contract as scripts/terminal-pane/gate_close_confirm.py): "title", "text" and "rows" (the rows'
                   texts, in order), with main-window buttons "Keep it" and "Close pane" inside its box.

"Asks" means: (a) 5 s later the window process still runs; (b) within 2 s close-notice shows the route's text, and
a click on "Show" (unless the question is already up) brings the buttons Save, Don't save and Cancel; (c) the disk
still holds "alpha\\nbeta\\n" and the editor is unsaved with line 1 starting "kept-me-7391"; (d) no control's label
holds "Discard all" or "Close anyway".

Expected results, fixed before the run:
  U1 wm-close        WM_DELETE_WINDOW (X11) asks; Cancel: the window, the terminal and the unsaved editor stay.
  U2 title-tab-x     top tabs: a click on the only tab's "Close HIH" asks; Cancel: the terminal still runs (the same
                     pane in list_tabs, and `echo u-alive` prints u-alive).
  U3 side-row-x      side tabs: a click on the only row's "Close HIH" asks; Cancel as U2.
  U4 close-pane-key  Ctrl+Shift+W with the only terminal focused asks; Cancel as U2.
  U5 palette-close   the palette's "Close pane" with the only terminal focused asks; Cancel as U2.
  U6 exit            `exit` in the only terminal asks with the shell-ended text, the window staying on the editor;
                     Cancel: within 3 s a new shell beside the editor, in ~/HIH, and the editor still unsaved.
  U7 ctrl-d          as U6, with Ctrl+D (EOF) for the shell.
  U8 answers         (a) WM_DELETE_WINDOW, Don't save: the window process exits with status 0 within 5 s, the disk
                     unchanged. (b) Ctrl+Shift+W in the only terminal, Save: the disk's line 1 is "kept-me-7391
                     alpha" and the window exits within 5 s. (c) two unsaved files (edit.txt, two.txt),
                     WM_DELETE_WINDOW: the notice names both; one question, Save; then a question for the other file,
                     Don't save; the window closes only after that second answer; only edit.txt changed on disk.
  U9 other-terminal  two tabs, the editor beside tab 0: Ctrl+Shift+W in tab 0 closes it with no close-notice; within
                     2 s the editor, still unsaved, is drawn beside tab 1's pane and the window runs.
  U10 setting-off    ask_before_closing false: Ctrl+Shift+W in the only terminal still asks.
  U11 saved          edit.txt open with nothing typed: WM_DELETE_WINDOW ends the window within 5 s, no close-notice.
  U12 wayland        U1 on Wayland, step for step: the window alone in a headless sway of its own (WaylandWindow),
                     `swaymsg kill` sends xdg_toplevel close, keys typed through wtype and clicks made with a virtual
                     pointer (virtual_pointer.py); printed as "SKIP U12: ..." while sway, wtype, python-pywayland or
                     wlr-protocols is missing, and never counted as a pass.
  U13 files-then-command  the only terminal runs `sleep 600` (sent through the owner input; its process, argv exactly
                     ["sleep", "600"] with the window's session server among its ancestors, is found within 3 s, else
                     FAIL "setup") and edit.txt is unsaved. (a) Ctrl+Shift+W with the terminal focused: within 2 s
                     close-notice shows U4's text, and no "Keep it" or "Close pane" button is drawn while the file is
                     unanswered. (b) Show if needed, Don't save: within 2 s close-question is drawn, its only buttons
                     "Keep it" and "Close pane", its title and text together holding "Close this pane?" and "This is
                     the last pane: the window closes with it, and nothing is left running.", exactly one row, whose text before " · " is exactly "sleep 600" (the state after it may be anything);
                     the window runs and the disk is unchanged. (c) Keep it, 3 s later: the window runs with its one
                     tab and the same pane, the sleep is alive with the same argv, no close-notice, file question or
                     close-question is drawn, the disk is unchanged and no editor tab is unsaved. (d) A second
                     window, the same setup: Ctrl+Shift+W, Cancel on the file question: no "Keep it" or "Close pane"
                     button within 2 s, the window runs, the sleep is alive, the editor still unsaved with line 1
                     starting "kept-me-7391".

  U14 tab-elsewhere  the only tab leaves the window without the person at it: (a) `tab_move` over the owner API puts it
                     in a new window; (b) a second tab, moved to a window of its own, and `windows_merge` into that
                     one takes the first tab too. Each asks with "This window has no terminal left. Save or discard
                     first: edit.txt."; Cancel: within 3 s a new shell in ~/HIH, the editor still unsaved, and the tab
                     that left still in list_tabs.

Test requirements for U12 only: sway, wtype, python-pywayland and wlr-protocols.

Prints one "PASS Un name", "FAIL Un name: why" or "SKIP Un name: why" line per check, then PASS (exit 0) or FAIL
(exit 1). Planted faults (BOLTTY_CONTROL_FAULT, the window), each must fail exactly its checks:
  wm-close-unguarded U1 U8 U12    title-x-unguarded U2     side-x-unguarded U3    close-pane-unguarded U4 U8 U13
  palette-close-unguarded U5      pane-finished-unguarded U6 U7    cancel-after-exit-no-shell U6 U7
  one-question-for-all U8         other-close-asks U9      guard-follows-setting U10    saved-still-asks U11
  exit-loses-editor U6 U7 U14     merged-window-stays U14
  files-after-command U13 (the command question comes first, or alone without the file question)
"""

import base64
import contextlib
import ctypes
import importlib.util
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(REPO / "scripts/side-tabs"))
sys.path.insert(0, str(REPO / "scripts/window-chrome"))
import chrome_harness
from boltty_config_xml import mark_logo_shown
from chrome_harness import Conn, Fail, private_folder, until
from side_window import SideWindow, make_fixtures

chrome_harness.LOGICAL_W, chrome_harness.LOGICAL_H = 2000, 1000

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(
    arg("--app", os.environ.get("BOLTTY_BIN", REPO / "target/release/boltty"))
).resolve()
FAULT = arg("--fault")
ONLY = set((arg("--only") or "").split(",")) - {""}
KEEP = "--keep" in ARGS
BEFORE = "alpha\nbeta\n"
TYPED = "kept-me-7391 "
ASKED_SECONDS = 2.0
STAYS_SECONDS = 5.0
ENDS_SECONDS = 5.0
WINDOW_TEXT = "Save or discard first: {} {} unsaved changes."
LAST_TEXT = "Closing this closes the window. Save or discard first: {}."
ENDED_TEXT = "The shell ended. Save or discard first: {}."
GONE_TEXT = "This window has no terminal left. Save or discard first: {}."

NAMES = {
    "U1": "wm-close",
    "U2": "title-tab-x",
    "U3": "side-row-x",
    "U4": "close-pane-key",
    "U5": "palette-close",
    "U6": "exit",
    "U7": "ctrl-d",
    "U8": "answers",
    "U9": "other-terminal",
    "U10": "setting-off",
    "U11": "saved",
    "U12": "wayland",
    "U13": "files-then-command",
    "U14": "tab-elsewhere",
}
FAULTS = {
    "wm-close-unguarded": ("U1", "U8", "U12"),
    "title-x-unguarded": ("U2",),
    "side-x-unguarded": ("U3",),
    "close-pane-unguarded": ("U4", "U8", "U13"),
    "palette-close-unguarded": ("U5",),
    "pane-finished-unguarded": ("U6", "U7"),
    "cancel-after-exit-no-shell": ("U6", "U7"),
    "one-question-for-all": ("U8",),
    "other-close-asks": ("U9",),
    "guard-follows-setting": ("U10",),
    "saved-still-asks": ("U11",),
    "files-after-command": ("U13",),
    "exit-loses-editor": ("U6", "U7", "U14"),
    "merged-window-stays": ("U14",),
}
SLEEP_ARGV = [b"sleep", b"600"]
COMMAND_TITLE = "Close this pane?"
LAST_PANE_TEXT = (
    "This is the last pane: the window closes with it, and nothing is left running."
)
COMMAND_BUTTONS = ("Keep it", "Close pane")
results = {}


def check(number, passed, why=""):
    if number in results:
        return
    results[number] = bool(passed)
    print(
        f"PASS {number} {NAMES[number]}"
        if passed
        else f"FAIL {number} {NAMES[number]}: {why}",
        flush=True,
    )


def skip(number, why):
    results[number] = None
    print(f"SKIP {number} {NAMES[number]}: {why}", flush=True)


def chosen():
    return [n for n in NAMES if not ONLY or n in ONLY]


def wait(test, seconds, step=0.1):
    deadline = time.monotonic() + seconds
    while True:
        value = test()
        if value or time.monotonic() >= deadline:
            return value
        time.sleep(step)


def drawn(line):
    return bool(line) and line.get("box") not in (None, [0, 0, 0, 0])


# ---------------------------------------------------------------- the window


def config(style="vertical", **extra):
    return {
        "tab_style": style,
        "tools_panel": "on",
        "new_window_panes": 1,
        "restore_layout": False,
        "animations": False,
        "cursor_blink": "off",
        **extra,
    }


SWAY_CONFIG = f"""\
output HEADLESS-1 resolution {chrome_harness.LOGICAL_W}x{chrome_harness.LOGICAL_H} position 0 0 scale 1
default_border none
default_floating_border none
focus_follows_mouse no
xwayland disable
"""
# Every wtype run sends the window a keymap of its own first; a key sent before the window has taken that keymap is
# lost, so each run waits this many milliseconds before its first key.
WTYPE_SETTLE_MS = "200"


class WaylandWindow(SideWindow):
    """The side tabs window on Wayland: a headless sway of its own in place of Xvfb, so the window gets
    xdg_toplevel's close from `swaymsg kill`; the pointer is a virtual one (virtual_pointer.py), made before the
    window starts so its seat offers a pointer from the first frame, and keys are typed through wtype (the virtual
    keyboard protocol). The window is sway's only one, tiled over the whole output at (0, 0) without a border, so a
    record box is also a point on the output."""

    def _start(self):
        home = self.work / "home"
        self.weird = make_fixtures(home)
        with (home / ".bashrc").open("a", encoding="utf-8") as rc:
            rc.write('export PATH="$HOME/bin:$PATH"\n')
        env = {
            k: v
            for k, v in os.environ.items()
            if not k.startswith(
                (
                    "XDG_",
                    "BOLTTY",
                    "WAYLAND",
                    "DBUS",
                    "GNOME",
                    "GSETTINGS",
                    "VTE",
                    "DISPLAY",
                    "GIT_",
                    "SWAYSOCK",
                )
            )
        }
        runtime = self.work / "runtime"
        private_folder(runtime)
        mark_logo_shown(str(self.work / "state"))
        env.update(
            HOME=str(home),
            XDG_CONFIG_HOME=str(self.work / "config"),
            XDG_DATA_HOME=str(self.work / "data"),
            XDG_STATE_HOME=str(self.work / "state"),
            XDG_CACHE_HOME=str(self.work / "cache"),
            XDG_RUNTIME_DIR=str(runtime),
            SHELL="/bin/bash",
            TZ="UTC",
            GSETTINGS_BACKEND="memory",
            LP_NUM_THREADS=os.environ.get("LP_NUM_THREADS", "8"),
            GIT_CONFIG_NOSYSTEM="1",
            GIT_CONFIG_GLOBAL=os.devnull,
            BOLTTY_CONTROL_RECORD=str(self.record_path),
            BOLTTY_FRAME_TRACE=str(self.work / "frames.csv"),
        )
        chrome_harness.render_env(env)
        env.update(self.extra_env)
        if self.fault:
            env["BOLTTY_CONTROL_FAULT"] = self.fault
        config = self.work / "config.json"
        config.write_text(
            json.dumps(chrome_harness.with_ai_choice(self.config)), encoding="utf-8"
        )
        self.config_path = config
        sway_config = self.work / "sway.conf"
        sway_config.write_text(SWAY_CONFIG, encoding="utf-8")
        sway = subprocess.Popen(
            ["sway", "--config", str(sway_config)],
            env={
                **env,
                "WLR_BACKENDS": "headless",
                "WLR_HEADLESS_OUTPUTS": "1",
                "WLR_LIBINPUT_NO_DEVICES": "1",
                "WLR_RENDERER": "pixman",
            },
            stdout=subprocess.DEVNULL,
            stderr=(self.work / "sway.err").open("wb"),
        )
        self.procs.append(sway)

        def sway_ready():
            if sway.poll() is not None:
                raise Fail(
                    f"sway exited: {(self.work / 'sway.err').read_text(errors='replace')[-300:]}"
                )
            ipc = sorted(runtime.glob("sway-ipc.*.sock"))
            displays = sorted(
                p.name
                for p in runtime.glob("wayland-*")
                if not p.name.endswith(".lock")
            )
            return (ipc[0], displays[0]) if ipc and displays else None

        ipc, display = until(sway_ready, "sway's sockets", 20)
        env["SWAYSOCK"], env["WAYLAND_DISPLAY"] = str(ipc), display
        self.env = env
        # Imported here so U1 to U11 run on a machine without python-pywayland.
        from virtual_pointer import VirtualPointer

        self.pointer = VirtualPointer(runtime / display, self.pw, self.ph)
        sock = self.work / "window.sock"
        self.error_file = self.work / "window.err"
        window = subprocess.Popen(
            [
                str(self.app),
                "--socket",
                str(sock),
                "--config",
                str(config),
                "--size",
                f"{chrome_harness.LOGICAL_W}x{chrome_harness.LOGICAL_H}",
            ],
            env=env,
            cwd=str(home),
            stdout=subprocess.DEVNULL,
            stderr=self.error_file.open("wb"),
        )
        self.procs.append(window)
        self.process = window

        def socket_ready():
            if window.poll() is not None:
                raise Fail(f"window exited: {self.errors()[-300:]}")
            return sock.exists()

        until(socket_ready, "window socket", 40)
        rect = until(self.sway_rect, "the window in sway's tree", 40)
        if rect[:2] != [0, 0]:
            raise Fail(f"sway placed the window at {rect}, want its corner at (0, 0)")
        self.wid = None
        self.owner = Conn(sock)
        self.owner.call(3, "auth", token=Path(str(sock) + ".owner").read_text().strip())
        self.server = self.owner.call(3, "hello").get("server_pid")
        until(lambda: self.owner.call(1, "list_tabs")["tabs"], "first pane", 20)
        time.sleep(2)
        self.focus_window()
        self.away()

    def swaymsg(self, *args):
        return subprocess.run(
            ["swaymsg", *args], env=self.env, check=True, capture_output=True, text=True
        ).stdout

    def sway_rect(self):
        """The window's [x, y, width, height] on the output, or None while sway has no window of its process."""

        def find(node):
            if node.get("pid") == self.process.pid:
                r = node["rect"]
                return [r["x"], r["y"], r["width"], r["height"]]
            for child in node.get("nodes", []) + node.get("floating_nodes", []):
                found = find(child)
                if found:
                    return found
            return None

        return find(json.loads(self.swaymsg("-t", "get_tree")))

    def x(self, *args):
        raise Fail(f"xdotool {args[0] if args else ''} on Wayland")

    def focus_window(self, tries=5):
        self.swaymsg(f"[pid={self.process.pid}] focus")

    def key(self, *keys):
        """Presses each xdotool-style key name ("ctrl+shift+w", "Return") through wtype."""
        for name in keys:
            *mods, key = name.split("+")
            mods = [
                "ctrl" if m.lower() in ("ctrl", "control") else m.lower() for m in mods
            ]
            command = ["wtype", "-s", WTYPE_SETTLE_MS]
            for mod in mods:
                command += ["-M", mod]
            command += ["-k", key]
            for mod in reversed(mods):
                command += ["-m", mod]
            subprocess.run(command, env=self.env, check=True)
            time.sleep(0.15)

    def type(self, text):
        subprocess.run(
            ["wtype", "-s", WTYPE_SETTLE_MS, "-d", "25", "--", text],
            env=self.env,
            check=True,
        )

    def move(self, x, y):
        self.pointer.move(x, y)

    def click_box(self, box):
        x, y, w, h = box
        self.move(x + w / 2, y + h / 2)
        time.sleep(0.15)
        self.pointer.click()
        time.sleep(0.3)

    def close(self):
        pointer = getattr(self, "pointer", None)
        if pointer is not None:
            self.pointer = None
            # sway may already be gone; the processes still stop below.
            with contextlib.suppress(Exception):
                pointer.close()
        super().close()

    def close_request(self):
        """What a compositor's close does: xdg_toplevel close to the window."""
        self.swaymsg(f"[pid={self.process.pid}] kill")


class Unsaved:
    """A window with edit.txt (and, with `two`, two.txt) open beside the only terminal; `typed` puts TYPED into each;
    `wayland` starts it on Wayland (WaylandWindow) instead of X11."""

    def __init__(self, settings, two=False, typed=True, wayland=False):
        self.work = Path(tempfile.mkdtemp(prefix="boltty-close-"))
        env = {"SHELL": "/bin/bash", "PATH": "/usr/bin:/bin"}
        kind = WaylandWindow if wayland else SideWindow
        self.win = kind(self.work, APP, settings, fault=FAULT, extra_env=env, keep=KEEP)
        until(lambda: self.win.screen("main-window"), "the window draws", 20)
        hih = self.win.work / "home/HIH"
        self.path = hih / "edit.txt"
        self.two = hih / "two.txt"
        self.path.write_text(BEFORE)
        self.two.write_text(BEFORE)
        self.open_file("edit.txt", typed)
        if two:
            self.open_file("two.txt", typed)

    def close(self):
        try:
            self.win.close()
        finally:
            if not KEEP:
                shutil.rmtree(self.work, ignore_errors=True)

    # the record

    def controls(self):
        return (self.win.screen("main-window") or {}).get("controls", [])

    def control(self, label, kind=None):
        return next(
            (
                c
                for c in self.controls()
                if c.get("label") == label and (kind is None or c.get("kind") == kind)
            ),
            None,
        )

    def notice(self):
        line = self.win.landmark_lines("close-notice").get(0)
        return line if drawn(line) else None

    def question(self):
        labels = {c.get("label") for c in self.controls() if c.get("kind") == "button"}
        return {"Save", "Don't save", "Cancel"} <= labels

    def editor_line(self):
        for line in self.win.landmark_lines("editor-text").values():
            if drawn(line):
                lines = line.get("lines") or []
                return lines[0] if lines else None
        return None

    def unsaved(self):
        return any(
            drawn(line) and line.get("unsaved")
            for line in self.win.landmark_lines("editor-tab").values()
        )

    def editor_shown(self):
        return any(
            drawn(line) for line in self.win.landmark_lines("editor-pane").values()
        )

    def running(self):
        return self.win.process.poll() is None

    def ended(self, seconds):
        try:
            return self.win.process.wait(timeout=seconds)
        except subprocess.TimeoutExpired:
            return None

    # actions

    def open_file(self, name, typed):
        self.open_from_tree(name)
        until(self.editor_shown, "the editor pane", 10)
        time.sleep(1.0)
        if typed:
            self.win.type(TYPED)
            until(self.unsaved, "the unsaved dot", 10)
            time.sleep(0.5)

    def open_from_tree(self, name):
        row = until(
            lambda: next(
                (
                    c
                    for c in self.controls()
                    if c.get("label") == name and c.get("kind") == "list-row"
                ),
                None,
            ),
            f"{name} in the Files tree",
            20,
        )
        self.win.away()
        self.win.click_box(row["box"])

    def focus_terminal(self):
        box = self.win.landmark_box("pane", 0)
        if not box or box == [0, 0, 0, 0]:
            raise Fail("no terminal pane landmark")
        self.win.click_box(box)

    def send_shell(self, text):
        data = base64.b64encode(text.encode()).decode()
        self.win.owner.call(3, "input", tab_id=self.win.pane_of(0), data=data)

    def wm_close(self):
        if isinstance(self.win, WaylandWindow):
            self.win.close_request()
            return
        send_protocol(self.win.env["DISPLAY"], int(self.win.wid), b"WM_DELETE_WINDOW")

    def press(self, label):
        button = wait(lambda: self.control(label, "button"), ASKED_SECONDS)
        if button is None:
            raise Fail(f"no {label!r} button")
        self.win.click_box(button["box"])

    def asks(self, text, files=("edit.txt",)):
        """What is wrong with the window's answer to a close it must stop (the module docstring's "asks")."""
        wrong = []
        notice = wait(self.notice, ASKED_SECONDS)
        if not notice:
            wrong.append("no close-notice within 2 s")
        elif notice.get("text") != text:
            wrong.append(f"close-notice {notice.get('text')!r}, want {text!r}")
        if notice and not self.question():
            show = self.control("Show", "button")
            if show:
                self.win.click_box(show["box"])
        if not wait(self.question, ASKED_SECONDS):
            wrong.append("no Save / Don't save / Cancel question")
        time.sleep(max(0.0, STAYS_SECONDS - 2 * ASKED_SECONDS))
        if not self.running():
            wrong.append(f"the window ended (status {self.win.process.returncode})")
            return wrong
        for path in (self.path, self.two)[: len(files)]:
            if path.read_text() != BEFORE:
                wrong.append(f"{path.name} on disk changed to {path.read_text()!r}")
        if not self.unsaved() or not (self.editor_line() or "").startswith(
            "kept-me-7391"
        ):
            wrong.append(
                f"the editor is not unsaved with the typed text (line 1 {self.editor_line()!r})"
            )
        bad = [
            c.get("label")
            for c in self.controls()
            if any(
                word in (c.get("label") or "")
                for word in ("Discard all", "Close anyway")
            )
        ]
        if bad:
            wrong.append(f"controls that discard everything: {bad}")
        return wrong

    def terminal_alive(self):
        """Whether the only terminal still runs a shell that answers."""
        try:
            pane = self.win.pane_of(0)
        except (Fail, IndexError, KeyError):
            return False
        before = self.win.pane_text(pane).count("u-alive")
        self.send_shell("echo u-alive\n")
        return bool(
            wait(lambda: self.win.pane_text(pane).count("u-alive") >= before + 2, 3)
        )


def send_protocol(display_name, window, protocol):
    """Sends WM_PROTOCOLS naming `protocol` to `window`, as a window manager does for its close button or key."""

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

    class Event(ctypes.Union):
        _fields_ = [("client", ClientMessage), ("pad", ctypes.c_long * 24)]

    x11 = ctypes.CDLL("libX11.so.6")
    x11.XOpenDisplay.restype = ctypes.c_void_p
    x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
    x11.XInternAtom.restype = ctypes.c_ulong
    x11.XInternAtom.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_int]
    x11.XSendEvent.argtypes = [
        ctypes.c_void_p,
        ctypes.c_ulong,
        ctypes.c_int,
        ctypes.c_long,
        ctypes.c_void_p,
    ]
    x11.XFlush.argtypes = [ctypes.c_void_p]
    x11.XCloseDisplay.argtypes = [ctypes.c_void_p]
    display = x11.XOpenDisplay(display_name.encode())
    if not display:
        raise Fail(f"cannot open display {display_name}")
    event = Event()
    event.client.type = 33  # ClientMessage
    event.client.window = window
    event.client.message_type = x11.XInternAtom(display, b"WM_PROTOCOLS", 0)
    event.client.format = 32
    event.client.data[0] = x11.XInternAtom(display, protocol, 0)
    if not x11.XSendEvent(display, window, 0, 0, ctypes.byref(event)):
        raise Fail("XSendEvent failed")
    x11.XFlush(display)
    x11.XCloseDisplay(display)


def one(number, settings, run, **opened):
    """Runs check `number` in a fresh window; `run` returns the list of what was wrong."""
    if number not in chosen():
        return
    window = None
    try:
        window = Unsaved(settings, **opened)
        wrong = run(window)
    except (
        Fail,
        KeyError,
        IndexError,
        TypeError,
        ValueError,
        OSError,
        subprocess.CalledProcessError,
    ) as error:
        wrong = [f"stopped: {error}"]
    finally:
        if window is not None:
            window.close()
    check(number, not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- the checks


def cancel_keeps_terminal(w, text, act):
    act(w)
    wrong = w.asks(text)
    if wrong and not w.running():
        return wrong
    pane = w.win.pane_of(0)
    w.press("Cancel")
    time.sleep(1.0)
    if not w.running():
        return [*wrong, "the window ended after Cancel"]
    if w.win.pane_of(0) != pane or not w.terminal_alive():
        wrong.append("after Cancel the terminal is not the same running shell")
    if not w.unsaved():
        wrong.append("after Cancel the editor is no longer unsaved")
    return wrong


def u1(w):
    w.wm_close()
    wrong = w.asks(WINDOW_TEXT.format("edit.txt", "has"))
    if w.running():
        w.press("Cancel")
        time.sleep(1.0)
        if not w.running() or not w.unsaved() or not w.terminal_alive():
            wrong.append(
                "after Cancel the window, the editor or the terminal did not stay"
            )
    return wrong


def close_tab_button(w):
    button = None
    for _ in range(2):
        rows = [
            c
            for c in w.controls()
            if c.get("kind") == "list-row" and c.get("group") == "side-tabs" and c.get("label") == "HIH"
        ]
        if rows:
            x, y, width, height = rows[0]["box"]
            w.win.move(x + width / 2, y + height / 2)
            time.sleep(0.4)
        button = w.control("Close HIH")
        if button:
            break
    if button is None:
        raise Fail(
            f"no 'Close HIH' control (labels {[c.get('label') for c in w.controls()][:40]})"
        )
    w.win.click_box(button["box"])


def close_key(w):
    w.focus_terminal()
    w.win.key("ctrl+shift+w")


def palette_close(w):
    w.focus_terminal()
    w.win.key("ctrl+shift+p")
    time.sleep(0.5)
    w.win.type("Close pane")
    time.sleep(0.5)
    w.win.key("Return")


def ended_route(w, eof):
    before = set(w.win.panes())
    w.send_shell("\x04" if eof else "exit\n")
    wrong = w.asks(ENDED_TEXT.format("edit.txt"))
    if not w.running():
        return wrong
    if not w.editor_shown():
        wrong.append("the window does not stay on the editor")
    w.press("Cancel")

    def new_shell():
        # A pane that was not there before the shell ended: the ended one must not count as the new shell.
        try:
            return any(
                w.win.cwd(pane).endswith("/HIH") for pane in set(w.win.panes()) - before
            )
        except (Fail, IndexError, KeyError):
            return False

    if not wait(new_shell, 3):
        wrong.append("after Cancel no new shell in ~/HIH within 3 s")
    if not w.unsaved() or not w.editor_shown():
        wrong.append("after Cancel the editor is gone or no longer unsaved")
    return wrong


def u8():
    wrong = []

    def dont_save(w):
        w.wm_close()
        if w.control("Show", "button") and not w.question():
            w.press("Show")
        w.press("Don't save")
        status = w.ended(ENDS_SECONDS)
        problems = []
        if status != 0:
            problems.append(
                f"(a) Don't save: window status {status}, want 0 within 5 s"
            )
        if w.path.read_text() != BEFORE:
            problems.append("(a) Don't save changed the disk")
        return problems

    def save(w):
        close_key(w)
        wait(w.notice, ASKED_SECONDS)
        if w.control("Show", "button") and not w.question():
            w.press("Show")
        w.press("Save")
        status = w.ended(ENDS_SECONDS)
        problems = []
        first = w.path.read_text().splitlines()[0] if w.path.read_text() else ""
        if first != "kept-me-7391 alpha":
            problems.append(
                f"(b) Save: line 1 on disk {first!r}, want 'kept-me-7391 alpha'"
            )
        if status is None:
            problems.append("(b) Save: the window still runs 5 s later")
        return problems

    def both(w):
        problems = []
        w.wm_close()
        notice = wait(w.notice, ASKED_SECONDS)
        want = WINDOW_TEXT.format("edit.txt, two.txt", "have")
        if not notice or notice.get("text") != want:
            problems.append(
                f"(c) notice {notice and notice.get('text')!r}, want {want!r}"
            )
        if not w.question():
            w.press("Show")
        w.press("Save")
        time.sleep(1.0)
        if not w.running():
            return [*problems, "(c) the window closed after the first answer"]
        if not wait(w.question, ASKED_SECONDS):
            show = w.control("Show", "button")
            if show:
                w.win.click_box(show["box"])
        if not wait(w.question, ASKED_SECONDS):
            return [*problems, "(c) no question for the second file"]
        w.press("Don't save")
        if w.ended(ENDS_SECONDS) is None:
            problems.append("(c) the window still runs after both answers")
        saved = [p.name for p in (w.path, w.two) if p.read_text() != BEFORE]
        if len(saved) != 1:
            problems.append(f"(c) files changed on disk: {saved}, want exactly one")
        return problems

    for run, opened in ((dont_save, {}), (save, {}), (both, {"two": True})):
        window = None
        try:
            window = Unsaved(config(), **opened)
            wrong += run(window)
        except (Fail, KeyError, IndexError, TypeError, ValueError, OSError) as error:
            wrong.append(f"stopped: {error}")
        finally:
            if window is not None:
                window.close()
    check("U8", not wrong, "; ".join(wrong))


def u9(w):
    wrong = []
    w.win.new_tab()
    space = w.win.workspace()
    w.win.owner.call(
        3, "workspace_set", revision=space["revision"], groups=space["groups"], active=0
    )
    time.sleep(1.0)
    close_key(w)
    time.sleep(ASKED_SECONDS)
    if w.notice():
        wrong.append(
            f"a close-notice for a terminal that is not the last: {w.notice().get('text')!r}"
        )
    if not w.running():
        return [*wrong, "the window ended"]
    if len(w.win.workspace()["groups"]) != 1:
        wrong.append(
            f"{len(w.win.workspace()['groups'])} tabs after closing one of two, want 1"
        )
    if not wait(lambda: w.editor_shown() and w.unsaved(), ASKED_SECONDS):
        wrong.append("the unsaved editor is not drawn beside the remaining tab")
    return wrong


def u11(w):
    w.wm_close()
    status = w.ended(ENDS_SECONDS)
    wrong = []
    if status is None:
        wrong.append("a saved editor: the window still runs 5 s after WM_DELETE_WINDOW")
    seen = [
        line
        for line in w.win.records()
        if line.get("name") == "close-notice" and drawn(line)
    ]
    if seen:
        wrong.append("a close-notice showed for a saved editor")
    return wrong


def parent_of(pid):
    try:
        stat = Path(f"/proc/{pid}/stat").read_text()
    except OSError:
        return None
    # The command name in brackets may hold spaces; the fields after its ")" are fixed.
    return int(stat.rsplit(")", 1)[1].split()[1])


def argv_of(pid):
    try:
        return Path(f"/proc/{pid}/cmdline").read_bytes().split(b"\0")[:-1]
    except OSError:
        return None


def sleep_under(server):
    """The pid of a `sleep 600` that has the session server `server` among its ancestors, or None."""
    for entry in Path("/proc").iterdir():
        if not entry.name.isdigit() or argv_of(entry.name) != SLEEP_ARGV:
            continue
        pid = int(entry.name)
        while pid and pid > 1:
            if pid == server:
                return int(entry.name)
            pid = parent_of(pid)
    return None


def start_sleep(w):
    w.focus_terminal()
    w.send_shell("sleep 600\n")
    pid = wait(lambda: sleep_under(w.win.server), 3)
    if not pid:
        raise Fail("setup: no `sleep 600` under the session server within 3 s")
    return pid


def command_buttons(w):
    """The labels of "Keep it" and "Close pane" buttons drawn now."""
    return [
        c.get("label")
        for c in w.controls()
        if c.get("kind") == "button" and c.get("label") in COMMAND_BUTTONS
    ]


def command_card(w):
    line = w.win.landmark_lines("close-question").get(0)
    return line if drawn(line) else None


def inside(box, outer):
    x, y, width, height = box
    ox, oy, owidth, oheight = outer
    return (
        ox <= x and oy <= y and x + width <= ox + owidth and y + height <= oy + oheight
    )


def show_file_question(w):
    if not w.question():
        show = w.control("Show", "button")
        if show:
            w.win.click_box(show["box"])
    return wait(w.question, ASKED_SECONDS)


def u13_keep(w):
    pid = start_sleep(w)
    pane = w.win.pane_of(0)
    wrong = []
    close_key(w)
    notice = wait(w.notice, ASKED_SECONDS)
    want = LAST_TEXT.format("edit.txt")
    if not notice or notice.get("text") != want:
        wrong.append(
            f"(a) close-notice {notice and notice.get('text')!r}, want {want!r}"
        )
    early = command_buttons(w)
    if not w.running():
        return [*wrong, "(a) the window ended"]
    if not show_file_question(w):
        return [*wrong, "(b) no Save / Don't save / Cancel question"]
    early += command_buttons(w)
    if early:
        wrong.append(f"(a) {sorted(set(early))} drawn before the file was answered")
    w.press("Don't save")
    card = wait(lambda: command_card(w), ASKED_SECONDS)
    if not card:
        return [*wrong, "(b) no close-question within 2 s of Don't save"]
    in_card = sorted(
        c.get("label")
        for c in w.controls()
        if c.get("kind") == "button" and c.get("box") and inside(c["box"], card["box"])
    )
    if in_card != sorted(COMMAND_BUTTONS):
        wrong.append(
            f"(b) close-question buttons {in_card}, want {sorted(COMMAND_BUTTONS)}"
        )
    words = f"{card.get('title') or ''} {card.get('text') or ''}"
    for part in (COMMAND_TITLE, LAST_PANE_TEXT):
        if part not in words:
            wrong.append(f"(b) close-question title and text {words!r} lack {part!r}")
    rows = card.get("rows")
    if not (
        isinstance(rows, list)
        and len(rows) == 1
        and str(rows[0]).split(" \u00b7 ", 1)[0] == "sleep 600"
    ):
        wrong.append(
            f"(b) close-question rows {rows!r}, want one row named exactly 'sleep 600'"
        )
    if not w.running():
        return [*wrong, "(b) the window ended"]
    if w.path.read_text() != BEFORE:
        wrong.append(f"(b) edit.txt on disk changed to {w.path.read_text()!r}")
    w.press("Keep it")
    time.sleep(3.0)
    if not w.running():
        return [*wrong, "(c) the window ended after Keep it"]
    groups = w.win.workspace()["groups"]
    if len(groups) != 1 or w.win.pane_of(0) != pane:
        wrong.append(
            f"(c) {len(groups)} tabs, focused pane {w.win.pane_of(0)}, want one tab with pane {pane}"
        )
    if argv_of(pid) != SLEEP_ARGV:
        wrong.append(f"(c) the sleep (pid {pid}) is gone")
    if w.notice() or w.question() or command_card(w):
        wrong.append("(c) a close-notice or question is still drawn")
    if w.path.read_text() != BEFORE:
        wrong.append(f"(c) edit.txt on disk changed to {w.path.read_text()!r}")
    if w.unsaved():
        wrong.append("(c) an editor tab is still unsaved after Don't save")
    return wrong


def u13_cancel(w):
    pid = start_sleep(w)
    wrong = []
    close_key(w)
    wait(w.notice, ASKED_SECONDS)
    if not w.running():
        return ["(d) the window ended"]
    if not show_file_question(w):
        return ["(d) no Save / Don't save / Cancel question"]
    w.press("Cancel")
    seen = wait(lambda: command_buttons(w), ASKED_SECONDS)
    if seen:
        wrong.append(f"(d) {sorted(set(seen))} drawn after Cancel")
    if not w.running():
        return [*wrong, "(d) the window ended after Cancel"]
    if argv_of(pid) != SLEEP_ARGV:
        wrong.append(f"(d) the sleep (pid {pid}) is gone")
    if not w.unsaved() or not (w.editor_line() or "").startswith("kept-me-7391"):
        wrong.append(
            f"(d) the editor is not unsaved with the typed text (line 1 {w.editor_line()!r})"
        )
    return wrong


def u13():
    if "U13" not in chosen():
        return
    wrong = []
    for run in (u13_keep, u13_cancel):
        window = None
        try:
            window = Unsaved(config())
            wrong += run(window)
        except (Fail, KeyError, IndexError, TypeError, ValueError, OSError) as error:
            wrong.append(f"stopped: {error}")
        finally:
            if window is not None:
                window.close()
    check("U13", not wrong, "; ".join(wrong))


def tab_elsewhere(w, merged):
    """U14's step: the only tab goes to another window, by a move or by a merge."""
    call = w.win.owner.call
    pane = w.win.pane_of(0)
    if merged:
        other = call(1, "open_tab", rows=24, cols=80)["tab_id"]
        into = call(3, "tab_move", tab_id=other, window="new")["window"]
        before = set(w.win.panes())
        call(3, "windows_merge", into=into)
    else:
        before = set(w.win.panes())
        call(3, "tab_move", tab_id=pane, window="new")
    wrong = w.asks(GONE_TEXT.format("edit.txt"))
    if wrong:
        return wrong
    w.press("Cancel")
    if not wait(lambda: any(w.win.cwd(new).endswith("/HIH") for new in set(w.win.panes()) - before), 3):
        wrong.append("after Cancel no new shell in ~/HIH within 3 s")
    if not w.unsaved() or not w.editor_shown():
        wrong.append("after Cancel the editor is gone or no longer unsaved")
    if pane not in w.win.panes():
        wrong.append("the tab that left was closed")
    return wrong


def u14():
    if "U14" not in chosen():
        return
    wrong = []
    for merged, name in ((False, "move"), (True, "merge")):
        w = Unsaved(config())
        try:
            wrong += [f"{name}: {why}" for why in tab_elsewhere(w, merged)]
        except (Fail, KeyError, IndexError, OSError, ValueError) as error:
            wrong.append(f"{name}: stopped: {error}")
        finally:
            w.close()
    check("U14", not wrong, "; ".join(wrong))


def u12():
    if "U12" not in chosen():
        return
    missing = [tool for tool in ("sway", "swaymsg", "wtype") if not shutil.which(tool)]
    if importlib.util.find_spec("pywayland") is None:
        missing.append("python-pywayland")
    protocols = subprocess.run(
        ["pkg-config", "--exists", "wlr-protocols"], check=False
    ).returncode
    if protocols != 0:
        missing.append("wlr-protocols")
    if missing:
        skip("U12", f"{', '.join(missing)} not installed")
        return
    one("U12", config(), u1, wayland=True)


def main():
    if unknown := [number for number in sorted(ONLY) if number not in NAMES]:
        print(f"no such check: {', '.join(unknown)}; the checks are {', '.join(NAMES)}", file=sys.stderr)
        return 2
    if FAULT and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    last = LAST_TEXT.format("edit.txt")
    one("U1", config(), u1)
    one(
        "U2",
        config("horizontal"),
        lambda w: cancel_keeps_terminal(w, last, close_tab_button),
    )
    one(
        "U3",
        config("vertical"),
        lambda w: cancel_keeps_terminal(w, last, close_tab_button),
    )
    one("U4", config(), lambda w: cancel_keeps_terminal(w, last, close_key))
    one("U5", config(), lambda w: cancel_keeps_terminal(w, last, palette_close))
    one("U6", config(), lambda w: ended_route(w, eof=False))
    one("U7", config(), lambda w: ended_route(w, eof=True))
    if "U8" in chosen():
        u8()
    one("U9", config(), u9)
    one(
        "U10",
        config(ask_before_closing=False),
        lambda w: cancel_keeps_terminal(w, last, close_key),
    )
    one("U11", config(), u11, typed=False)
    u12()
    u13()
    u14()
    for number in chosen():
        if number not in results:
            check(number, False, "not run")
    passed = all(results.get(n) is not False for n in chosen()) and any(
        results.get(n) for n in chosen()
    )
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
