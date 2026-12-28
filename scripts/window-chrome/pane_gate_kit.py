"""What the compose box gate and the history panel gate share: a window with stand-in programs, readers for the
control record and the programs' logs, and the runner that prints one PASS or FAIL line per check.

The window is side_window.SideWindow (a private Xvfb, scratch HOME and XDG folders, bash in ~/HIH, xdotool). On top
of it, ~/bin holds four copies of one stand-in program, each its own process name: `fakeagent` (the config's agent),
`rawprog` and `rawprog2` (programs that are not agents) and `otherprog`. The stand-in puts its terminal in raw mode,
turns bracketed paste on (unless started with --no-bp; --alt takes the alternate screen), logs every chunk it reads
as hex and its terminal's size at the start and after every resize, and obeys the lines appended to LOG.cmd:
`bp-on`, `bp-off`, `ask PANE` (it runs `<app> hook ask` on that pane) and `quit`. LOG is its first argument that is
not an option, else ~/NAME.log.

A new tab starts in the folder ~/start-dir names (else ~/HIH) and reads ~/bashrc-extra, so a check sets up a shell
without typing a command, which would join the history.
"""

from __future__ import annotations

import base64
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
import traceback
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "side-tabs"))
sys.path.insert(0, str(HERE.parent))
import chrome_harness
from boltty_gate_app import pin_binaries
from chrome_harness import Conn, Fail, until
from side_window import SideWindow

SCREEN = "main-window"
STAND_INS = ("fakeagent", "rawprog", "rawprog2", "otherprog")
AGENT = "fakeagent"
BASE_CONFIG: dict[str, Any] = {
    "agents": [{"name": AGENT, "command": AGENT}],
    "restore_layout": False,
    "tools_panel": "off",
    "new_window_panes": 1,
    "cursor_blink": "off",
    "animations": False,
}

STAND_IN = '''#!/usr/bin/python3
"""A gate's stand-in program: see pane_gate_kit.py."""
import os, select, signal, subprocess, sys, termios, tty

options = [a for a in sys.argv[1:] if a.startswith("--")]
rest = [a for a in sys.argv[1:] if not a.startswith("--")]
log_path = rest[0] if rest else os.path.expanduser("~/" + os.path.basename(sys.argv[0]) + ".log")
log = open(log_path, "a", encoding="utf-8")


def say(line):
    log.write(line + "\\n")
    log.flush()


def size(*_):
    cols, rows = os.get_terminal_size(0)
    say(f"size {rows} {cols}")


old = termios.tcgetattr(0)
tty.setraw(0)
try:
    if "--alt" in options:
        os.write(1, b"\\x1b[?1049h")
    if "--no-bp" not in options:
        os.write(1, b"\\x1b[?2004h")
    os.write(1, (os.path.basename(sys.argv[0]) + " ready\\r\\n").encode())
    signal.signal(signal.SIGWINCH, size)
    open(log_path + ".cmd", "w").close()
    say(f"ready {os.getpid()}")
    size()
    done = 0
    questions = []
    running = True
    while running:
        if select.select([0], [], [], 0.05)[0]:
            data = os.read(0, 65536)
            if not data:
                break
            say("rx " + data.hex())
        for index, question in enumerate(questions):
            if question and question.poll() is not None:
                say(f"asked {index} {question.returncode}")
                questions[index] = None
        with open(log_path + ".cmd", encoding="utf-8") as commands:
            lines = commands.read().split("\\n")[:-1]
        for line in lines[done:]:
            done += 1
            word, _, argument = line.partition(" ")
            if word in ("bp-on", "bp-off"):
                os.write(1, b"\\x1b[?2004h" if word == "bp-on" else b"\\x1b[?2004l")
                os.write(1, f"did {word}\\r\\n".encode())
                say("did " + word)
            elif word == "ask":
                app = open(os.path.expanduser("~/app-path"), encoding="utf-8").read().strip()
                answer = open(f"{log_path}.ask{len(questions)}", "w")
                questions.append(subprocess.Popen(
                    [os.path.join(os.path.dirname(app), "boltty-cli"), "hook", "ask", "--pane", argument, "--text", "Run cargo test?",
                     "--options", "yes,no", "--timeout", "120"],
                    stdin=subprocess.DEVNULL, stdout=answer, stderr=answer))
                say("did ask")
            elif word == "quit":
                running = False
finally:
    os.write(1, b"\\x1b[?2004l")
    if "--alt" in options:
        os.write(1, b"\\x1b[?1049l")
    termios.tcsetattr(0, termios.TCSADRAIN, old)
    say("end")
'''


