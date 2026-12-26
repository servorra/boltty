"""The window's one-line fields, for the gates that type and paste into them.

Each field is opened in a window of its own. `window(suite)` gives that window, `open_empty(win)` leaves the field
open, empty and holding the keyboard, and `read(win)` returns its text as the control record holds it.

The palette, the agent picker and the host picker draw their field as the `popover-input` landmark; its line has to
carry the typed text as `text`, and a window that records none fails a check with that reason.
"""

from __future__ import annotations

import atexit
import contextlib
import os
import shutil
import subprocess
import sys
import tempfile
import time
from collections.abc import Iterator
from contextlib import contextmanager
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
for _part in ("history-panel", "ai-help", "side-tabs", "accounts", "signin", "remote", "editor"):
    sys.path.insert(0, str(HERE.parent / _part))

from pane_gate_kit import Fail, PaneWindow, Suite, need, shown, wait

_OWNERS: list[subprocess.Popen] = []
atexit.register(lambda: [process.kill() for process in _OWNERS])


def landmark(win: PaneWindow, name: str) -> dict[str, Any] | None:
    """The first drawn line of the landmark `name`, whatever its index, in any kind of gate window."""
    latest = {line.get("index", 0): line for line in win.records()
              if line.get("record") == "landmark" and line.get("name") == name}
    return next((line for _, line in sorted(latest.items()) if shown(line)), None)


def set_clipboard(win: PaneWindow, text: str, selection: str = "clipboard") -> None:
    """Puts `text` on a selection (`clipboard` or `primary`) of the window's display."""
    process = subprocess.Popen(
        ["xclip", "-selection", selection, "-i", "-quiet"],
        env=win.env, stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
    )
    assert process.stdin
    process.stdin.write(text.encode())
    process.stdin.close()
    _OWNERS.append(process)
    time.sleep(0.4)


def read_selection(win: PaneWindow, selection: str) -> str:
    """What the display's `clipboard` or `primary` selection holds."""
    result = subprocess.run(
        ["xclip", "-selection", selection, "-o"], env=win.env, capture_output=True, timeout=5, check=False
    )
    return result.stdout.decode(errors="replace")


def control_of(
    win: PaneWindow,
    screen: str,
    label: str | None = None,
    group: str | None = None,
    inside: list[int] | None = None,
    nth: int = 0,
    whole: bool = True,
) -> dict[str, Any] | None:
    """The `nth` field control drawn on `screen`, filtered by label, group and the box that holds it. With `whole` a
    control that reaches past the edge of its scrolling body is left out."""
    found = []
    for control in (win.screen(screen) or {}).get("controls", []):
        box = control.get("box") or [0, 0, 0, 0]
        if control.get("kind") != "field" or not any(box) or (whole and not control.get("visible", True)):
            continue
        if label is not None and control.get("label") != label:
            continue
        if group is not None and control.get("group") != group:
            continue
        if inside is not None and not (
            inside[0] <= box[0] + 1 <= inside[0] + inside[2] and inside[1] <= box[1] + 1 <= inside[1] + inside[3]
        ):
            continue
        found.append(control)
    return found[nth] if len(found) > nth else None


def backspaces(win: PaneWindow, count: int) -> None:
    for _ in range(count):
        win.x("key", "BackSpace")


class Field:
    """One field of the window. `over_pane`: a key or a paste that missed it would reach the command input."""

    name = ""
    over_pane = True

    @contextmanager
    def window(self, suite: Suite) -> Iterator[PaneWindow]:
        with suite.window(self.config()) as win:
            self.prepare(win)
            yield win

    def config(self) -> dict[str, Any]:
        return {}

    def prepare(self, win: PaneWindow) -> None:
        """What has to be there before the field can be opened."""

    def open_empty(self, win: PaneWindow) -> None:
        raise NotImplementedError

    def read(self, win: PaneWindow) -> str | None:
        raise NotImplementedError

    def clear(self, win: PaneWindow) -> None:
        win.key("ctrl+a", "BackSpace")
        backspaces(win, len(self.read(win) or "") + 2)
        time.sleep(0.4)


class Control(Field):
    """A field the record holds as a control with `field_text`."""

    screen = "main-window"
    label: str | None = None
    group: str | None = None

    def control(self, win: PaneWindow) -> dict[str, Any] | None:
        return control_of(win, self.screen, self.label, self.group)

    def read(self, win: PaneWindow) -> str | None:
        control = self.control(win)
        return None if control is None else str(control.get("field_text") or "")

    def opening(self, win: PaneWindow) -> None:
        raise NotImplementedError

    def open_empty(self, win: PaneWindow) -> None:
        self.opening(win)
        need(wait(lambda: self.control(win), 6), f"{self.name} opens")
        time.sleep(0.4)
        self.clear(win)


