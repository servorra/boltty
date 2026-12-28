#!/usr/bin/env python3
"""Gate for the window's one-line fields: typed spaces and paste.

Usage:
    gate_text_fields.py [--app PATH] [--only ID1,ID2] [--fault NAME] [--keep]

Checks (expected results fixed before the run). Each field has a window of its own. The first group runs first.

TS-<field>  A secret field gives nothing away: with `SENT` on the clipboard and `SENTP` as the primary selection,
            `alpha beta` typed into it and then Ctrl+A, Ctrl+C, Ctrl+Insert, Ctrl+Shift+C, Ctrl+X, Shift+Home,
            Shift+Delete, a double click and a drag over the whole field leave both selections as they were; a hidden
            field's text is in no record or file of the window.

SP-<field>  A space is a character like any other: typing ` a b  c ` (space first, one, two together, last) leaves
            exactly that in the field. The ssh question is read from what ssh got, the side shell's line from what its
            command printed (spaces inside quotes), a hidden API key as eight dots.
TV-<field>  Ctrl+V of `crg`, a line break, `bd`, a tab into an empty field gives `crgbd`, and the command input behind
            stays as it was.
P1  side shell while a program reads a password: after pasting it with a line break at its end the program has not
    been answered; after Enter it has exactly the password.
P2  the same read, the password with a line break in the middle: the program gets nothing, the window's notice is
    "Paste one line at a time here."; then `x` and Enter give it `x`.
P3  after both reads neither pasted text is in the control record, any file of the window's folders or the pane's text.
P4-<field>  API key and sign-in code: a line break in the middle inserts nothing and says "Not pasted: the text has
            more than one line."; white space around the text goes.
P5-<field>  4,096 bytes go in whole (256 in the palette and the find bar); one byte more, pasted into the empty field
            or behind `a`, leaves the field as it was and says so.
P6-<field>  Ctrl+A, a refused paste, then `X`: the field reads `X`, so the refused paste kept the selection.
KB-<field>  After a click inside the field, a typed letter still arrives in it.

Planted faults, and the checks each fails:
  space-not-a-chord          SP-find SP-switcher SP-agents (the fields that read keys as chords)
  secret-copies              every TS
  field-click-drops-keys     KB-history KB-switcher (the find bar is the control and keeps passing)
  field-drops-space          every SP
  paste-keeps-controls       every TV
  paste-cuts-long            every P5
  paste-joins-lines          P2 P4 (a joined password reaches only the program, so P3 has nothing to find)
  paste-refused-deselects    every P6
  side-shell-paste-answers   P1
  side-shell-password-leaks  P3
"""

from __future__ import annotations

import argparse
import os
import shutil
import sys
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
REPO = HERE.parent.parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "side-shell"))

import field_kit as kit
from pane_gate_kit import Expect, PaneWindow, Suite, need, short, take_lock, wait

SPACED = " a b  c "
DIRTY, CLEAN = "crg\nbd\t", "crgbd"
LONG, SHORT_LIMIT = 4096, 256
TOO_LONG = "Not pasted: this field holds at most 4,096 bytes."
TOO_LONG_SHORT = "Not pasted: this field holds at most 256 bytes."
MANY_LINES = "Not pasted: the text has more than one line."
ONE_AT_A_TIME = "Paste one line at a time here."
# Two made-up passwords whose parts appear nowhere else, so a search for them finds only a leak.
PASSWORD = "pw7Qzk9Lm"
BROKEN = ("vQ3xTa", "mZ8rKe")

PALETTE, FIND = kit.Palette(), kit.FindBar()
FILTER, HISTORY, SERVER, RENAME_SYMBOL = kit.SideFilter(), kit.History(), kit.ServerName(), kit.SymbolRename()
ROW = kit.SettingsRow("Appearance", "ui_font_family", "settings")

