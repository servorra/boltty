#!/usr/bin/env python3
"""Gate for Escape in the editor's popups and in the question before an unsaved tab closes.

Usage:
    gate_popup_escape.py [--app PATH] [--only ID1,ID2] [--fault NAME] [--keep]

Checks (expected results fixed before the run, from docs/editor.md and docs/terminal.md). Each has a window of its own
with proj/src/main.rs open and the stand-in language server. "Gone" means no longer drawn; "the code has the keyboard"
means the next letter typed is in the editor's text and the terminal's command input still holds what it held.

E-<popup>        the popup is opened, Escape is pressed at once: it is gone and the code has the keyboard
E-<popup>-click  the same after a click inside the popup (on its field, its margin or its middle, so that the click
                 runs nothing)
                 popups: outline (Ctrl+Shift+.), goto (Ctrl+G), find (Ctrl+F), replace (Ctrl+H), rename (F2),
                 completion (Ctrl+Space), signature (Ctrl+Shift+Space), actions (Ctrl+. on a problem), hover
                 (Ctrl+K Ctrl+I), problem (F8), menu (right-click; its keys are none)
Q-question       an unsaved tab, Ctrl+W, Escape: the question is gone, the tab stays with its text, the code has the
                 keyboard
Q-question-click the same after a click on the question's words
Q-window         an unsaved tab, the window is asked to close and waits; "Show", Escape: as Q-question, the window
                 stays, and saving the file afterwards does not close it
Q-window-click   the same after a click on the question's words

The planted fault `escape-leaves-popup` must fail E-outline, E-outline-click, E-rename-click, Q-question,
Q-question-click, Q-window and Q-window-click, and no other.

Prints "PASS Xn" or "FAIL Xn: why" per check, then "gate-popup-escape: PASS" (exit 0) or "gate-popup-escape: FAIL ..."
(exit 1).
"""

from __future__ import annotations

import argparse
import os
import sys
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
REPO = HERE.parent.parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "window-chrome"))
sys.path.insert(0, str(HERE.parent / "remote"))

GATE = "gate-popup-escape"
# fault -> the checks it must fail, as the header says (gate-final.sh reads this map).
FAULTS = {
    "escape-leaves-popup": (
        "E-outline",
        "E-outline-click",
        "E-rename-click",
        "Q-question",
        "Q-question-click",
        "Q-window",
        "Q-window-click",
    ),
}


def parse() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=(__doc__ or "").split("\n", 1)[0])
    parser.add_argument("--app", default=os.environ.get("BOLTTY_BIN") or str(REPO / "target/release/boltty"))
    parser.add_argument("--fault", choices=FAULTS)
    parser.add_argument("--only", help="comma-separated check names")
    parser.add_argument("--keep", action="store_true")
    return parser.parse_args()


ARGS = parse()
os.environ["BOLTTY_BIN"] = str(Path(ARGS.app).resolve())
sys.argv = sys.argv[:1]

import gate_lsp_pane as lsp  # it reads the app and the arguments when imported
import gate_remote_window as remote

lsp.APP, lsp.FAULT, lsp.KEEP = Path(ARGS.app).resolve(), ARGS.fault, ARGS.keep


class Fail(Exception):
    """A step of a check could not be taken."""


def wait(probe: Callable[[], Any], seconds: float = 6.0) -> Any:
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if value := probe():
            return value
        time.sleep(0.1)
    return None


def need(value: Any, what: str) -> Any:
    if not value:
        raise Fail(what)
    return value


def drawn(story: Any, name: str) -> list[int] | None:
    """The box of the landmark or surface `name` while it is on screen."""
    story.update()
    found = None
    for line in story.win.records():
        if line.get("name") == name and line.get("record") in ("landmark", "surface"):
            found = line.get("box")
    return found if found and any(found) else None


def button(story: Any, label: str) -> list[int] | None:
    return next((c["box"] for c in story.controls() if c["label"] == label and any(c.get("box") or [])), None)


def click(story: Any, x: int, y: int, mouse: str = "1") -> None:
    story.win.move(x, y)
    time.sleep(0.3)
    story.win.x("click", mouse)
    time.sleep(0.6)


def code(story: Any) -> list[str]:
    story.update()
    return list(story.text().get("lines") or [])


def terminal(story: Any) -> str:
    story.update()
    return str((story.present("command-input") or {}).get("text", ""))


def code_has_keyboard(story: Any, problems: list[str]) -> None:
    """Types one letter and says where it went."""
    before, line = code(story), terminal(story)
    story.win.type("Z")
    time.sleep(0.8)
    if code(story) == before:
        problems.append("the next letter did not reach the code")
    if terminal(story) != line:
        problems.append(f"the terminal's input changed from {line!r} to {terminal(story)!r}")


def change(story: Any) -> None:
    """One letter typed and taken back: the stand-in server then tells the file's problem."""
    story.win.type("q")
    story.win.key("BackSpace")
    time.sleep(1.5)