class Popover(Field):
    """A field drawn as the `popover-input` landmark, whose line carries the typed text."""

    def opening(self, win: PaneWindow) -> None:
        raise NotImplementedError

    def shows(self, win: PaneWindow) -> Any:
        return landmark(win, "popover-input")

    def open_empty(self, win: PaneWindow) -> None:
        self.opening(win)
        need(wait(lambda: self.shows(win), 6), f"{self.name} opens")
        time.sleep(0.4)

    def read(self, win: PaneWindow) -> str | None:
        line = landmark(win, "popover-input")
        if line is None:
            return None
        if "text" not in line:
            raise Fail(f"the record holds no text for {self.name} (landmark popover-input has no `text`)")
        return str(line["text"])


class Palette(Popover):
    name = "palette"

    def opening(self, win: PaneWindow) -> None:
        win.key("ctrl+shift+p")


class AgentPicker(Popover):
    """The picker's line has no landmark of its own, so reading it fails until the window records one."""

    name = "agents"

    def shows(self, win: PaneWindow) -> Any:
        return (win.screen("agent-picker") or {}).get("controls")

    def read(self, win: PaneWindow) -> str | None:
        if landmark(win, "popover-input") is None:
            raise Fail("the record holds no text for the agent picker (no landmark popover-input)")
        return super().read(win)

    def opening(self, win: PaneWindow) -> None:
        win.key("ctrl+shift+g")


class HostPicker(Popover):
    name = "host"

    def opening(self, win: PaneWindow) -> None:
        win.palette_run("Connect to host…")


class OpenFile(Control):
    name = "open"

    def opening(self, win: PaneWindow) -> None:
        win.key("ctrl+shift+o")

    def control(self, win: PaneWindow) -> dict[str, Any] | None:
        return control_of(win, "main-window", "Open file") or control_of(win, "open-file", "Open file")


class FindBar(Control):
    """The find bar's control is labelled with its query, or with its placeholder while it is empty."""

    name = "find"
    PLACEHOLDER = "Find in this pane"

    def opening(self, win: PaneWindow) -> None:
        win.key("ctrl+shift+f")

    def control(self, win: PaneWindow) -> dict[str, Any] | None:
        return control_of(win, "find-bar")

    def read(self, win: PaneWindow) -> str | None:
        control = self.control(win)
        if control is None:
            return None
        label = str(control.get("label") or "")
        return "" if label == self.PLACEHOLDER else label


class SideFilter(Control):
    name = "filter"
    label = "Filter tabs"

    def config(self) -> dict[str, Any]:
        return {"tab_style": "vertical"}

    def opening(self, win: PaneWindow) -> None:
        win.click_control(need(wait(lambda: self.control(win), 6), "the side tabs have a filter"))


class Switcher(Control):
    name = "switcher"
    screen = "project-switcher"
    label = "Filter projects"

    def config(self) -> dict[str, Any]:
        return {"tab_style": "vertical"}

    def opening(self, win: PaneWindow) -> None:
        win.key("ctrl+alt+p")


class History(Field):
    name = "history"

    @contextmanager
    def window(self, suite: Suite) -> Iterator[PaneWindow]:
        import gate_history_panel as history

        with history.history_window(suite) as win:
            yield win

    def open_empty(self, win: PaneWindow) -> None:
        win.key("ctrl+r")
        need(wait(lambda: landmark(win, "history-panel"), 6), "the history panel opens")
        time.sleep(0.4)

    def read(self, win: PaneWindow) -> str | None:
        line = landmark(win, "history-panel")
        return None if line is None else str(line.get("query") or "")


class Rename(Field):
    name = "rename"

    def config(self) -> dict[str, Any]:
        return {"tab_style": "vertical"}

    def open_empty(self, win: PaneWindow) -> None:
        win.key("ctrl+shift+r")
        need(wait(lambda: landmark(win, "tab-rename-field"), 6), "the rename field opens")
        time.sleep(0.4)
        self.clear(win)

    def read(self, win: PaneWindow) -> str | None:
        line = landmark(win, "tab-rename-field")
        return None if line is None else str(line.get("text") or "")


