#!/usr/bin/env python3
"""Gate for the help panel in its own window: the panel (Ctrl+Shift+H, Boltty's own model) leaves its column beside the
pane for an OS window of its own and comes back, with the same conversation, live both ways.

Usage: gate_help_window.py [--app PATH] [--fault NAME] [--only H1,H2] [--keep]

Runs boltty (--app, else $BOLTTY_BIN, else target/release/boltty) on a real window (gate_ai_help.AiWindow) against the
fake model server, on an Xvfb of 2400 x 1200 with mini_wm.py as its window manager, so that a request to bring a
window to the front (_NET_ACTIVE_WINDOW) has its real effect: the window is raised and gets the keyboard. The help
window is the window process's second visible X window; the gate moves it to x 1250, beside the main window.
The record contract is in the module's CONTRACT below; each check's expected values were fixed before the build.

Checks (each prints "PASS Hn name" or "FAIL Hn name: why"):

  H1  offered      The palette lists "Open in its own window", enabled. With the panel open its header holds an
                   icon-button "Open in its own window" in group help-panel, enabled. Picking the palette row with the
                   panel closed opens the help window (a second visible X window of the process) within 3 s.
  H2  leaves the   The header button: within 3 s the help window shows, the main window's help-panel is absent and
      column       its first pane is at least 356 px wider than with the panel docked (the 360 px column given back);
                   the help window draws help-panel and help-window (window "help") and its screen help-window.
  H3  same thread  The docked panel answers "hw-first question" (scenario explain); in the help window the rows' (role,
                   text) are exactly those of the docked panel; "hw-second question" asked in the help window adds a
                   user and an assistant row there, and the model's request body holds both questions.
  H4  window to    In the help window, the second card's "Put in input": within 2 s the main window's command-input
      main         has mode shell and text "cargo build -j 8"; 3 s later the pane has no new command block.
  H5  main to      With the help window open, "echo ok" runs in the pane and its block's Ask about this is used in the
      window       main window: within 2 s the help window has the keyboard (X focus) and its help-composer is focused;
                   Enter sends a message whose row (window "help") has sent "Output of echo ok". A new tab: within 2 s
                   the help window's rows hold no "Output of echo ok" (the new pane's own thread); back on the first
                   tab they hold it again.
  H6  Ctrl+Shift+H With the help window open and the main window holding the keyboard, Ctrl+Shift+H: within 2 s the X
                   focus is on the help window, which is still shown, and the main window's help-panel stays absent.
  H7  Put back     After one answer, the help window's "Put back": within 2 s the help window is gone, the main
                   window's help-panel shows, 360 px wide (+-1), with the same rows as the help window had.
  H8  close        After one answer, WM_DELETE_WINDOW on the help window: within 2 s it is gone, the window process
                   still runs and the main window's help-panel is absent; then Ctrl+Shift+H shows the docked panel
                   within 3 s with the same rows.
  H9  stays safe   In the help window: after the pane printed $FIXTURE_API_KEY, a question's user row has sent "Last 50
                   lines of this pane" and hidden "1 secret hidden from the model"; no request body holds the secret's
                   value; the answer's row has model "local-fast"; no help-window control in a help- group has "Run" in
                   its label; every card button clicked once: 3 s later no new command block.
  H10 AI off       AI features off (post_ai): the palette has no "Open in its own window" and Ctrl+Shift+H opens
                   neither the panel nor a window. AI on with the help window open, then v4 post_ai {enabled: true}:
                   within 2 s the help window is gone and no help-* landmark is drawn in either window.
  H11 remote       A remote window (scripts/remote's rig, host "gate"): its palette row "Open in its own window" is
                   disabled with tooltip "The help panel is not in remote windows yet."; Enter on it opens no second
                   window of that process (checked 2 s later).
  H12 look         corner_roundness round and theme dark: every control of the help-window screen has the radius the
                   Corner roundness table gives its kind at Round (8 -> 12, 6 -> 9; switches and sliders half their
                   height). The body's background 3 px below the header, 3 px in from the left, matches the docked
                   panel's same point within 3 per channel; with theme light written to the settings file while the
                   help window is open, within 2 s it matches the docked panel's point in light.
  H13 size         The help window resized to 520 x 640: Put back and open again, it is 520 x 640 (+-2); closed and the
                   window process restarted on the same server, opened again, it is still 520 x 640 (+-2).
  H14 frames       The help-window landmark's frames count: idle with the keyboard, no frame in 2 s; idle without
                   the keyboard (X focus none), no frame in 2 s. The pointer onto "Put back": with animations off at
                   most 2 frames in the next 0.4 s; with animations on at least 3; in both, no frame in the 2 s after
                   the first 1 s.
  H15 apart        The help window idle (open, placed, the keyboard on the main window, 3 s settled) while the main
                   window changes: in the pane, a git repository is made and a command prints a line and adds a file
                   five times, 0.4 s apart, then ends (its block is listed within 6 s). The help-window landmark's
                   frames count is the same before the command and 2 s after its block is listed: 0 frames.
  H16-H18 title    The docked panel at its default 360 px, Ctrl+Shift+H; the answering model's id set in the
                   config (the first model's) to "m1" (H16), "qwen3-8b-instruct" (H17) and "qwen3-coder-30b-a3b-
                   instruct-2507-unsloth-dynamic-gguf-q4" (H18). The help-model landmark (the name as drawn: text =
                   the full name, box, lines = the lines it takes, text_width = the whole text's shaped width): within
                   3 s of the panel opening its lines is 1; its box lies inside help-header vertically; its right edge
                   is at or left of the left edge of the leftmost help-panel control in the header band; and when
                   text_width fits between the box's left edge and that control, the box is at least text_width - 1
                   wide (the name drawn whole when it fits).

Planted faults (BOLTTY_CONTROL_FAULT, a build with control-faults; the run ends with "fault run: failed checks [...]"
and the check named must be among them):

  helpwin-no-button H1, helpwin-stays-docked H2, helpwin-new-thread H3, helpwin-put-lost H4,
  helpwin-not-following H5, helpwin-hotkey-docks H6, helpwin-putback-loses H7, helpwin-close-clears H8,
  helpwin-unmasked H9, helpwin-survives-postai H10, helpwin-remote-opens H11, helpwin-own-theme H12,
  helpwin-square-corners H12, helpwin-size-forgotten H13, helpwin-redraws H14, helpwin-ignores-animations H14,
  helpwin-redraws-with-main H15, help-model-wraps H17 H18 (the model name wraps onto more lines than the header has).

Prints PASS (exit 0) or FAIL (exit 1) last.
"""