# Where a click inside a popup runs nothing: on its field, on its margin, or in the middle of a card of words.
def on_field(box: list[int]) -> tuple[int, int]:
    return box[0] + min(60, box[2] // 2), box[1] + min(box[3] // 2, 18)


def on_margin(box: list[int]) -> tuple[int, int]:
    return box[0] + box[2] // 2, box[1] + 2


def in_middle(box: list[int]) -> tuple[int, int]:
    return box[0] + box[2] // 2, box[1] + box[3] // 2


def keys(*chords: str) -> Callable[[Any], None]:
    return lambda story: story.win.key(*chords)


def problem_keys(*chords: str) -> Callable[[Any], None]:
    def opening(story: Any) -> None:
        change(story)
        story.win.key("F8")
        time.sleep(0.8)
        if chords:
            story.win.key(*chords)

    return opening


def right_click(story: Any) -> None:
    box = need(drawn(story, "editor-text"), "the editor's text is drawn")
    click(story, box[0] + 160, box[1] + 30, "3")


# name: how it opens, the record that shows it, where a click inside it goes
POPUPS: dict[str, tuple[Callable[[Any], None], str, Callable[[list[int]], tuple[int, int]]]] = {
    "outline": (keys("ctrl+shift+period"), "outline-menu", on_field),
    "goto": (keys("ctrl+g"), "editor-goto", on_field),
    "find": (keys("ctrl+f"), "editor-find", on_field),
    "replace": (keys("ctrl+h"), "editor-find", on_field),
    "rename": (keys("F2"), "editor-rename", on_field),
    "completion": (keys("ctrl+space"), "editor-completion", on_margin),
    "signature": (keys("ctrl+shift+space"), "editor-signature", in_middle),
    "actions": (problem_keys("ctrl+period"), "editor-code-actions", on_margin),
    "hover": (keys("ctrl+k", "ctrl+i"), "editor-hover", in_middle),
    "problem": (problem_keys(), "editor-error-card", in_middle),
    "menu": (right_click, "popover", on_margin),
}


def popup(name: str, clicked: bool) -> Callable[[Any, list[str]], None]:
    opening, record, spot = POPUPS[name]

    def check(story: Any, problems: list[str]) -> None:
        story.go_to(3, 23)
        time.sleep(1.0)
        opening(story)
        box = need(wait(lambda: drawn(story, record)), f"the popup {name!r} opens")
        time.sleep(0.6)
        if clicked:
            click(story, *spot(box))
            need(drawn(story, record), "the popup is still there after the click inside it")
        story.win.key("Escape")
        if wait(lambda: not drawn(story, record), 2) is None:
            problems.append("Escape left the popup open")
        code_has_keyboard(story, problems)

    return check


def question_gone(story: Any, clicked: bool, problems: list[str]) -> None:
    """With the close question up: an optional click on its words, Escape, and what must hold then."""
    save = need(wait(lambda: button(story, "Save")), "the close question shows")
    unsaved = code(story)
    if clicked:
        # The words are left of the buttons, on the same row.
        click(story, save[0] - 80, save[1] + save[3] // 2)
        need(button(story, "Save"), "the question is still there after the click on it")
    story.win.key("Escape")
    if wait(lambda: not button(story, "Don't save"), 2) is None:
        problems.append("Escape left the question up")
    if not story.active_tab("main.rs"):
        problems.append("the tab is gone")
    if code(story) != unsaved:
        problems.append("the tab's text changed")
    code_has_keyboard(story, problems)


def dirty(story: Any) -> None:
    story.go_to(3, 23)
    time.sleep(0.5)
    story.win.type("q")
    time.sleep(1.0)


def question(clicked: bool) -> Callable[[Any, list[str]], None]:
    def check(story: Any, problems: list[str]) -> None:
        dirty(story)
        story.win.key("ctrl+w")
        question_gone(story, clicked, problems)

    return check


def waiting_window(clicked: bool) -> Callable[[Any, list[str]], None]:
    def check(story: Any, problems: list[str]) -> None:
        dirty(story)
        remote.send_protocol(story.win.env["DISPLAY"], int(story.win.wid), b"WM_DELETE_WINDOW")
        need(wait(lambda: button(story, "Show") or button(story, "Save")), "the window waits and says why")
        if not button(story, "Save"):
            story.click(button(story, "Show"))
        question_gone(story, clicked, problems)
        # The file is saved after all: a window still waiting to close would close now.
        story.win.key("ctrl+s")
        time.sleep(3)
        if story.win.procs and any(p.poll() is not None for p in story.win.procs if p.args[0] == str(lsp.APP)):
            problems.append("the window closed after Escape had answered Cancel")

    return check


CHECKS: dict[str, Callable[[Any, list[str]], None]] = {
    **{f"E-{name}": popup(name, False) for name in POPUPS},
    **{f"E-{name}-click": popup(name, True) for name in POPUPS},
    "Q-question": question(False),
    "Q-question-click": question(True),
    "Q-window": waiting_window(False),
    "Q-window-click": waiting_window(True),
}


def main() -> int:
    chosen = ARGS.only.split(",") if ARGS.only else list(CHECKS)
    unknown = [name for name in chosen if name not in CHECKS]
    if unknown:
        print(f"{GATE}: FAIL no such check: {' '.join(unknown)}")
        return 1
    failed = []
    for name in chosen:
        problems: list[str] = []
        story = None
        try:
            story = lsp.Story()
            time.sleep(1.5)
            story.open("main.rs")
            CHECKS[name](story, problems)
        except (Fail, lsp.Fail) as error:
            problems.append(str(error))
        except Exception as error:  # noqa: BLE001  (a harness fault must show as such)
            problems.append(f"HARNESS ERROR {error!r}")
        finally:
            if story:
                story.close()
        if problems:
            failed.append(name)
            print(f"FAIL {name}: {'; '.join(problems)[:600]}", flush=True)
        else:
            print(f"PASS {name}", flush=True)
    print(f"{GATE}: FAIL {' '.join(failed)}" if failed else f"{GATE}: PASS", flush=True)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