class Worktree(Control):
    screen = "worktree-dialog"

    def __init__(self, label: str) -> None:
        self.label, self.name = label, f"worktree-{label.lower()}"

    def prepare(self, win: PaneWindow) -> None:
        env = dict(os.environ, HOME=str(win.home))
        first = ["-c", "user.name=gate", "-c", "user.email=gate@invalid", "commit", "-q", "--allow-empty"]
        for args in (["init", "-q"], [*first, "-m", "first"]):
            subprocess.run(["git", "-C", str(win.home / "HIH"), *args], check=True, env=env)
        time.sleep(2)

    def opening(self, win: PaneWindow) -> None:
        win.palette_run("New worktree tab")
        need(wait(lambda: self.control(win), 8), "the worktree dialog opens")
        win.click_control(self.control(win))


class HelpQuestion(Field):
    name = "help"

    def control(self, win: PaneWindow) -> dict[str, Any] | None:
        composer = landmark(win, "help-composer")
        return None if composer is None else control_of(win, "main-window", inside=composer["box"])

    def open_empty(self, win: PaneWindow) -> None:
        win.key("ctrl+shift+h")
        composer = need(wait(lambda: landmark(win, "help-composer"), 6), "the help panel opens")
        time.sleep(0.4)
        if composer.get("focused") is not True:
            win.click_box(composer["box"])

    def read(self, win: PaneWindow) -> str | None:
        control = self.control(win)
        return None if control is None else str(control.get("field_text") or "")


class ComposeFind(Field):
    name = "compose-find"
    over_pane = False

    def find(self, win: PaneWindow) -> dict[str, Any] | None:
        found = (landmark(win, "compose-box") or {}).get("find")
        return found if isinstance(found, dict) else None

    def open_empty(self, win: PaneWindow) -> None:
        win.key("ctrl+shift+Return")
        need(wait(lambda: landmark(win, "compose-box"), 6), "the compose box opens")
        time.sleep(0.4)
        win.key("ctrl+f")
        need(wait(lambda: self.find(win), 4), "the box's find opens")

    def read(self, win: PaneWindow) -> str | None:
        found = self.find(win)
        return None if found is None else str(found.get("query") or "")


class SettingsRow(Field):
    over_pane = False

    def __init__(self, page: str, key: str, name: str) -> None:
        self.page, self.key_name, self.name = page, key, name

    def control(self, win: PaneWindow, whole: bool = True) -> dict[str, Any] | None:
        return control_of(win, "settings", group=f"row:{self.key_name}", whole=whole)

    def open_empty(self, win: PaneWindow) -> None:
        win.open_settings(self.page)
        need(win.settings_row(self.key_name), f"the {self.page} page has a row {self.key_name}")
        win.click_control(need(self.control(win), f"{self.key_name} has a field"))
        time.sleep(0.4)
        self.clear(win)

    def read(self, win: PaneWindow) -> str | None:
        # The banner that tells a refused paste takes room from the page, so the field can end a pixel below it.
        control = self.control(win, whole=False)
        return None if control is None else str(control.get("field_text") or "")


class ServerName(Control):
    name = "server"
    screen = "settings"
    label = "Name"
    over_pane = False

    def opening(self, win: PaneWindow) -> None:
        win.open_settings("Servers")

        def add() -> dict[str, Any] | None:
            controls = (win.screen("settings") or {}).get("controls", [])
            return next(
                (c for c in controls if str(c.get("label", "")).startswith("Add a server") and any(c.get("box") or [])),
                None,
            )

        win.click_box(need(wait(add, 6), "the Servers page offers Add a server")["box"])


class ApiKey(Field):
    """A provider's key field. Hidden, the record holds one dot for each character."""

    over_pane = False

    def __init__(self, hidden: bool) -> None:
        self.hidden = hidden
        self.name = "api-key-hidden" if hidden else "api-key-shown"

    @contextmanager
    def window(self, suite: Suite) -> Iterator[PaneWindow]:
        import accounts_kit as accounts

        with accounts.kit.PrivateKeyring() as keyring, accounts.window(suite.app, None, keyring, fault=suite.fault) as win:
            accounts.open_accounts(win)
            # A card that also offers a sign-in names the way to its key field differently.
            accounts.press(win, "openai", "Use a key" if accounts.button(win, "openai", "Use a key") else "Set up")
            accounts.reveal(win, "openai", "OpenAI API key", "field")
            if not self.hidden:
                accounts.press(win, "openai", "Show")
            yield win

    def control(self, win: PaneWindow) -> dict[str, Any] | None:
        return control_of(win, "settings", "OpenAI API key")

    def open_empty(self, win: PaneWindow) -> None:
        control = need(wait(lambda: self.control(win), 6), "the API key field shows")
        win.click_box(control["box"])
        time.sleep(0.4)

    def read(self, win: PaneWindow) -> str | None:
        control = self.control(win)
        return None if control is None else str(control.get("field_text") or "")