import argparse
import json
import os
import signal
import subprocess
import sys
import time
from pathlib import Path

import numpy as np
from PIL import Image

HERE = Path(__file__).resolve().parent
SCRIPTS = HERE.parent
REPO = SCRIPTS.parent
for folder in (SCRIPTS / "ai-help", SCRIPTS / "window-chrome", SCRIPTS / "terminal-pane", SCRIPTS / "remote"):
    sys.path.insert(0, str(folder))
import gate_ai_help as kit
from gate_close_confirm import send_protocol
from pane_gate_kit import PaneWindow

CONTRACT = """
Record (BOLTTY_CONTROL_RECORD), on top of RECORD.md and gate_ai_panel.py's help panel contract:
  - The help window's controls are the screen "help-window" (its own screen line, every control field as on
    main-window, "radius" included).
  - Every landmark line the help window writes has the field "window": "help"; landmarks of the main window have no
    "window" field (or "main"). Boxes are device px from the top-left of the window that draws them.
  - In the help window: help-panel (the panel's whole box), help-header (the header band), help-row, help-card,
    help-composer as in the docked panel; and help-window (index 0, box [0, 0, W, H]) with "frames" (+1 for every
    paint of the help window).
  - The docked panel adds help-header (its header band).
  - While the panel is in its own window the main window writes help-panel absent.
"""
OPEN = "Open in its own window"
PUT_BACK = "Put back"
CARDS = ["sudo pacman -S --needed openssl", "cargo build -j 8"]
HELP_REASON = "The help panel is not in remote windows yet."
SCREEN_SIZE = "2400x1200"
HELP_X = 1250
NAMES = {
    "H1": "offered", "H2": "leaves the column", "H3": "same thread", "H4": "window to main", "H5": "main to window",
    "H6": "Ctrl+Shift+H", "H7": "Put back", "H8": "close", "H9": "stays safe", "H10": "AI off", "H11": "remote",
    "H12": "look", "H13": "size", "H14": "frames", "H15": "apart", "H16": "short title", "H17": "title",
    "H18": "long title",
}
# The Corner roundness table at Round (scripts/settings/gate_corner_roundness.py): kind -> base radius.
KIND_BASE = {
    **dict.fromkeys(("button-small", "button-bar", "button", "button-large", "icon-button", "tab", "field",
                     "list-row", "palette-row", "agent-row", "theme-card"), 8),
    **dict.fromkeys(("chip", "menu-item", "icon-button-inline", "editor-bar-item", "segment"), 6),
}
PILLS = ("switch", "slider")

ARGS = argparse.Namespace(app=None, fault=None, keep=False)


class Fail(Exception):
    """A check ends here with this reason."""


def need(value, why):
    if not value:
        raise Fail(why)
    return value


wait = kit.wait_for


# ---------------------------------------------------------------- the rig


