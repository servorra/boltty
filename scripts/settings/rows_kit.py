"""Shared by the gates of the Settings rows for single values the config file holds: agent tools, the tools panel's
list, line editor programs and the terminal's colours.

Each gate drives a real window (side_window.SideWindow) on its own config.xml, reads the window through its control
record (screen "settings", the settings-row landmarks, as scripts/settings/gate_settings_reset.py does) and reads the
config file as XML. Fake programs are links to cat in a folder first on the window's PATH.
"""

import os
import shutil
import sys
import tempfile
import time
import xml.etree.ElementTree as ET
from pathlib import Path
from xml.sax.saxutils import escape

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
for folder in ("scripts", "scripts/side-tabs", "scripts/window-chrome", "scripts/ai-help"):
    sys.path.insert(0, str(REPO / folder))

import gate_ai_settings as ui
from boltty_config_xml import dump
from chrome_harness import Fail, until
from side_window import SideWindow

LIVE_SECONDS = 3.0
BASE = {
    "restore_layout": False,
    "new_window_panes": 1,
    "history": False,
    "animations": False,
    "cursor_blink": "off",
}


class Gate:
    """The command line, the checks and their verdicts: [--app PATH] [--fault NAME] [--only CHECK] [--keep]."""

    def __init__(self, names, faults, argv=None):
        self.args = sys.argv[1:] if argv is None else argv
        self.names = names
        self.faults = faults
        default = os.environ.get("BOLTTY_GPUI_BIN", REPO / "target/release/boltty-gpui")
        self.app = Path(self.arg("--app", default)).resolve()
        self.fault = self.arg("--fault")
        self.only = self.arg("--only")
        self.keep = "--keep" in self.args

    def arg(self, name, default=None):
        return self.args[self.args.index(name) + 1] if name in self.args else default

    def window(self, config=None, programs=()):
        return Window(self, config, programs)

    def run(self, checks, skipped=()):
        """Runs {number: function}; a function returns what is wrong, an empty list when nothing is. `skipped` holds
        (number, why) for checks this run cannot make; they are named and are not part of the verdict."""
        if self.fault is not None and self.fault not in self.faults:
            print(f"FAIL: unknown fault {self.fault!r}; the faults are {', '.join(self.faults)}")
            return 1
        if self.only is not None and self.only not in checks:
            print(f"FAIL: no check {self.only!r} in this run; the checks are {', '.join(checks)}")
            return 1
        for number, why in skipped:
            print(f"SKIP {number} {self.names[number]}: {why}")
        failed = []
        for number, check in checks.items():
            if self.only not in (None, number):
                continue
            try:
                wrong = check()
            except (Fail, KeyError, IndexError, TypeError, ValueError, OSError, StopIteration, ET.ParseError) as error:
                wrong = [f"stopped: {error}"]
            if wrong:
                failed.append(number)
                print(f"FAIL {number} {self.names[number]}: {'; '.join(wrong)}", flush=True)
            else:
                print(f"PASS {number} {self.names[number]}", flush=True)
        print("FAIL" if failed else "PASS")
        return 1 if failed else 0


def config_text(config):
    """`config` as config.xml, with an agent's acp_command, which the shared writer leaves out."""
    rest = dict(config)
    agents = rest.pop("agents", None)
    text = dump(rest)
    if agents is not None:
        entries = "".join(
            "<agent>" + "".join(f"<{key}>{escape(value)}</{key}>" for key, value in agent.items()) + "</agent>"
            for agent in agents
        )
        text = text.replace("</boltty>", f"  <agents>{entries}</agents>\n</boltty>")
    return text


class Window:
    """A SideWindow on BASE plus `config`, with `programs` as links to cat; closed and removed on exit."""

    def __init__(self, gate, config, programs):
        self.gate = gate
        self.config = {**BASE, **(config or {})}
        self.programs = programs
        self.work = self.win = None

    def write(self, work):
        work.mkdir(parents=True, exist_ok=True)
        path = work / "config.xml"
        path.write_text(config_text(self.config), encoding="utf-8")
        return path

    def __enter__(self):
        self.work = Path(tempfile.mkdtemp(prefix="boltty-rows-"))
        try:
            programs = self.work / "bin"
            programs.mkdir()
            for name in self.programs:
                (programs / name).symlink_to(shutil.which("cat") or "/usr/bin/cat")
            self.win = SideWindow(
                self.work,
                self.gate.app,
                {},
                fault=self.gate.fault,
                extra_env={"SHELL": "/bin/bash", "PATH": f"{programs}:/usr/bin:/bin"},
                keep=self.gate.keep,
                config_file=self.write,
            )
            # The shell gets the same folder first, so a program named here runs when typed.
            self.win.programs = programs
            until(lambda: self.win.screen("main-window"), "the window draws", 20)
            time.sleep(1.0)
        except BaseException:
            self.__exit__()
            raise
        return self.win

    def __exit__(self, *exc):
        try:
            if self.win is not None:
                self.win.close()
        finally:
            if not self.gate.keep and self.work is not None:
                shutil.rmtree(self.work, ignore_errors=True)
        return False


