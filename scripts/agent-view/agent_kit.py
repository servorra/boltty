"""The agent view gates' kit: a real boltty-gpui window (side_window.SideWindow) whose agent tools start the fake ACP
agent, and readers for the fake's log. Gates import it; README.md describes the fake agent itself.

    from agent_kit import AgentWindow, fake_log
    with AgentWindow(app, scenario="turn", fault=None) as win:
        ...                                  # win is a SideWindow; win.fake_log is the fake's log path
        fake_log(win).received("session/prompt")

The config gives the window one pane, Editor input, cursor blink and animations off, the tools panel off, and the
agent tools below in this order. "Fake ACP" has an acp_command, so it starts in Blocks; "Fake terminal" has none and
runs the same fake as a plain program, for the terminal fallback (S7).
"""

import json
import shutil
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
FAKE = HERE / "fake_acp_agent.py"
sys.path.insert(0, str(HERE.parent / "side-tabs"))
sys.path.insert(0, str(HERE.parent / "window-chrome"))
from chrome_harness import Fail, until
from side_window import SideWindow

PYTHON = "/usr/bin/python3"
FIXED_PATH = "/usr/bin:/bin"
ACP_TOOL = "Fake ACP"
TERMINAL_TOOL = "Fake terminal"


def acp_command(scenario):
    """The command line that starts the fake agent on `scenario` (a name under scenarios/ or a path)."""
    return f"{PYTHON} {FAKE} --scenario {scenario}"


def xml_text(text):
    return text.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")


def config_writer(scenario, post_ai=False, extra=""):
    """A SideWindow config_file function: the gates' standard config with the two fake agent tools."""

    def write(work):
        work.mkdir(parents=True, exist_ok=True)
        path = work / "config.xml"
        path.write_text(
            '<?xml version="1.0"?>\n<boltty version="1">\n'
            "  <new_window_panes>1</new_window_panes>\n"
            "  <restore_layout>false</restore_layout>\n"
            "  <tools_panel>off</tools_panel>\n"
            "  <command_input>editor</command_input>\n"
            "  <cursor_blink>off</cursor_blink>\n"
            "  <animations>false</animations>\n"
            "  <startup_animation>false</startup_animation>\n"
            f"  <post_ai>{'true' if post_ai else 'false'}</post_ai>\n"
            "  <agents>\n"
            f"    <agent><name>{ACP_TOOL}</name><command>{xml_text(acp_command(scenario))}</command>"
            f"<acp_command>{xml_text(acp_command(scenario))}</acp_command></agent>\n"
            f"    <agent><name>{TERMINAL_TOOL}</name><command>{xml_text(acp_command(scenario))}</command></agent>\n"
            "  </agents>\n"
            f"{extra}"
            "</boltty>\n",
            encoding="utf-8",
        )
        return path

    return write


class FakeLog:
    """The fake agent's log (README.md, "Log"), read fresh on every call."""

    def __init__(self, path):
        self.path = Path(path)

    def lines(self):
        if not self.path.exists():
            return []
        out = []
        for line in self.path.read_text(encoding="utf-8").splitlines():
            try:
                out.append(json.loads(line))
            except ValueError:
                continue  # a line still being written
        return out

    def received(self, method=None):
        """Messages the fake received (with method `method`, when given), each as its log line."""
        return [
            line
            for line in self.lines()
            if line.get("dir") == "in"
            and "msg" in line
            and (method is None or line["msg"].get("method") == method)
        ]

    def permission_responses(self):
        """Responses the fake received to its session/request_permission requests."""
        asked = {
            line["msg"]["id"]
            for line in self.lines()
            if line.get("dir") == "out"
            and line.get("msg", {}).get("method") == "session/request_permission"
        }
        return [
            line
            for line in self.received()
            if "method" not in line["msg"] and line["msg"].get("id") in asked
        ]

    def prompts(self):
        """The text of every session/prompt the fake received, in order."""
        return [
            "".join(
                b.get("text", "")
                for b in line["msg"]["params"].get("prompt", [])
                if b.get("type") == "text"
            )
            for line in self.received("session/prompt")
        ]

    def notes(self, name=None):
        return [
            line
            for line in self.lines()
            if line.get("dir") == "note" and (name is None or line["note"] == name)
        ]

    def last_sent(self):
        """The time of the last line the fake sent, or None."""
        sent = [line["t"] for line in self.lines() if line.get("dir") == "out"]
        return sent[-1] if sent else None


def fake_log(win):
    return FakeLog(win.fake_log)


class AgentWindow:
    """A SideWindow with the fake agent tools, in its own scratch folder, closed and removed on exit."""

    def __init__(
        self,
        app,
        scenario="turn",
        fault=None,
        post_ai=False,
        extra_config="",
        extra_env=None,
        keep=False,
    ):
        self.app = Path(app).resolve()
        self.scenario = scenario
        self.fault = fault
        self.post_ai = post_ai
        self.extra_config = extra_config
        self.extra_env = extra_env or {}
        self.keep = keep
        self.work = None
        self.win = None

    def __enter__(self):
        self.work = Path(tempfile.mkdtemp(prefix="boltty-agent-view-"))
        log = self.work / "fake.log"
        env = {
            "SHELL": "/bin/bash",
            "PATH": FIXED_PATH,
            "FAKE_ACP_LOG": str(log),
            **self.extra_env,
        }
        self.win = SideWindow(
            self.work,
            self.app,
            {},
            fault=self.fault,
            extra_env=env,
            keep=self.keep,
            config_file=config_writer(self.scenario, self.post_ai, self.extra_config),
        )
        self.win.fake_log = log
        until(lambda: self.win.screen("main-window"), "the window draws", 20)
        time.sleep(1.0)
        return self.win

    def __exit__(self, *exc):
        try:
            if self.win is not None:
                self.win.close()
        finally:
            if not self.keep and self.work is not None:
                shutil.rmtree(self.work, ignore_errors=True)
        return False


__all__ = [
    "ACP_TOOL",
    "TERMINAL_TOOL",
    "AgentWindow",
    "Fail",
    "FakeLog",
    "acp_command",
    "config_writer",
    "fake_log",
]