class Rig:
    """An AiWindow on a wide Xvfb with mini_wm.py running; `win` is the window object."""

    def __init__(self, scenario="explain", post_ai=False, replace=None, extra_config=""):
        self.replace = dict(replace or {})
        self.context = HelpWindowContext(scenario, post_ai, self.replace, extra_config)
        self.win = None
        self.wm = None

    def __enter__(self):
        self.win = self.context.__enter__()
        self.win.home = self.win.work / "home"
        self.wm_log = self.win.work / "wm.log"
        self.wm = subprocess.Popen([sys.executable, "-I", str(HERE / "mini_wm.py"), str(self.wm_log)],
                                   env=self.win.env, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                   stderr=subprocess.DEVNULL)
        need(wait(lambda: self.wm_log.exists() and "ready" in self.wm_log.read_text(), 5), "the window manager starts")
        self.win.focus_window()
        return self

    def __exit__(self, *exc):
        try:
            if self.wm is not None and self.wm.poll() is None:
                self.wm.send_signal(signal.SIGTERM)
                self.wm.wait(5)
        finally:
            self.context.__exit__(*exc)
        return False

    # ------------------------------------------------------------ X windows

    def pid(self):
        return self.win.process.pid

    def visible(self):
        found = subprocess.run(["xdotool", "search", "--onlyvisible", "--pid", str(self.pid())], env=self.win.env,
                               capture_output=True, text=True, check=False).stdout.split()
        return [int(w) for w in found]

    def help_wid(self):
        """The help window's X id: the process's visible window that is not the main window, or None."""
        others = [w for w in self.visible() if w != int(self.win.wid)]
        return others[0] if others else None

    def geometry(self, wid):
        out = subprocess.run(["xdotool", "getwindowgeometry", "--shell", str(wid)], env=self.win.env,
                             capture_output=True, text=True, check=False).stdout
        values = dict(line.split("=", 1) for line in out.split() if "=" in line)
        return {k: int(v) for k, v in values.items() if v.lstrip("-").isdigit()}

    def focused(self):
        out = subprocess.run(["xdotool", "getwindowfocus"], env=self.win.env, capture_output=True, text=True,
                             check=False).stdout.strip()
        return int(out) if out.isdigit() else None

    def place(self, wid):
        """Moves the help window beside the main window, so the two never overlap."""
        self.win.x("windowmove", "--sync", str(wid), str(HELP_X), "0")
        time.sleep(0.8)

    def focus(self, wid):
        self.win.x("windowfocus", "--sync", str(wid))
        time.sleep(0.4)

    def click_in(self, wid, box):
        x, y, w, h = box
        self.win.x("mousemove", "--window", str(wid), str(int(x + w / 2)), str(int(y + h / 2)))
        time.sleep(0.15)
        self.win.x("click", "1")
        time.sleep(0.4)

    def grab(self, x, y, w, h):
        """The display's pixels in the box, as an array of rows of RGB."""
        path = self.win.work / "grab.png"
        subprocess.run(["ffmpeg", "-loglevel", "error", "-y", "-f", "x11grab", "-draw_mouse", "0", "-video_size",
                        f"{w}x{h}", "-i", f"{self.win.env['DISPLAY']}+{x},{y}", "-frames:v", "1", str(path)],
                       env=self.win.env, check=True, stdin=subprocess.DEVNULL)
        image = np.asarray(Image.open(path).convert("RGB")).astype(int)
        path.unlink()
        return image

    # ------------------------------------------------------------ the record

    def marks(self, name, where="main"):
        latest = {}
        for line in self.win.records():
            if (line.get("record") == "landmark" and line.get("name") == name
                    and (line.get("window") or "main") == where):
                latest[line.get("index", 0)] = line
        return [latest[i] for i in sorted(latest) if kit.present(latest[i])]

    def mark(self, name, where="main"):
        lines = self.marks(name, where)
        return lines[0] if lines else {}

    def controls(self, screen):
        return (self.win.screen(screen) or {}).get("controls", [])

    def control(self, screen, label, group=None):
        return next((c for c in self.controls(screen) if c.get("label") == label
                     and (group is None or c.get("group") == group)), None)

    def rows(self, where):
        return [(r.get("role"), r.get("text")) for r in self.marks("help-row", where)]

    def assistant_rows(self, where):
        return [r for r in self.marks("help-row", where) if r.get("role") == "assistant"]

    # ------------------------------------------------------------ the panel

    def open_docked(self):
        self.focus(self.win.wid)
        if not self.mark("help-panel"):
            self.win.key("ctrl+shift+h")
        need(wait(lambda: self.mark("help-panel"), 3), "the docked panel did not open within 3 s of Ctrl+Shift+H")
        time.sleep(0.5)

    def ask(self, question, where="main", wid=None):
        """Asks in the composer of the panel `where` and waits for one more answer row there."""
        before = len(self.assistant_rows(where))
        composer = need(self.mark("help-composer", where), f"no help-composer in the {where} window")
        if where == "help":
            self.focus(wid)
            self.click_in(wid, composer["box"])
        else:
            self.focus(self.win.wid)
            self.win.click_box(composer["box"])
        self.win.type(question)
        self.win.key("Return")
        need(wait(lambda: len(self.assistant_rows(where)) > before, 15), f"no answer to {question!r} ({where})")
        time.sleep(1.0)

    def undock(self):
        """The header button; returns the help window's X id once it shows, placed beside the main window."""
        self.open_docked()
        button = need(self.control("main-window", OPEN, "help-panel"), f"no {OPEN!r} button in the panel's header")
        self.win.click_box(button["box"])
        wid = need(wait(self.help_wid, 3), "no help window within 3 s of the button")
        self.place(wid)
        need(wait(lambda: self.mark("help-window", "help"), 3), "the help window writes no help-window landmark")
        return wid

    def palette_row(self, label):
        self.focus(self.win.wid)
        self.win.key("ctrl+shift+p")
        need(wait(lambda: self.win.screen("palette"), 3), "the palette did not open")
        time.sleep(0.4)
        self.win.type(label)
        row = wait(lambda: self.control("palette", label), 3)
        return row