SPACE_FIELDS: list[kit.Field] = [
    PALETTE,
    kit.OpenFile(),
    FIND,
    FILTER,
    kit.Switcher(),
    HISTORY,
    kit.Rename(),
    kit.HostPicker(),
    kit.AgentPicker(),
    kit.HelpQuestion(),
    kit.ComposeFind(),
    kit.Worktree("Branch"),
    kit.Worktree("From"),
    kit.Worktree("Folder"),
    kit.Worktree("Task"),
    ROW,
    SERVER,
    kit.ApiKey(hidden=False),
    kit.ApiKey(hidden=True),
    kit.SignInCode(),
    kit.SshPrompt(),
    kit.EditorFind(),
    kit.EditorReplace(),
    kit.EditorOutline(),
    RENAME_SYMBOL,
]

PASTE_FIELDS: list[kit.Field] = [
    PALETTE,
    kit.OpenFile(),
    FIND,
    FILTER,
    kit.Switcher(),
    HISTORY,
    kit.AgentPicker(),
    ROW,
    SERVER,
    kit.EditorFind(),
    kit.EditorReplace(),
    kit.EditorOutline(),
    RENAME_SYMBOL,
]

SECRET = "alpha beta"
COPY_KEYS = ("ctrl+a", "ctrl+c", "ctrl+Insert", "ctrl+shift+c", "ctrl+x", "shift+Home", "shift+Delete")

def holds(win: PaneWindow, field: kit.Field, want: str, seconds: float = 3.0) -> str | None:
    """What the field reads once it reads `want`, else what it reads when the time is up."""
    wait(lambda: field.read(win) == want, seconds)
    return field.read(win)


def said(win: PaneWindow, field: kit.Field) -> str:
    """The words where this field's refused paste is told."""
    if field.name == "history":
        return str((kit.landmark(win, "history-panel") or {}).get("detail") or "")
    if field.name == "signin":
        return str((kit.landmark(win, "account-dialog") or {}).get("error") or "")
    place = "notice"
    if field.name == "settings" or field.name.startswith("api-key"):
        place = "error-banner"
    elif field.name == "server":
        place = "server-name-error"
    elif field.name.startswith("editor-"):
        place = "editor-notice"
    return str((kit.landmark(win, place) or {}).get("text") or "")


def paste(win: PaneWindow, text: str) -> None:
    kit.set_clipboard(win, text)
    win.key("ctrl+v")
    time.sleep(0.6)


def spaces(field: kit.Field) -> Callable[[Suite, Expect], None]:
    def check(suite: Suite, expect: Expect) -> None:
        with field.window(suite) as win:
            field.open_empty(win)
            win.type(SPACED)
            time.sleep(0.6)
            if field.name == "api-key-hidden":
                got = field.read(win)
                expect.that(
                    got is not None and len(got) == len(SPACED) and len(set(got)) == 1,
                    f"the hidden field holds {short(got)}, want {len(SPACED)} dots",
                )
            elif field.name == "ssh-prompt":
                expect.equal("what ssh got", field.read(win), SPACED)
            else:
                expect.equal("the field", holds(win, field, SPACED), SPACED)

    return check


def clean_paste(field: kit.Field) -> Callable[[Suite, Expect], None]:
    def check(suite: Suite, expect: Expect) -> None:
        with field.window(suite) as win:
            field.open_empty(win)
            behind = win.input_text() if field.over_pane else None
            paste(win, DIRTY)
            expect.equal("the field", holds(win, field, CLEAN), CLEAN)
            if field.over_pane:
                expect.equal("the command input behind", win.input_text(), behind)

    return check


# ---------------------------------------------------------------- the side shell reading a password


def reader(win: PaneWindow) -> Path:
    """A program in the pane, the side shell open, and in it a program reading a password; returns the file that
    program writes what it read into."""
    import fake_sudo

    tool = win.home / "bin" / "fake-sudo"
    shutil.copy2(Path(fake_sudo.__file__), tool)
    tool.chmod(0o755)
    win.type("sleep 900")
    win.key("Return")
    time.sleep(1.5)
    win.key("ctrl+shift+s")
    need(wait(lambda: (kit.landmark(win, "side-shell-bar") or {}).get("focused") is True, 8), "the side shell opens")
    out = win.home / "read.txt"
    ask(win, out)
    return out


def ask(win: PaneWindow, out: Path) -> None:
    out.unlink(missing_ok=True)
    win.type(f"FAKE_SUDO_OUT={out} {win.home}/bin/fake-sudo")
    win.key("Return")
    need(wait(lambda: kit.landmark(win, "side-shell-secret"), 8), "the side shell knows a password is read")
    time.sleep(0.4)