def wait(test: Callable[[], Any], seconds: float, step: float = 0.05) -> Any:
    """`test()`'s first true value within `seconds`, else its last value."""
    end = time.monotonic() + seconds
    while True:
        value = test()
        if value or time.monotonic() >= end:
            return value
        time.sleep(step)


def need(value: Any, why: str) -> Any:
    """`value` when it is true; otherwise the check ends here with `why`."""
    if not value:
        raise Fail(why)
    return value


def shown(line: dict[str, Any] | None) -> bool:
    """Whether a landmark line is a drawn one: an absent landmark has an empty box."""
    return line is not None and any(line.get("box") or [0, 0, 0, 0])


class Expect:
    """Collects a check's problems, so one run reports all of them."""

    def __init__(self) -> None:
        self.problems: list[str] = []
        # What is known to be wrong and left so for now: a check that says so has neither passed nor failed.
        self.open = ""

    def that(self, condition: Any, why: str) -> bool:
        if not condition:
            self.problems.append(why)
        return bool(condition)

    def equal(self, label: str, got: Any, want: Any) -> bool:
        return self.that(got == want, f"{label}: got {short(got)}, want {short(want)}")


def short(value: Any, limit: int = 160) -> str:
    text = repr(value)
    return text if len(text) <= limit else f"{text[:limit]}... ({len(text)} characters)"


class Program:
    """One run of a stand-in program, read through its log."""

    def __init__(self, path: Path) -> None:
        self.path = path

    def lines(self) -> list[str]:
        if not self.path.exists():
            return []
        return self.path.read_text(encoding="utf-8").split("\n")[:-1]

    def pid(self) -> str | None:
        return next((line.split()[1] for line in self.lines() if line.startswith("ready ")), None)

    def received(self) -> bytes:
        return b"".join(bytes.fromhex(line[3:]) for line in self.lines() if line.startswith("rx "))

    def got_since(self, mark: int, want: int = 0, settle: float = 2.0) -> bytes:
        """What arrived after the first `mark` bytes: waits up to `settle` seconds, or until `want` bytes are there
        and 0.5 s more passed. With `want` 0 it always waits the whole of `settle`, so "0 bytes" means 2 s of quiet."""
        if want:
            wait(lambda: len(self.received()) >= mark + want, max(settle, 5.0))
            time.sleep(0.5)
        else:
            time.sleep(settle)
        return self.received()[mark:]

    def mark(self) -> int:
        return len(self.received())

    def sizes(self) -> list[tuple[int, int]]:
        return [(int(line.split()[1]), int(line.split()[2])) for line in self.lines() if line.startswith("size ")]

    def command(self, line: str) -> None:
        before = len(self.lines())
        with Path(str(self.path) + ".cmd").open("a", encoding="utf-8") as commands:
            commands.write(line + "\n")
        need(
            wait(lambda: any(entry.startswith(("did ", "end")) for entry in self.lines()[before:]), 5),
            f"the stand-in did not take {line!r}",
        )
        time.sleep(0.3)

    def ended(self) -> bool:
        return "end" in self.lines()

    def answer(self, index: int = 0) -> str:
        path = Path(f"{self.path}.ask{index}")
        return path.read_text(encoding="utf-8").strip() if path.exists() else ""

    def asked(self, index: int = 0) -> str | None:
        """The hook's exit status once it has ended, else None (still waiting)."""
        return next((line.split()[2] for line in self.lines() if line.startswith(f"asked {index} ")), None)