class HelpWindowContext(kit.AiWindow):
    """AiWindow on the wide display, with text replacements in its settings file (`<animations>false` to true)."""

    def __init__(self, scenario, post_ai, replace, extra_config):
        super().__init__(ARGS.app, scenario=scenario, fault=ARGS.fault, post_ai=post_ai, keep=ARGS.keep,
                         extra_config=extra_config, screen=SCREEN_SIZE)
        self.replace = replace

    def config_file(self, xml):
        write = super().config_file(xml)

        def replaced(work):
            path = write(work)
            text = path.read_text(encoding="utf-8")
            for old, new in self.replace.items():
                text = text.replace(old, new)
            path.write_text(text, encoding="utf-8")
            return path

        return replaced


def blocks(rig):
    return kit.blocks(rig.win)


def set_theme(rig, theme):
    path = Path(rig.win.config_path)
    text = path.read_text(encoding="utf-8")
    text = text.replace("<theme>dark</theme>", f"<theme>{theme}</theme>")
    text = text.replace("<theme>light</theme>", f"<theme>{theme}</theme>")
    path.write_text(text, encoding="utf-8")
    later = time.time() + 1
    os.utime(path, (later, later))


def body_point(rig, where):
    """The panel's empty body 3 px below its header and 3 px in from its left, in that window's device px."""
    header = need(rig.mark("help-header", where), f"no help-header in the {where} window")
    x, y, _, h = header["box"]
    return x + 3, y + h + 3


def body_colour(rig, where, wid=None):
    px, py = body_point(rig, where)
    if where == "help":
        geometry = rig.geometry(wid)
        px, py = px + geometry["X"], py + geometry["Y"]
    return rig.grab(px, py, 1, 1)[0, 0]


def close_enough(a, b, tolerance=3):
    return int(np.abs(np.asarray(a) - np.asarray(b)).max()) <= tolerance


def want_radius(kind, box):
    if kind in PILLS:
        return min(box[2], box[3]) / 2
    base = KIND_BASE.get(kind)
    if base is None:
        return None
    return min(float(int(base * 1.5 + 0.5)), min(box[2], box[3]) / 2)


# ---------------------------------------------------------------- checks


def h1():
    wrong = []
    with Rig() as rig:
        row = rig.palette_row(OPEN)
        if not row:
            wrong.append(f"the palette offers no {OPEN!r}")
        elif row.get("enabled") is False:
            wrong.append(f"the palette row is disabled ({row.get('tooltip')!r})")
        rig.win.key("Escape")
        rig.open_docked()
        button = rig.control("main-window", OPEN, "help-panel")
        if not button or button.get("kind") != "icon-button" or button.get("enabled") is False:
            wrong.append(f"the header's {OPEN!r}: {button}")
        rig.win.key("ctrl+shift+h")
        wait(lambda: not rig.mark("help-panel"), 3)
        if rig.palette_row(OPEN):
            rig.win.key("Return")
            if not wait(rig.help_wid, 3):
                wrong.append("the palette row opened no help window within 3 s")
    return wrong


def h2():
    wrong = []
    with Rig() as rig:
        rig.open_docked()
        docked = need(rig.mark("pane"), "no pane landmark")["box"][2]
        wid = rig.undock()
        if not wait(lambda: not rig.mark("help-panel"), 2):
            wrong.append("the main window still draws help-panel")
        time.sleep(0.5)
        width = (rig.mark("pane") or {"box": [0, 0, 0, 0]})["box"][2]
        if width - docked < 356:
            wrong.append(f"the pane is {width} px wide, {docked} docked: not 356 wider")
        if not rig.mark("help-panel", "help"):
            wrong.append("the help window draws no help-panel")
        if not rig.win.screen("help-window"):
            wrong.append("no help-window screen line")
        if wid not in rig.visible():
            wrong.append("the help window is not visible")
    return wrong