def one_line_read(win: PaneWindow, out: Path, expect: Expect) -> None:
    paste(win, PASSWORD + "\n")
    time.sleep(1.0)
    expect.that(not out.exists(), "the pasted line break answered the program")
    win.key("Return")
    need(wait(out.exists, 5), "Enter answers the program")
    expect.equal("what the program read", out.read_text(encoding="utf-8"), PASSWORD)


def broken_read(win: PaneWindow, out: Path, expect: Expect) -> None:
    paste(win, "\n".join(BROKEN))
    time.sleep(1.0)
    expect.that(not out.exists(), "a paste of two lines answered the program")
    expect.equal("the notice", str((kit.landmark(win, "notice") or {}).get("text") or ""), ONE_AT_A_TIME)
    win.type("x")
    win.key("Return")
    need(wait(out.exists, 5), "Enter answers the program")
    expect.equal("what the program read after the refusal", out.read_text(encoding="utf-8"), "x")


def p1(suite: Suite, expect: Expect) -> None:
    with suite.window({}) as win:
        one_line_read(win, reader(win), expect)


def p2(suite: Suite, expect: Expect) -> None:
    with suite.window({}) as win:
        broken_read(win, reader(win), expect)


def p3(suite: Suite, expect: Expect) -> None:
    with suite.window({}) as win:
        out = reader(win)
        one_line_read(win, out, Expect())
        ask(win, out)
        broken_read(win, out, Expect())
        need(out.exists(), "both reads ran")
        out.unlink()
        secrets = (PASSWORD, *BROKEN)
        screen = pane_text(win)
        expect.equal("in the pane's text", [s for s in secrets if s in screen], [])
        found: list[str] = []
        for root, _, names in os.walk(win.work):
            for name in names:
                path = Path(root) / name
                if not path.is_file() or path.is_symlink():
                    continue
                data = path.read_bytes()
                found += [f"{path.relative_to(win.work)}: {s}" for s in secrets if s.encode() in data]
        expect.equal("in the files of the window", found, [])


def pane_text(win: PaneWindow) -> str:
    """The first pane's screen and its whole history, which the server gives 64 lines at a time."""
    seen, offset = [], 0
    while True:
        reply = win.owner.call(4, "screen", tab_id=win.pane_of(0), history_offset=offset, history_limit=64)
        seen.append(repr(reply))
        offset = reply["history"]["next_offset"]
        if offset >= reply["history"]["total"]:
            return "".join(seen)


# ---------------------------------------------------------------- refusals and limits


def secret_lines(field: kit.Field, dots: Callable[[str], bool]) -> Callable[[Suite, Expect], None]:
    def check(suite: Suite, expect: Expect) -> None:
        with field.window(suite) as win:
            field.open_empty(win)
            paste(win, "ab\ncd")
            expect.equal("the field after two lines", field.read(win), "")
            expect.equal("what is told", said(win, field), MANY_LINES)
            paste(win, "  abc \n")
            got = field.read(win)
            expect.that(got is not None and dots(got), f"the field after `  abc ` and a line break: {short(got)}")

    return check


def limit(field: kit.Field, most: int, words: str) -> Callable[[Suite, Expect], None]:
    def check(suite: Suite, expect: Expect) -> None:
        with field.window(suite) as win:
            field.open_empty(win)
            paste(win, "a" * (most + 1))
            expect.equal("the empty field after one byte too many", field.read(win), "")
            expect.equal("what is told", said(win, field), words)
            win.type("a")
            paste(win, "b" * most)
            expect.equal("the field behind `a`", field.read(win), "a")
            field.clear(win)
            paste(win, "c" * most)
            got = holds(win, field, "c" * most, 6.0)
            expect.equal("characters taken at the limit", None if got is None else len(got), most)

    return check


def kept_selection(field: kit.Field, most: int) -> Callable[[Suite, Expect], None]:
    def check(suite: Suite, expect: Expect) -> None:
        with field.window(suite) as win:
            field.open_empty(win)
            win.type("old")
            time.sleep(0.4)
            win.key("ctrl+a")
            paste(win, "a" * (most + 1))
            expect.equal("the field after the refused paste", field.read(win), "old")
            win.type("X")
            expect.equal("the field after typing", holds(win, field, "X"), "X")

    return check