class EndpointToken(ApiKey):
    """The token field of the form that adds a local endpoint; it draws one dot for each character."""

    name = "endpoint-token"

    def __init__(self) -> None:
        self.hidden = True

    @contextmanager
    def window(self, suite: Suite) -> Iterator[PaneWindow]:
        import accounts_kit as accounts

        with accounts.kit.PrivateKeyring() as keyring, accounts.window(suite.app, None, keyring, fault=suite.fault) as win:
            accounts.open_accounts(win)
            accounts.press(win, "local", "Set up")
            accounts.press(win, "local", "Add endpoint")
            accounts.reveal(win, "local", "Token (optional)", "field")
            yield win

    def control(self, win: PaneWindow) -> dict[str, Any] | None:
        return control_of(win, "settings", "Token (optional)")


class SignInCode(Field):
    """Anthropic's paste field in the sign-in dialog that waits for the browser, the one sign-in with such a field.
    The provider, the keyring and the browser are the sign-in gate's stand-ins."""

    name = "signin"
    over_pane = False
    LABEL = "Paste the code or the address you land on"

    @contextmanager
    def window(self, suite: Suite) -> Iterator[PaneWindow]:
        import gate_signin_window as signin

        with signin.Rig(suite.app, suite.fault, suite.keep) as rig:
            signin.consent(rig.win, "anthropic")
            signin.dlg_press(rig.win, "Open browser to sign in")
            need(signin.wait_dialog(rig.win, "waiting"), "the dialog waits for the browser")
            yield rig.win

    def control(self, win: PaneWindow) -> dict[str, Any] | None:
        return control_of(win, "settings", self.LABEL)

    def open_empty(self, win: PaneWindow) -> None:
        control = need(wait(lambda: self.control(win), 8), "the sign-in dialog has its paste field")
        win.click_box(control["box"])
        time.sleep(0.4)

    def read(self, win: PaneWindow) -> str | None:
        control = self.control(win)
        return None if control is None else str(control.get("field_text") or "")


class EditorField(Control):
    """A field of the editor's own, over a Rust file."""

    keys = ""
    over_pane = False

    def prepare(self, win: PaneWindow) -> None:
        source = win.home / "HIH" / "fields.rs"
        source.write_text("fn alpha() {}\nfn beta() {}\n", encoding="utf-8")
        win.key("ctrl+shift+o")
        need(wait(lambda: OpenFile().control(win), 6), "Open file opens")
        win.type(str(source))
        win.key("Return")
        need(wait(lambda: landmark(win, "editor-pane"), 8), "the editor opens")
        time.sleep(1.2)

    def opening(self, win: PaneWindow) -> None:
        box = need(landmark(win, "editor-text"), "the editor shows text")["box"]
        win.click_box([box[0], box[1], box[2], min(box[3], 40)])
        win.key(self.keys)


class EditorFind(EditorField):
    name, keys = "editor-find", "ctrl+f"

    def control(self, win: PaneWindow) -> dict[str, Any] | None:
        line = landmark(win, "editor-find")
        return None if line is None else control_of(win, "main-window", inside=line["box"])


class EditorReplace(EditorField):
    name, keys = "editor-replace", "ctrl+h"

    def control(self, win: PaneWindow) -> dict[str, Any] | None:
        line = landmark(win, "editor-find")
        return None if line is None else control_of(win, "main-window", inside=line["box"], nth=1)

    def opening(self, win: PaneWindow) -> None:
        super().opening(win)
        win.click_control(need(wait(lambda: self.control(win), 6), "the replace field shows"))


class EditorOutline(EditorField):
    name, keys, label = "editor-outline", "ctrl+shift+period", "Filter symbols"


class EditorGoto(EditorField):
    name, keys = "editor-goto", "ctrl+g"

    def control(self, win: PaneWindow) -> dict[str, Any] | None:
        line = landmark(win, "editor-goto")
        return None if line is None else control_of(win, "main-window", inside=line["box"])