def h3():
    wrong = []
    with Rig() as rig:
        rig.open_docked()
        rig.ask("hw-first question")
        docked = rig.rows("main")
        wid = rig.undock()
        moved = wait(lambda: rig.rows("help") == docked and rig.rows("help"), 3)
        if not moved:
            wrong.append(f"rows in the help window {rig.rows('help')}, docked {docked}")
        count = len(rig.win.model_log.completions())
        rig.ask("hw-second question", "help", wid)
        rows = rig.rows("help")
        if len(rows) != len(docked) + 2 or rows[-2] != ("user", "hw-second question"):
            wrong.append(f"after the second question the help window's rows are {rows}")
        posts = rig.win.model_log.completions()[count:]
        body = json.dumps(posts[-1].get("body")) if posts else ""
        if "hw-first question" not in body or "hw-second question" not in body:
            wrong.append(f"the request does not hold both questions ({len(posts)} requests)")
    return wrong


def h4():
    wrong = []
    with Rig() as rig:
        wid = rig.undock()
        rig.ask("why did the build fail?", "help", wid)
        before = blocks(rig)
        put = rig.control("help-window", "Put in input", "help-card:1")
        if not put:
            return [f"no Put in input for the second card (help-window controls {len(rig.controls('help-window'))})"]
        rig.click_in(wid, put["box"])
        got = wait(lambda: kit.asked_state(rig.win) == ("shell", CARDS[1]), 2)
        if not got:
            wrong.append(f"the main input holds {kit.asked_state(rig.win)}")
        time.sleep(3)
        if blocks(rig) != before:
            wrong.append(f"{blocks(rig) - before} new command blocks")
    return wrong


def h5():
    wrong = []
    with Rig() as rig:
        wid = rig.undock()
        rig.focus(rig.win.wid)
        rig.win.send(0, "echo ok\r")
        time.sleep(1.5)
        rig.focus(rig.win.wid)
        rig.win.key("ctrl+shift+F6")
        button = wait(lambda: rig.control("main-window", "Ask about this", "block-actions"), 3)
        if not button:
            return ["no Ask about this in the block's actions"]
        rig.win.click_box(button["box"])
        if not wait(lambda: rig.focused() == wid, 2):
            wrong.append(f"X focus {rig.focused()}, not the help window {wid}")
        if not wait(lambda: rig.mark("help-composer", "help").get("focused") is True, 2):
            wrong.append("the help window's composer is not focused")
        rig.focus(wid)
        rig.win.key("Return")
        sent = wait(lambda: any(r.get("sent") == "Output of echo ok" for r in rig.marks("help-row", "help")), 10)
        if not sent:
            wrong.append(f"no row sent 'Output of echo ok': {[r.get('sent') for r in rig.marks('help-row', 'help')]}")
        rig.focus(rig.win.wid)
        rig.win.new_tab()
        if not wait(lambda: not any(r.get("sent") == "Output of echo ok" for r in rig.marks("help-row", "help")), 2):
            wrong.append("in a new tab the help window still shows the first pane's thread")
        rig.focus(rig.win.wid)
        rig.win.key("ctrl+Tab")
        if not wait(lambda: any(r.get("sent") == "Output of echo ok" for r in rig.marks("help-row", "help")), 3):
            wrong.append("back on the first tab its thread is not shown")
    return wrong


def h6():
    wrong = []
    with Rig() as rig:
        wid = rig.undock()
        rig.focus(rig.win.wid)
        if rig.focused() != int(rig.win.wid):
            return ["the main window could not be given the keyboard"]
        rig.win.key("ctrl+shift+h")
        if not wait(lambda: rig.focused() == wid, 2):
            wrong.append(f"X focus {rig.focused()} after Ctrl+Shift+H, not the help window {wid}")
        time.sleep(0.5)
        if wid not in rig.visible():
            wrong.append("the help window is gone")
        if rig.mark("help-panel"):
            wrong.append("the main window draws the docked panel")
    return wrong


def h7():
    wrong = []
    with Rig() as rig:
        wid = rig.undock()
        rig.ask("why did the build fail?", "help", wid)
        rows = rig.rows("help")
        button = rig.control("help-window", PUT_BACK)
        if not button:
            return [f"no {PUT_BACK!r} in the help window"]
        rig.click_in(wid, button["box"])
        if not wait(lambda: rig.help_wid() is None, 2):
            wrong.append("the help window is still shown")
        panel = wait(lambda: rig.mark("help-panel"), 2)
        if not panel:
            wrong.append("no docked panel")
        elif abs(panel["box"][2] - 360) > 1:
            wrong.append(f"the docked panel is {panel['box'][2]} wide")
        if not wait(lambda: rig.rows("main") == rows, 2):
            wrong.append(f"docked rows {rig.rows('main')}, the window had {rows}")
    return wrong