class PaneWindow(SideWindow):
    """A SideWindow with the stand-ins. `files` (path under HOME -> text) is written before the window starts, and
    `before_start(work)` runs when its folders exist and nothing runs yet (to place a history file)."""

    process: subprocess.Popen
    _parsed: list[dict[str, Any]]

    def __init__(
        self,
        work: Path,
        app: Path,
        config: dict[str, Any] | None = None,
        fault: str | None = None,
        keep: bool = False,
        files: dict[str, str] | None = None,
        before_start: Callable[[Path], None] | None = None,
        extra_env: dict[str, str] | None = None,
        config_file: Callable[[Path], Path] | None = None,
    ) -> None:
        self.files = dict(files or {})
        self.before_start = before_start
        self.clipboard_owners: list[subprocess.Popen] = []
        super().__init__(
            work, app, {**BASE_CONFIG, **(config or {})}, fault=fault, extra_env=extra_env, keep=keep,
            config_file=config_file,
        )

    def _start(self) -> None:
        home = self.work / "home"
        (home / "bin").mkdir(exist_ok=True)
        for name in STAND_INS:
            (home / "bin" / name).write_text(STAND_IN, encoding="utf-8")
            (home / "bin" / name).chmod(0o755)
        (home / "app-path").write_text(str(self.app), encoding="utf-8")
        with (home / ".bashrc").open("a", encoding="utf-8") as rc:
            rc.write('[[ -f ~/start-dir ]] && cd "$(<~/start-dir)"\n[[ -f ~/bashrc-extra ]] && . ~/bashrc-extra\n')
        for name, text in self.files.items():
            path = home / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text, encoding="utf-8")
        temp = self.work / "tmp"
        temp.mkdir(exist_ok=True)
        self.extra_env.setdefault("TMPDIR", str(temp))
        if self.before_start:
            self.before_start(self.work)
        super()._start()
        self.home = home
        need(wait(lambda: self.screen(SCREEN), 20), "the window draws")

    def close(self) -> None:
        for process in self.clipboard_owners:
            process.kill()
            process.wait()
        self.clipboard_owners.clear()
        super().close()

    # ------------------------------------------------------------ panes and tabs

    def open_tab(self, folder: str | None = None, rc: str | None = None) -> tuple[int, str]:
        """A new tab whose shell starts in ~/`folder` (default ~/HIH) with `rc` read after .bashrc."""
        self.home.joinpath("start-dir").write_text(str(self.home / (folder or "HIH")), encoding="utf-8")
        extra = self.home / "bashrc-extra"
        if rc is None:
            extra.unlink(missing_ok=True)
        else:
            extra.write_text(rc, encoding="utf-8")
        count = len(self.workspace()["groups"])
        self.x("windowfocus", "--sync", self.wid)
        self.key("ctrl+shift+t")
        until(lambda: len(self.workspace()["groups"]) > count, f"tab {count + 1} opens", 20)
        pane = self.pane_of(count)
        end = "/" + (folder or "HIH")
        until(lambda: self.cwd(pane).endswith(end), f"tab {count + 1}'s shell is in ~{end}", 20)
        need(wait(self.at_prompt, 20), "the new tab's input takes the keys")
        time.sleep(0.5)
        return count, pane

    def show_tab(self, index: int) -> None:
        for _ in range(len(self.workspace()["groups"]) + 1):
            if self.workspace().get("active") == index:
                time.sleep(0.5)
                return
            self.key("ctrl+Tab")
            time.sleep(0.4)
        raise Fail(f"tab {index} did not become active")

    def restart_window(self) -> None:
        """Closes the window process and starts a new one on the same session server, with a record and a frame trace
        of its own (a window refuses to write over a trace). The n-th restart writes controls-<n+1> and frames-<n+1>."""
        old = self.process
        old.terminate()
        old.wait(timeout=10)
        self.procs.remove(old)
        self.restarts = getattr(self, "restarts", 0) + 1
        number = self.restarts + 1
        self.record_path = self.work / f"controls-{number}.jsonl"
        self._parsed, self._offset, self._partial = [], 0, b""
        env = dict(self.env, BOLTTY_CONTROL_RECORD=str(self.record_path),
                   BOLTTY_FRAME_TRACE=str(self.work / f"frames-{number}.csv"))
        sock = self.work / "window.sock"
        window = subprocess.Popen(
            [str(self.app), "--socket", str(sock), "--config", str(self.config_path), "--size",
             f"{chrome_harness.LOGICAL_W}x{chrome_harness.LOGICAL_H}"],
            env=env, cwd=str(self.home), stdout=subprocess.DEVNULL, stderr=self.error_file.open("ab"))
        self.procs.append(window)
        self.process = window

        def found() -> str | None:
            reply = subprocess.run(
                ["xdotool", "search", "--onlyvisible", "--pid", str(window.pid)],
                check=False, env=env, capture_output=True, text=True)
            return next(iter(reply.stdout.split()), None)

        self.wid = need(wait(found, 40), "the second window opens")
        self.x("windowsize", "--sync", self.wid, str(self.pw), str(self.ph))
        self.x("windowmove", "--sync", self.wid, "0", "0")
        self.owner = Conn(sock)
        self.owner.call(3, "auth", token=Path(str(sock) + ".owner").read_text().strip())
        time.sleep(2)
        self.focus_window()
        self.away()
        need(wait(lambda: self.screen(SCREEN), 20), "the second window draws")
        time.sleep(1.0)

    def pane_box(self, index: int = 0) -> list[int]:
        return need(self.line_of("pane", index), "the record names no pane")["box"]

    def click_terminal(self, index: int = 0) -> None:
        """A click in the pane's terminal, a quarter of the pane's height down."""
        left, top, width, height = self.pane_box(index)
        self.move(left + width // 2, top + height // 4)
        time.sleep(0.15)
        self.x("click", "1")
        time.sleep(0.5)

    def input_to(self, pane: str, text: str) -> None:
        self.owner.call(3, "input", tab_id=pane, data=base64.b64encode(text.encode()).decode())

    # ------------------------------------------------------------ the record

    def line_of(self, name: str, index: int = 0) -> dict[str, Any] | None:
        line = self.landmark_lines(name).get(index)
        return line if shown(line) else None

    def lines_of(self, name: str) -> list[dict[str, Any]]:
        return [line for _, line in sorted(self.landmark_lines(name).items()) if shown(line)]

    def command_input(self) -> dict[str, Any]:
        line = self.landmark_lines("command-input").get(0) or {}
        return {key: line.get(key) for key in ("text", "mode", "takes_keys", "aside")}

    def at_prompt(self) -> bool:
        now = self.command_input()
        return now["takes_keys"] is True and now["aside"] is None

    def input_text(self) -> str:
        return str(self.command_input()["text"] or "")

    def buttons(self, group: str | None = None, label: str | None = None, screen: str = SCREEN) -> list[dict]:
        """The controls drawn now on `screen`, filtered by group and exact label."""
        line = self.screen(screen) or {}
        return [
            c
            for c in line.get("controls", [])
            if (group is None or c.get("group") == group) and (label is None or c.get("label") == label)
        ]

    def any_control(self, label: str) -> dict | None:
        """A control labelled exactly `label` on the main window's screen."""
        return next(iter(self.buttons(label=label)), None)

    def click_control(self, control: dict) -> None:
        self.click_box(control["box"])

    def notice(self) -> str:
        line = self.line_of("notice")
        return str(line.get("text") or "") if line else ""

    # ------------------------------------------------------------ typing

    def type_lines(self, text: str) -> None:
        """Types `text`; each newline is the Return key."""
        for number, line in enumerate(text.split("\n")):
            if number:
                self.key("Return")
            if line:
                self.type(line)
        time.sleep(0.4)

    def set_clipboard(self, text: str) -> None:
        """Puts `text` on the window's X clipboard; xclip serves it until the window closes."""
        process = subprocess.Popen(
            ["xclip", "-selection", "clipboard", "-i", "-quiet"],
            env=self.env,
            stdin=subprocess.PIPE,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        assert process.stdin
        process.stdin.write(text.encode())
        process.stdin.close()
        self.clipboard_owners.append(process)
        time.sleep(0.4)

    def palette(self, query: str) -> list[str]:
        """Opens the palette, types `query` and returns the labels offered; the palette stays open."""
        mark = len(self.records())
        self.key("ctrl+shift+p")
        need(wait(lambda: any(r.get("screen") == "palette" for r in self.records()[mark:]), 5), "the palette opens")
        time.sleep(0.5)
        self.type(query)
        time.sleep(1.0)
        return [str(c.get("label")) for c in (self.screen("palette") or {}).get("controls", [])]

    def palette_run(self, label: str) -> None:
        """Picks the palette's row labelled exactly `label` with a click; fails when there is none."""
        labels = self.palette(label)
        row = next(iter(self.buttons(label=label, screen="palette")), None)
        if row is None:
            self.key("Escape")
            raise Fail(f"the palette offers no {label!r} (it offers {labels[:6]})")
        self.click_control(row)
        time.sleep(0.8)

    def right_click(self, x: int, y: int) -> None:
        self.move(x, y)
        time.sleep(0.15)
        self.x("click", "3")
        time.sleep(0.8)

    # ------------------------------------------------------------ Settings

    def open_settings(self, page: str) -> None:
        if not shown(self.landmark_lines("settings-panel").get(0)):
            self.key("ctrl+comma")
            need(wait(lambda: shown(self.landmark_lines("settings-panel").get(0)), 5), "Ctrl+, opens Settings")

        def item() -> dict | None:
            return next(iter(self.buttons(group="settings-pages", label=page, screen="settings")), None)

        self.click_box(need(wait(item, 5), f"the section list holds {page}")["box"])
        need(wait(lambda: (self.screen("settings") or {}).get("page") == page, 5), f"the {page} page opens")
        time.sleep(0.8)

    def settings_row(self, key: str) -> tuple[dict[str, Any], list[dict]] | None:
        """The open page's row for config key `key`, scrolled wholly into view: its landmark line (key, value,
        default, changed) and its controls (group "row:KEY")."""
        panel = self.landmark_box("settings-panel") or [0, 0, 800, 600]
        x, y = panel[0] + panel[2] * 2 // 3, panel[1] + panel[3] // 2
        for _ in range(30):
            self.wheel(x, y, 2, down=False)
        for _ in range(100):
            time.sleep(0.2)
            header = self.landmark_box("settings-header") or panel
            footer = self.landmark_box("settings-footer")
            low = footer[1] if footer and any(footer) else panel[1] + panel[3]
            line = next(
                (item for item in self.landmark_lines("settings-row").values()
                 if item.get("key") == key and shown(item)), None)
            if line:
                top, height = line["box"][1], line["box"][3]
                if top >= header[1] + header[3] - 1 and top + height <= low + 1:
                    return line, self.buttons(group=f"row:{key}", screen="settings")
            self.wheel(x, y, 1, down=True)
        return None

    def config_values(self) -> dict[str, Any]:
        return json.loads(Path(self.config_path).read_text(encoding="utf-8"))

    # ------------------------------------------------------------ stand-in programs

    def start(self, command: str, log: str | None = None, ready: int = 1) -> Program:
        """Types `command` into the command input and waits for the stand-in to be ready and the input to step
        aside; `log` is the log's name under HOME when the command passes one."""
        name = command.split()[0]
        program = Program(self.home / (log or f"{name}.log"))
        need(wait(self.at_prompt, 10), "the command input takes the keys")
        self.type(command)
        self.key("Return")
        need(wait(lambda: sum(l.startswith("ready ") for l in program.lines()) >= ready, 15), f"{command!r} starts")
        need(wait(lambda: not self.at_prompt(), 10), f"the input steps aside for {command!r}")
        time.sleep(1.5)
        return program


# ---------------------------------------------------------------- the runner


class Suite:
    """One gate run: the pinned binary, its scratch folder and the printed results."""

    def __init__(self, app: Path, fault: str | None, keep: bool, prefix: str) -> None:
        self.fault, self.keep = fault, keep
        self.work = Path(tempfile.mkdtemp(prefix=f"{prefix}-"))
        (self.app,) = pin_binaries([app], self.work / "pin")
        self.results: dict[str, bool] = {}
        self.count = 0

    def folder(self) -> Path:
        self.count += 1
        path = self.work / str(self.count)
        path.mkdir()
        return path

    @contextmanager
    def window(
        self, config: dict[str, Any] | None = None, prompt: bool = True, start: str = "HIH", **options: Any
    ) -> Iterator[PaneWindow]:
        """A fresh window whose first shell is in ~/`start`. With `prompt` it waits until the first pane's command
        input takes the keys (not for the classic input or a shell without prompt marks)."""
        folder = self.folder()
        win = PaneWindow(folder, self.app, config, fault=self.fault, keep=self.keep, **options)
        try:
            pane = win.pane_of(0)
            until(lambda: win.cwd(pane).endswith("/" + start), f"the first shell is in ~/{start}", 20)
            if prompt:
                need(wait(win.at_prompt, 20), "the command input takes the keys")
            time.sleep(0.5)
            yield win
        finally:
            try:
                win.close()
            finally:
                if not self.keep:
                    shutil.rmtree(folder, ignore_errors=True)

    def run(self, number: str, name: str, check: Callable[[Suite, Expect], None]) -> None:
        expect = Expect()
        try:
            check(self, expect)
        except Fail as error:
            expect.problems.append(str(error))
        except Exception as error:  # noqa: BLE001  (a harness fault must show as such)
            last = traceback.extract_tb(error.__traceback__)[-1]
            expect.problems.append(f"HARNESS ERROR {error!r} at {Path(last.filename).name}:{last.lineno}")
        self.results[number] = not expect.problems
        if expect.problems:
            print(f"FAIL {number} {name}: {'; '.join(expect.problems)[:900]}", flush=True)
        else:
            print(f"PASS {number} {name}", flush=True)

    def finish(self, gate: str) -> int:
        if not self.keep:
            shutil.rmtree(self.work, ignore_errors=True)
        failed = [number for number, passed in self.results.items() if not passed]
        print(f"{gate}: " + (f"FAIL {' '.join(failed)}" if failed else "PASS"))
        return 1 if failed else 0


def take_lock(script: Path, arguments: list[str]) -> None:
    """Runs this gate again under the window-gate lock unless the caller already holds it."""
    if os.environ.get("BOLTTY_GATE_LOCK_HELD") != "1":
        temp = os.environ.get("BOLTTY_GATE_TMP") or os.environ.get("TMPDIR") or "/tmp"
        lock = os.environ.get("BOLTTY_GATE_LOCK") or f"{temp}/boltty-gate.lock"
        env = dict(os.environ, BOLTTY_GATE_LOCK_HELD="1")
        os.execvpe("flock", ["flock", lock, sys.executable, str(script), *arguments], env)


__all__ = [
    "AGENT",
    "BASE_CONFIG",
    "SCREEN",
    "Conn",
    "Expect",
    "Fail",
    "PaneWindow",
    "Program",
    "Suite",
    "chrome_harness",
    "need",
    "short",
    "shown",
    "take_lock",
    "until",
    "wait",
]