# ---------------------------------------------------------------- secrets and clicks


def box_of(win: PaneWindow, field: kit.Field) -> list[int]:
    if field.name == "history":
        control = kit.control_of(win, "history-panel")
    elif field.name == "ssh-prompt":
        control = kit.control_of(win, "ssh-dialog", "Answer")
    else:
        control = field.control(win)
    return need(control, f"the field {field.name} has a box")["box"]


def click_at(win: PaneWindow, x: int, y: int, times: int = 1) -> None:
    win.move(x, y)
    time.sleep(0.15)
    for _ in range(times):
        win.x("click", "1")
        time.sleep(0.05)
    time.sleep(0.4)


def never_copies(field: kit.Field, show: bool = False) -> Callable[[Suite, Expect], None]:
    """`show`: press the field's Show button first, after which the secret is drawn and still not to be copied."""

    def check(suite: Suite, expect: Expect) -> None:
        with field.window(suite) as win:
            field.open_empty(win)
            if show:
                button = next(
                    c for c in (win.screen("ssh-dialog") or {}).get("controls", []) if c.get("label") == "Show"
                )
                left, top, width, height = button["box"]
                click_at(win, left + width // 2, top + height // 2)
                field.open_empty(win)
            win.type(SECRET)
            time.sleep(0.4)
            kit.set_clipboard(win, "SENT")
            kit.set_clipboard(win, "SENTP", "primary")

            def kept(after: str) -> bool:
                held = (kit.read_selection(win, "clipboard"), kit.read_selection(win, "primary"))
                return expect.equal(f"clipboard and primary after {after}", held, ("SENT", "SENTP"))

            for key in COPY_KEYS:
                win.key(key)
                time.sleep(0.3)
                if not kept(key):
                    return
            left, top, width, height = box_of(win, field)
            middle = top + height // 2
            click_at(win, left + width // 3, middle, times=2)
            if not kept("a double click"):
                return
            win.move(left + 3, middle)
            time.sleep(0.15)
            win.x("mousedown", "1")
            win.move(left + width - 3, middle)
            time.sleep(0.2)
            win.x("mouseup", "1")
            time.sleep(0.4)
            kept("a drag over the field")
            if not show and field.name != "api-key-shown":
                found = []
                for root, _, names in os.walk(win.work):
                    for name in names:
                        path = Path(root) / name
                        if path.is_file() and not path.is_symlink() and SECRET.encode() in path.read_bytes():
                            found.append(str(path.relative_to(win.work)))
                expect.equal("files of the window holding the secret", found, [])

    return check


def keeps_keyboard(field: kit.Field) -> Callable[[Suite, Expect], None]:
    def check(suite: Suite, expect: Expect) -> None:
        with field.window(suite) as win:
            field.open_empty(win)
            win.type("a")
            expect.equal("before the click", holds(win, field, "a"), "a")
            left, top, width, height = box_of(win, field)
            click_at(win, left + width // 2, top + height // 2)
            win.type("b")
            time.sleep(0.6)
            got = field.read(win)
            expect.that(got is not None and sorted(got) == ["a", "b"], f"after a click and `b`: {short(got)}")

    return check


def side_shell_spaces(suite: Suite, expect: Expect) -> None:
    with suite.window({}) as win:
        win.type("sleep 900")
        win.key("Return")
        time.sleep(1.5)
        win.key("ctrl+shift+s")
        need(wait(lambda: (kit.landmark(win, "side-shell-bar") or {}).get("focused") is True, 8), "the shell opens")
        out = win.home / "printed.txt"
        win.type(f"printf %s '{SPACED}' >{out}")
        win.key("Return")
        need(wait(out.exists, 8), "the side shell's command runs")
        time.sleep(0.4)
        expect.equal("what the command printed", out.read_text(encoding="utf-8"), SPACED)


CHECKS: dict[str, tuple[str, Callable[[Suite, Expect], Any]]] = {
    "TS-api-key-hidden": ("secret-never-copies", never_copies(kit.ApiKey(hidden=True))),
    "TS-api-key-shown": ("secret-never-copies", never_copies(kit.ApiKey(hidden=False))),
    "TS-endpoint-token": ("secret-never-copies", never_copies(kit.EndpointToken())),
    "TS-ssh-prompt": ("secret-never-copies", never_copies(kit.SshPrompt())),
    "TS-ssh-prompt-shown": ("secret-never-copies", never_copies(kit.SshPrompt(), show=True)),
    "KB-history": ("click-keeps-keyboard", keeps_keyboard(HISTORY)),
    "KB-switcher": ("click-keeps-keyboard", keeps_keyboard(kit.Switcher())),
    "KB-find": ("click-keeps-keyboard", keeps_keyboard(FIND)),
    **{f"SP-{f.name}": ("spaces", spaces(f)) for f in SPACE_FIELDS},
    "SP-side-shell": ("spaces", side_shell_spaces),
    **{f"TV-{f.name}": ("controls-left-out", clean_paste(f)) for f in PASTE_FIELDS},
    "P1": ("password-line-end", p1),
    "P2": ("password-two-lines", p2),
    "P3": ("password-nowhere", p3),
    "P4-api-key": ("secret-lines", secret_lines(kit.ApiKey(hidden=True), lambda got: len(got) == 3)),
    "P4-signin": ("secret-lines", secret_lines(kit.SignInCode(), lambda got: got == "abc")),
    "P5-settings": ("limit", limit(ROW, LONG, TOO_LONG)),
    "P5-history": ("limit", limit(HISTORY, LONG, TOO_LONG)),
    "P5-find": ("limit", limit(FIND, SHORT_LIMIT, TOO_LONG_SHORT)),
    "P5-palette": ("limit", limit(PALETTE, SHORT_LIMIT, TOO_LONG_SHORT)),
    "P6-history": ("selection-kept", kept_selection(HISTORY, LONG)),
    "P6-filter": ("selection-kept", kept_selection(FILTER, LONG)),
    "P6-settings": ("selection-kept", kept_selection(ROW, LONG)),
    "P6-server": ("selection-kept", kept_selection(SERVER, LONG)),
    "P6-editor-rename": ("selection-kept", kept_selection(RENAME_SYMBOL, LONG)),
}


def group(prefix: str) -> tuple[str, ...]:
    return tuple(name for name in CHECKS if name.startswith(prefix))


# fault -> the checks it must fail, as the header says (gate-final.sh reads this map).
FAULTS = {
    "space-not-a-chord": ("SP-find", "SP-switcher", "SP-agents"),
    "secret-copies": group("TS-"),
    "field-click-drops-keys": ("KB-history", "KB-switcher"),
    "field-drops-space": group("SP-"),
    "paste-keeps-controls": group("TV-"),
    "paste-cuts-long": group("P5-"),
    "paste-joins-lines": ("P2", *group("P4-")),
    "paste-refused-deselects": group("P6-"),
    "side-shell-paste-answers": ("P1",),
    "side-shell-password-leaks": ("P3",),
}


def main() -> int:
    parser = argparse.ArgumentParser(description=(__doc__ or "").split("\n", 1)[0])
    parser.add_argument("--app", default=os.environ.get("BOLTTY_BIN") or str(REPO / "target/release/boltty"))
    parser.add_argument("--fault", choices=FAULTS)
    parser.add_argument("--only", help="comma-separated check names")
    parser.add_argument("--keep", action="store_true")
    arguments = parser.parse_args()
    wanted = arguments.only.split(",") if arguments.only else list(CHECKS)
    if unknown := [name for name in wanted if name not in CHECKS]:
        parser.error(f"unknown checks: {unknown}")
    take_lock(Path(__file__).resolve(), sys.argv[1:])
    app = Path(arguments.app).resolve()
    if not app.is_file():
        print(f"gate-text-fields: FAIL no window binary at {app}")
        return 1
    suite = Suite(app, arguments.fault, arguments.keep, "tf")
    for name in wanted:
        title, check = CHECKS[name]
        suite.run(name, title, check)
    return suite.finish("gate-text-fields")


if __name__ == "__main__":
    sys.exit(main())