def h8():
    wrong = []
    with Rig() as rig:
        wid = rig.undock()
        rig.ask("why did the build fail?", "help", wid)
        rows = rig.rows("help")
        send_protocol(rig.win.env["DISPLAY"], wid, b"WM_DELETE_WINDOW")
        if not wait(lambda: rig.help_wid() is None, 2):
            wrong.append("the help window is still shown")
        if rig.win.process.poll() is not None:
            return wrong + ["the window process ended"]
        if rig.mark("help-panel"):
            wrong.append("closing the help window docked the panel")
        rig.focus(rig.win.wid)
        rig.win.key("ctrl+shift+h")
        if not wait(lambda: rig.mark("help-panel"), 3):
            wrong.append("Ctrl+Shift+H shows no docked panel")
        elif not wait(lambda: rig.rows("main") == rows, 2):
            wrong.append(f"docked rows {rig.rows('main')}, before the close {rows}")
    return wrong


def h9():
    wrong = []
    with Rig() as rig:
        rig.win.send(0, f"printf 'value: %s\\n' \"${kit.OUTPUT_SECRET_NAME}\"\r")
        time.sleep(1.5)
        wid = rig.undock()
        rig.ask("what did that print?", "help", wid)
        user = [r for r in rig.marks("help-row", "help") if r.get("role") == "user"]
        last = user[-1] if user else {}
        if (last.get("sent"), last.get("hidden")) != ("Last 50 lines of this pane", "1 secret hidden from the model"):
            wrong.append(f"sent {last.get('sent')!r}, hidden {last.get('hidden')!r}")
        bodies = [json.dumps(r.get("body")) for r in rig.win.model_log.completions()]
        if any(kit.OUTPUT_SECRET in body for body in bodies):
            wrong.append("a request body holds the secret's value")
        answers = rig.assistant_rows("help")
        if not answers or answers[-1].get("model") != kit.LOCAL:
            wrong.append(f"the answer's model {answers[-1].get('model') if answers else None!r}")
        runs = [c.get("label") for c in rig.controls("help-window")
                if str(c.get("group", "")).startswith("help-") and "Run" in str(c.get("label"))]
        if runs:
            wrong.append(f"help-window controls with Run: {runs}")
        before = blocks(rig)
        for control in [c for c in rig.controls("help-window") if str(c.get("group", "")).startswith("help-card")]:
            rig.click_in(wid, control["box"])
        time.sleep(3)
        if blocks(rig) != before:
            wrong.append(f"{blocks(rig) - before} new command blocks after the card buttons")
    return wrong


def h10():
    wrong = []
    with Rig(post_ai=True) as rig:
        if rig.palette_row(OPEN):
            wrong.append(f"AI off: the palette offers {OPEN!r}")
        rig.win.key("Escape")
        rig.focus(rig.win.wid)
        rig.win.key("ctrl+shift+h")
        time.sleep(1.5)
        if rig.mark("help-panel") or rig.help_wid():
            wrong.append("AI off: Ctrl+Shift+H showed the panel or a window")
    with Rig() as rig:
        rig.undock()
        rig.win.owner.call(4, "post_ai", enabled=True)
        if not wait(lambda: rig.help_wid() is None, 2):
            wrong.append("AI turned off: the help window is still shown")
        time.sleep(0.5)
        drawn = sorted({line.get("name") for line in rig.win.records() if line.get("record") == "landmark"
                        and str(line.get("name", "")).startswith("help-")
                        and (rig.mark(line["name"]) or rig.mark(line["name"], "help"))})
        if drawn:
            wrong.append(f"AI turned off: help landmarks still drawn: {drawn}")
    return wrong


def h11():
    import gate_remote_window as remote  # its rig is needed by this check only

    suite = remote.Suite(argparse.Namespace(app=Path(ARGS.app), server=None, cli=None, fault=ARGS.fault,
                                            keep=ARGS.keep))
    wrong = []
    try:
        b = suite.remote(suite.local(), "gate")
        need(wait(b.connected, 20), "the remote window did not connect to gate")
        b.key("ctrl+shift+p")
        b.type(OPEN)
        row = wait(lambda: remote.control(b, OPEN, "palette"), 5) or {}
        if (row.get("enabled"), row.get("tooltip")) != (False, HELP_REASON):
            wrong.append(f"the row: enabled {row.get('enabled')!r}, tooltip {row.get('tooltip')!r}")
        b.key("Return")
        time.sleep(2)
        found = subprocess.run(["xdotool", "search", "--onlyvisible", "--pid", str(b.pid)], env=b.env,
                               capture_output=True, text=True, check=False).stdout.split()
        if len(found) > 1:
            wrong.append(f"the remote window's process shows {len(found)} windows")
    finally:
        suite.close()
    return wrong