class SideShellLine(Field):
    """The side shell's line, over a pane in which a program runs. It is no control: the record speaks of it in the
    landmark `side-shell-input`."""

    name = "side-shell"
    over_pane = False

    def prepare(self, win: PaneWindow) -> None:
        win.type("sleep 900")
        win.key("Return")
        time.sleep(1.5)

    def open_empty(self, win: PaneWindow) -> None:
        win.key("ctrl+shift+s")
        need(wait(lambda: (landmark(win, "side-shell-bar") or {}).get("focused") is True, 8), "the side shell opens")
        time.sleep(0.4)

    def read(self, win: PaneWindow) -> str | None:
        line = landmark(win, "side-shell-input")
        return None if line is None else str(line.get("field_text") or "")


class SymbolRename(Field):
    """The editor's rename field, opened by F2 with a stand-in language server."""

    name = "editor-rename"
    over_pane = False

    @contextmanager
    def window(self, suite: Suite) -> Iterator[PaneWindow]:
        # The pane gate reads its binary and options when it is imported.
        os.environ["BOLTTY_BIN"] = str(suite.app)
        saved, sys.argv = sys.argv, sys.argv[:1]
        try:
            import gate_lsp_pane as lsp
        finally:
            sys.argv = saved
        lsp.APP, lsp.FAULT = suite.app, suite.fault
        story = lsp.Story()
        try:
            time.sleep(1.5)
            story.open("main.rs")
            story.go_to(3, 23)
            yield story.win
        finally:
            story.close()

    def control(self, win: PaneWindow) -> dict[str, Any] | None:
        return control_of(win, "main-window", group="editor-rename")

    def open_empty(self, win: PaneWindow) -> None:
        win.key("F2")
        need(wait(lambda: self.control(win), 6), "the rename field opens")
        time.sleep(0.4)
        self.clear(win)

    def read(self, win: PaneWindow) -> str | None:
        control = self.control(win)
        return None if control is None else str(control.get("field_text") or "")


class SshPrompt(Field):
    """ssh's question in a window for a remote host. ssh is a script that asks through SSH_ASKPASS and writes down
    each answer, so the text is read from what ssh got: reading presses Enter."""

    name = "ssh-prompt"
    over_pane = False

    @contextmanager
    def window(self, suite: Suite) -> Iterator[PaneWindow]:
        import gate_remote_window as remote

        folder = suite.folder()
        tools = folder / "bin"
        tools.mkdir()
        self.answers = folder / "answers"
        self.answers.write_bytes(b"")
        script = tools / "ssh"
        script.write_text(
            '#!/bin/sh\ncase " $* " in *" -G "*) exit 0 ;; *" -O "*) exit 1 ;; esac\n'
            'while :; do\n  a=$("$SSH_ASKPASS" "gate@gatehost\'s password: ") || exit 255\n'
            f"  printf '%s\\n' \"$a\" >> {self.answers}\n  sleep 0.3\ndone\n",
            encoding="utf-8",
        )
        script.chmod(0o755)
        # ssh's connection sockets need a short runtime folder (at most 49 bytes with `/boltty/ssh`).
        runtime = tempfile.mkdtemp(prefix="c")
        extra = {"PATH": f"{tools}:{os.environ['PATH']}", "XDG_RUNTIME_DIR": runtime}
        with contextlib.ExitStack() as cleanup, suite.window({}, extra_env=extra) as local:
            cleanup.callback(shutil.rmtree, runtime, ignore_errors=True)
            before = set(remote.remote_windows(local))
            local.palette_run("Connect to host…")
            time.sleep(0.6)
            local.type("gatehost")
            time.sleep(0.4)
            local.key("Return")
            pid = need(wait(lambda: (set(remote.remote_windows(local)) - before) or None, 20), "a remote window opens")
            win = remote.RemoteWindow(local, min(pid))
            try:
                yield win
            finally:
                win.close()

    def open_empty(self, win: PaneWindow) -> None:
        control = need(wait(lambda: control_of(win, "ssh-dialog", "Answer"), 20), "ssh asks its question")
        left, top, width, height = control["box"]
        win.move(left + width // 2, top + height // 2)
        time.sleep(0.15)
        win.x("click", "1")
        time.sleep(0.4)

    def read(self, win: PaneWindow) -> str | None:
        count = len(self.answers.read_text(errors="replace").split("\n"))
        win.key("Return")
        if not wait(lambda: len(self.answers.read_text(errors="replace").split("\n")) > count, 8):
            return None
        return self.answers.read_text(errors="replace").split("\n")[-2]