# ---------------------------------------------------------------- the config file


def raw(win):
    return Path(win.config_path).read_bytes()


def element(win, key):
    return ET.fromstring(raw(win)).find(key)


def text_of(win, key):
    """A plain setting's text, or None when the file has no such key."""
    found = element(win, key)
    return None if found is None else (found.text or "").strip()


def agents_of(win):
    """The file's agents as a list of {tag: text}, or None when the file has no agents key."""
    found = element(win, "agents")
    return None if found is None else [{child.tag: (child.text or "") for child in agent} for agent in found]


def tools_of(win):
    found = element(win, "tools")
    return None if found is None else [(child.text or "").strip() for child in found]


def colours_of(win):
    """terminal_colors as {name: "#rrggbb", "ansi": [...]}, lower case, or None when the file has no such key."""
    found = element(win, "terminal_colors")
    if found is None:
        return None
    colours = {}
    for child in found:
        if child.tag == "ansi":
            colours["ansi"] = [(entry.text or "").strip().lower() for entry in child]
        else:
            colours[child.tag] = (child.text or "").strip().lower()
    return colours


def settles(read, want, seconds=LIVE_SECONDS):
    """Waits up to `seconds` for read() to give `want`; returns (whether it did, the last value read)."""
    end = time.time() + seconds
    while True:
        try:
            got = read()
        except (OSError, ET.ParseError) as error:
            got = f"unreadable: {error}"
        if got == want or time.time() > end:
            return got == want, got
        time.sleep(0.1)


def expect(wrong, what, read, want, seconds=LIVE_SECONDS):
    ok, got = settles(read, want, seconds)
    if not ok:
        wrong.append(f"{what}: {got!r}, want {want!r}")
    return ok


def unchanged(wrong, what, win, before, seconds=1.5):
    time.sleep(seconds)
    if raw(win) != before:
        wrong.append(f"{what}: config.xml was written")


# ---------------------------------------------------------------- Settings


def open_page(win, page):
    ui.open_ai_page(win, page)


def close_settings(win):
    for _ in range(5):
        if not ui.settings_open(win):
            return
        win.key("Escape")
        time.sleep(0.3)
    raise Fail("Settings did not close")


def find(win, group, label=None, kind=None):
    """The control in view, or None (no scrolling)."""
    return ui.find(win, group, label, kind)


def reach(win, group, label=None, kind=None):
    """The control, scrolled into view; Fail when the page has none."""
    try:
        return ui.scroll_to(win, lambda: ui.find(win, group, label, kind))
    except Fail:
        raise Fail(f"no control {label or kind or ''!r} in group {group!r} on the page") from None


def on_page(win, group, label=None, kind=None):
    """Whether the page has the control anywhere, in view or not."""
    return any(
        c.get("group") == group and (label is None or c.get("label") == label) and (kind is None or c["kind"] == kind)
        for c in ui.controls(win)
    )


def click(win, control):
    win.click_box(control["box"])
    time.sleep(0.3)


def type_into(win, control, text):
    """Replaces the field's text with `text` and presses Enter."""
    click(win, control)
    win.key("ctrl+a")
    if text:
        win.type(text)
    else:
        win.key("BackSpace")
    win.key("Return")
    time.sleep(0.4)


def banner(win):
    """The text of Settings' error banner, empty when there is none."""
    return (win.landmark_lines("error-banner").get(0) or {}).get("text") or ""


def row_value(win, key):
    """The value the row with `key` shows, scrolled into view."""
    try:
        line = ui.scroll_to(win, lambda: ui.rows(win).get(key))
    except Fail:
        raise Fail(f"no row {key!r} on the page") from None
    return str(line.get("value"))


def page_reset(win):
    """The title bar's "Reset page to defaults", then "Reset page" in its question."""
    click(win, reach(win, "settings-page", "Reset page to defaults"))
    button = until(
        lambda: next(
            (c for c in (win.screen("reset-confirm") or {}).get("controls", []) if c.get("label") == "Reset page"), None
        ),
        "Reset page in reset-confirm",
        3,
    )
    click(win, button)
    time.sleep(0.5)


def sweep(win, look):
    """Calls look() with the open page scrolled to the top and then at every step down to its end."""
    x, y = ui.panel_point(win)
    for _ in range(60):
        win.wheel(x, y, 2, down=False)
    look()
    last, still = None, 0
    for _ in range(300):
        win.wheel(x, y, 2, down=True)
        time.sleep(0.1)
        look()
        now = (win.screen("settings") or {}).get("scroll")
        still = still + 1 if now == last else 0
        last = now
        if still == 3:
            return


def tab_to(win, control, presses=250):
    """Tab until the keyboard is on `control`."""
    for _ in range(presses):
        if (win.screen("settings") or {}).get("focus") == control["id"]:
            return
        win.key("Tab")
    raise Fail(f"Tab never reaches {control.get('label')!r}")