def h12():
    wrong = []
    replace = {"</boltty>": "  <theme>dark</theme>\n  <corner_roundness>round</corner_roundness>\n</boltty>"}
    with Rig(replace=replace) as rig:
        rig.open_docked()
        time.sleep(0.5)
        docked_dark = body_colour(rig, "main")
        wid = rig.undock()
        time.sleep(1.0)
        for control in rig.controls("help-window"):
            box = control.get("box") or [0, 0, 0, 0]
            want = want_radius(control.get("kind"), box)
            if want is None or not box[2] or not box[3]:
                continue
            if not isinstance(control.get("radius"), (int, float)) or abs(control["radius"] - want) > 0.51:
                wrong.append(f"{control.get('kind')} {control.get('label')!r} radius {control.get('radius')}, "
                             f"want {want:g}")
        window_dark = body_colour(rig, "help", wid)
        if not close_enough(window_dark, docked_dark):
            wrong.append(f"dark: the window's body {list(window_dark)}, docked {list(docked_dark)}")
        set_theme(rig, "light")
        time.sleep(0.3)
        light = wait(lambda: not close_enough(body_colour(rig, "help", wid), window_dark, 8), 2)
        window_light = body_colour(rig, "help", wid)
        button = rig.control("help-window", PUT_BACK)
        if button:
            rig.click_in(wid, button["box"])
        need(wait(lambda: rig.mark("help-panel"), 3), "Put back shows no docked panel")
        time.sleep(0.8)
        docked_light = body_colour(rig, "main")
        if not light or not close_enough(window_light, docked_light):
            wrong.append(f"light: the window's body {list(window_light)}, docked {list(docked_light)}")
    return wrong[:10]


def size_of(rig, wid):
    geometry = rig.geometry(wid)
    return geometry.get("WIDTH"), geometry.get("HEIGHT")


def near(size, want=(520, 640)):
    return size[0] is not None and abs(size[0] - want[0]) <= 2 and abs(size[1] - want[1]) <= 2


def h13():
    wrong = []
    with Rig() as rig:
        wid = rig.undock()
        rig.win.x("windowsize", "--sync", str(wid), "520", "640")
        time.sleep(1.5)
        button = need(rig.control("help-window", PUT_BACK), f"no {PUT_BACK!r} in the help window")
        rig.click_in(wid, button["box"])
        need(wait(lambda: rig.help_wid() is None, 3), "Put back left the window shown")
        wid = rig.undock()
        if not near(size_of(rig, wid)):
            wrong.append(f"opened again: {size_of(rig, wid)}")
        send_protocol(rig.win.env["DISPLAY"], wid, b"WM_DELETE_WINDOW")
        need(wait(lambda: rig.help_wid() is None, 3), "WM_DELETE_WINDOW left the window shown")
        time.sleep(1.0)
        PaneWindow.restart_window(rig.win)
        wid = rig.undock()
        if not near(size_of(rig, wid)):
            wrong.append(f"after a restart: {size_of(rig, wid)}")
    return wrong


def frames(rig):
    return rig.mark("help-window", "help").get("frames")


def quiet(rig, seconds=2.0):
    """Frames drawn by the help window in `seconds`."""
    first = frames(rig)
    time.sleep(seconds)
    last = frames(rig)
    return None if first is None or last is None else last - first


def hover_frames(rig, wid):
    """Frames in the 0.4 s after the pointer reaches Put back, and in the 2 s after the first 1 s."""
    button = need(rig.control("help-window", PUT_BACK), f"no {PUT_BACK!r} in the help window")
    x, y, w, h = button["box"]
    start = frames(rig)
    rig.win.x("mousemove", "--window", str(wid), str(x + w // 2), str(y + h // 2))
    time.sleep(0.4)
    early = frames(rig)
    time.sleep(0.6)
    after = quiet(rig)
    return (None if start is None or early is None else early - start), after


def h14():
    wrong = []
    with Rig() as rig:
        wid = rig.undock()
        rig.focus(wid)
        time.sleep(3)
        if quiet(rig) != 0:
            wrong.append(f"idle with the keyboard: {quiet(rig)} frames in 2 s")
        rig.win.unfocus()
        time.sleep(1)
        drawn = quiet(rig)
        if drawn != 0:
            wrong.append(f"idle without the keyboard: {drawn} frames in 2 s")
        rig.focus(wid)
        time.sleep(1)
        early, after = hover_frames(rig, wid)
        if early is None or early > 2:
            wrong.append(f"animations off: {early} frames in 0.4 s of hover")
        if after != 0:
            wrong.append(f"animations off: {after} frames after the hover settled")
    with Rig(replace={"<animations>false</animations>": "<animations>true</animations>"}) as rig:
        wid = rig.undock()
        rig.focus(wid)
        time.sleep(3)
        early, after = hover_frames(rig, wid)
        if early is None or early < 3:
            wrong.append(f"animations on: {early} frames in 0.4 s of hover")
        if after != 0:
            wrong.append(f"animations on: {after} frames after the hover settled")
    return wrong


# Main-window updates while the help window is idle: terminal output, new files in the pane's folder (the Files rows
# and the changes poll of a git repository) and a finished command (the status line).
APART_COMMAND = "git init -q && for i in 1 2 3 4 5; do echo tick$i; : > tick$i.txt; sleep 0.4; done\r"


def h15():
    with Rig() as rig:
        rig.undock()
        rig.focus(rig.win.wid)
        time.sleep(3)
        settled = quiet(rig)
        if settled != 0:
            return [f"not idle before the update: {settled} frames in 2 s"]
        before_blocks, before = blocks(rig), frames(rig)
        rig.win.send(0, APART_COMMAND)
        if not wait(lambda: blocks(rig) > before_blocks, 6):
            return ["the command did not end in a block within 6 s"]
        time.sleep(2)
        after = frames(rig)
        if before is None or after is None:
            return [f"no frames count (before {before}, after {after})"]
        return [] if after == before else [f"{after - before} help-window frames while only the main window changed"]


TITLE_IDS = {
    "H16": "m1",
    "H17": "qwen3-8b-instruct",
    "H18": "qwen3-coder-30b-a3b-instruct-2507-unsloth-dynamic-gguf-q4",
}


def title(number):
    """H16 to H18: the model's name in the docked panel's header stays on one line, left of the header's buttons."""
    wrong = []
    with Rig(replace={kit.FAKE_MODEL_IDS[0]: TITLE_IDS[number]}) as rig:
        rig.win.key("ctrl+shift+h")
        need(wait(lambda: rig.mark("help-header"), 5), "the panel's help-header does not show")

        def settled():
            name = rig.mark("help-model")
            return name if name and name.get("lines") == 1 else None

        wait(settled, 3)
        name, header = rig.mark("help-model"), rig.mark("help-header")
        if not name:
            return ["no help-model landmark"]
        if TITLE_IDS[number] not in str(name.get("text")):
            wrong.append(f"help-model text {name.get('text')!r} does not hold the model id {TITLE_IDS[number]!r}")
        if name.get("lines") != 1:
            wrong.append(f"the name takes {name.get('lines')} lines")
        x, y, w, h = name["box"]
        _, hy, _, hh = header["box"]
        if y < hy or y + h > hy + hh:
            wrong.append(f"name box {name['box']} outside the header {header['box']} vertically")
        buttons = [c for c in rig.controls("main-window") if c.get("group") == "help-panel"
                   and hy <= c["box"][1] and c["box"][1] + c["box"][3] <= hy + hh and c["box"][0] > x]
        if not buttons:
            return [*wrong, "no help-panel control in the header band right of the name"]
        first = min(buttons, key=lambda c: c["box"][0])
        if x + w > first["box"][0]:
            wrong.append(f"name box right edge {x + w} past {first.get('label')!r} at {first['box'][0]}")
        need_width = float(name.get("text_width") or 0)
        if need_width <= 0:
            wrong.append("help-model has no text_width")
        elif need_width <= first["box"][0] - x and w < need_width - 1:
            wrong.append(f"the name fits ({need_width:g} px of {first['box'][0] - x}) but is drawn {w} px wide")
    return wrong


CHECKS = {"H1": h1, "H2": h2, "H3": h3, "H4": h4, "H5": h5, "H6": h6, "H7": h7, "H8": h8, "H9": h9, "H10": h10,
          "H11": h11, "H12": h12, "H13": h13, "H14": h14, "H15": h15, "H16": lambda: title("H16"),
          "H17": lambda: title("H17"), "H18": lambda: title("H18")}


def main():
    parser = argparse.ArgumentParser(description="The help window gate.")
    parser.add_argument("--app", default=os.environ.get("BOLTTY_BIN", str(REPO / "target/release/boltty")))
    parser.add_argument("--fault")
    parser.add_argument("--only", default="")
    parser.add_argument("--keep", action="store_true")
    parsed = parser.parse_args()
    ARGS.app, ARGS.fault, ARGS.keep = str(Path(parsed.app).resolve()), parsed.fault, parsed.keep
    only = {name.strip() for name in parsed.only.split(",") if name.strip()}
    unknown = only - set(CHECKS)
    if unknown:
        print(f"unknown checks: {sorted(unknown)}")
        return 2
    failed = []
    for number, check in CHECKS.items():
        if only and number not in only:
            continue
        try:
            wrong = check()
        except (Fail, kit.Fail) as error:
            wrong = [str(error)]
        except Exception as error:  # noqa: BLE001  (a harness fault must show as such)
            wrong = [f"HARNESS ERROR {type(error).__name__}: {error}"]
        if wrong:
            failed.append(number)
            print(f"FAIL {number} {NAMES[number]}: " + "; ".join(wrong)[:1500], flush=True)
        else:
            print(f"PASS {number} {NAMES[number]}", flush=True)
    if ARGS.fault:
        print(f"fault run: failed checks {failed}", flush=True)
    print("FAIL" if failed else "PASS", flush=True)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
