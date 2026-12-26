#!/usr/bin/env python3
"""Field keyboard gate: a window field that takes text keeps the keyboard and its text through outside changes.

Usage: gate_field_keyboard.py [--app PATH] [--fault NAME] [--only FK1,FK2] [--keep]

The bug this gate holds shut: when the workspace changes from outside the window (a tab opened or closed through
the owner API, the same workspace set again) while one of the window's own text fields has the keyboard, the window
gave the keyboard to the active pane, so the rest of the typing went to the shell and the field kept only half.

Each check opens its own boltty window (--app, else $BOLTTY_BIN, else target/release/boltty, copied
first) in pane_gate_kit.PaneWindow: a private Xvfb, scratch HOME and XDG folders, bash in ~/HIH, xdotool. Side tabs
grouped per project, the tools panel off. Tab 0 is in ~/HIH/repo and tab 1 in ~/HIH/other, both git repositories.
The gate runs under the window-gate lock and installs nothing.

The outside changes (D1 to D5), each made while the field holds the keyboard:
  D1 open    owner v1 open_tab (a new tab, not made active by the window)
  D2 close   owner v1 close_tab of a spare tab opened through the API before the field was opened
  D3 same    owner v3 workspace_set with the revision, groups and active of workspace_get (nothing changes)
  D4 title   tab 1's program sets its title (OSC 0 "elsewhere", typed into tab 1 through the owner API); the
             shell's prompt may set the title back, so the gate does not require the row to show it
  D5 rename  owner v3 tab_rename of tab 1 to "other"; used only when the server knows tab_rename (a build without
             it answers the op as unknown, and the check prints that D5 was not made)
  D6 exit    "exit" typed through the owner API into a spare shell tab opened with Ctrl+Shift+T before the field
             was opened (tab 0 shown again then): its shell ends and its tab goes within 3 s
  D7 active  owner v3 workspace_set making tab 1 active; only for the window-level fields (the side filter, the
             switcher, the palette, Open file, the help composer, Settings). Fields tied to tab 0's pane get FK16

One case per field and outside change: the field is opened in tab 0, A typed, the change made, 1.5 s waited, B
typed, 0.8 s waited. Expected after every case (all fixed before the build):
  - the field still shows and its text is exactly A+B
  - the active tab's command input text and tab 0's pane text (the server's screen and history) are what they were
    before A was typed: no key reached a pane
  - nothing was saved half-typed (checks FK14 and FK15 say what that means for them)
A is "ab" and B is "cd" unless a check says otherwise.

What the gate reads from the control record: the fields' controls (kind field) with field_text, the screens
palette, project-switcher and find-bar, and the landmarks command-input (text), compose-box (text, keyboard, find),
history-panel (query), help-composer (box, focused), editor-pane, editor-text (lines), editor-find, editor-goto,
settings-row and tab-rename-field (text) as RECORD.md and the gates that own them describe them.

Setup (must PASS on every build, old ones included; a failure means the gate cannot judge the build):
  F1 D1 adds a tab within 3 s and D2 removes it within 3 s; D3 is answered ok; D4 is typed; every field this
     gate opens opens (Ctrl+Alt+P, Ctrl+Shift+P, Ctrl+R, Ctrl+Shift+Enter, Ctrl+F in the box, Ctrl+Shift+O,
     Ctrl+Shift+F, Ctrl+Shift+H, an editor from Open file, Ctrl+F and Ctrl+G in it, the Settings row
     lsp_idle_stop_s), and typing "ab" into it shows "ab" in it
The checks:
  FK1 pane      no field open, the pane's input has the keyboard: "echo ab" typed, D1 to D6, "cd" typed: tab 0's
                input reads "echo abcd" after each. Then the active tab 0 closed through the API: "xy" typed lands in
                the input of the tab that became active, which reads "xy". Then a workspace_set making tab 1 active
                (from tab 0): "zw" typed reads "zw" in tab 1's input and tab 0's input is unchanged
  FK2 filter    the side tabs' "Filter tabs" field (a click): field_text "abcd"
  FK3 switcher  the project switcher's "Filter projects" field (Ctrl+Alt+P): field_text "abcd"
  FK4 palette   the palette (Ctrl+Shift+P), A "o", B "pen file": the palette's rows are exactly the rows the same
                window shows for "open file" typed with no change, measured first in that window
  FK5 history   the history panel (Ctrl+R with an empty input): history-panel query "abcd"
  FK6 compose   the compose box (Ctrl+Shift+Enter), emptied first: text "abcd", keyboard true
  FK7 find      the compose box's find (Ctrl+F in an empty box): find query "abcd", the draft still ""
  FK8 open      the Open file prompt (Ctrl+Shift+O): field_text "abcd"
  FK9 findbar   the terminal's find bar (Ctrl+Shift+F): its field reads "abcd"
  FK10 help     the help panel's composer (Ctrl+Shift+H): field_text "abcd", help-composer focused true
  FK11 editor   ~/HIH/notes.txt ("start\\n") opened from Open file, the buffer emptied (Ctrl+A, BackSpace):
                editor-text's first line "abcd"; after all cases the file on disk is still "start\\n"
  FK12 efind    the editor's find (Ctrl+F): its field reads "abcd"; the buffer still "start"
  FK13 goto     the editor's Go to line (Ctrl+G), A "1", B "2": field_text "12"; the buffer still "start"
  FK14 settings Settings > Editor, the row lsp_idle_stop_s's field (a click, Ctrl+A), A "6", B "1": field_text
                "61", and the config file holds no lsp_idle_stop_s until Enter; after Enter it holds 61
  FK15 rename   the tab rename field (Ctrl+Shift+R on tab 0): text "abcd" and tab 0's row still unnamed; Enter then
                names tab 0 "abcd". Also: rename opened on tab 2, "ab" typed, tab 0 closed through the API, "cd"
                typed, Enter: the tab that held the field (by pane) is named "abcd" and no other is named. Rename
                opened on tab 1, "ab" typed, tab 1 closed through the API: within 2 s the field is gone, "cd" typed
                reaches no field and names no tab (no row named), and the input of the tab now active is unchanged.
                Skipped unless named in --only: the field lives in the renaming layer, which is not on main yet.
  FK16 hidden   fields tied to tab 0's pane, one window, each opened in tab 0, A typed, then D7 (tab 1 made active),
                B typed: tab 1's input reads B and the field is not shown while tab 1 is active; with tab 0 shown
                again its pane text is unchanged and: the compose box's draft is A (FK6's field) or "" (FK7's); the
                history panel and the find bar are not open; the editor's buffer is A, its find's and Go to line's
                buffer "start", and the file on disk is still "start\n"

Prints one "PASS FKn name" or "FAIL FKn name: why" line per check (a skipped one "SKIP FKn name: why"), then
"gate-field-keyboard: PASS" (exit 0) or FAIL (exit 1). Planted faults (BOLTTY_CONTROL_FAULT); each must fail the
checks named and no other:
  field-keyboard-to-pane       an outside change gives the active pane the keyboard whatever holds it   FK2-FK7
                                                                                         FK9-FK13 FK15
                               (Settings keeps the keyboard on a path of its own, and the Open file prompt takes
                               its typing whatever has the keyboard, so FK8 and FK14 hold under this one)
  pane-keyboard-kept           an outside change never gives a pane the keyboard                        FK1
  keyboard-leaves-side-filter  the side filter is not counted as holding the keyboard                   FK2
  filter-cleared-on-change     an outside change empties the side filter's text                         FK2
  keyboard-leaves-switcher     the same for the project switcher                                        FK3
  keyboard-leaves-palette      the same for the palette                                                 FK4
  keyboard-leaves-history      the same for the history panel                                           FK5
  keyboard-leaves-compose      the same for the compose box and its find                                FK6 FK7
  open-file-closed-on-change   an outside change closes the Open file prompt                            FK8
  keyboard-leaves-find-bar     the same for the terminal's find bar                                     FK9
  keyboard-leaves-help         the same for the help panel's composer                                   FK10
  keyboard-leaves-editor       the same for an editor and its find and Go to line                       FK11-FK13
  keyboard-leaves-settings     the same for Settings                                                    FK14
  keyboard-leaves-rename       the same for the tab rename field                                        FK15
  rename-saved-on-change       an outside change saves what the rename field holds                      FK15
  rename-follows-index         the rename field names the tab at its old place after one before it goes FK15
  finished-pane-takes-keyboard a program ending in another tab gives the active pane the keyboard       FK2-FK7
                                                                                         FK9-FK13 (D6)
  hidden-field-keeps-keyboard  a field tied to a pane keeps the keyboard after its tab is hidden        FK16
"""

from __future__ import annotations

import argparse
import os
import subprocess
import sys
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
REPO = HERE.parent.parent
sys.path.insert(0, str(HERE))
from pane_gate_kit import Expect, Fail, PaneWindow, Suite, need, shown, take_lock, wait

GATE = "gate-field-keyboard"
CONFIG: dict[str, Any] = {"tab_style": "vertical", "tab_groups": "project", "tools_panel": "off"}
SETTLE = 1.5
AFTER = 0.8
NOTES = "start\n"
SETTING = "lsp_idle_stop_s"
SKIPPED = {"FK15": "the tab rename field is in the renaming layer, not on main yet"}


# ---------------------------------------------------------------- the window


def own_view(win: PaneWindow) -> None:
    """Makes the window's owner connection speak for the window: a hello naming the client id the window gave the
    server (its record's session-client line). Since window groups, a workspace_set from a connection that names no
    window moves only the shared view, not what this window shows, and workspace_get answers with that view."""
    if getattr(win, "_named_conn", None) is win.owner:
        return
    need(wait(lambda: (win.landmark_lines("session-client").get(0) or {}).get("client"), 5),
         "the window's session-client line")
    client = win.landmark_lines("session-client")[0]["client"]
    win.owner.call(3, "hello", client=client)
    win._named_conn = win.owner  # type: ignore[attr-defined]



def git(folder: Path, *args: str) -> None:
    subprocess.run(["git", "-C", str(folder), *args], check=True, capture_output=True)


def make_repos(home: Path) -> None:
    for name in ("repo", "other"):
        folder = home / "HIH" / name
        folder.mkdir(parents=True, exist_ok=True)
        (folder / "README").write_text(f"{name}\n", encoding="utf-8")
        git(folder, "init", "-q", "-b", "main")
        git(folder, "-c", "user.name=gate", "-c", "user.email=gate@invalid", "add", "-A")
        git(folder, "-c", "user.name=gate", "-c", "user.email=gate@invalid", "commit", "-q", "-m", "start")


class Window:
    """A gate window with tab 0 in ~/HIH/repo and tab 1 in ~/HIH/other, and the outside changes."""

    def __init__(self, win: PaneWindow) -> None:
        self.win = win
        make_repos(win.home)
        win.input_to(win.pane_of(0), "cd ~/HIH/repo; clear\n")
        need(wait(lambda: win.cwd(win.pane_of(0)).endswith("/HIH/repo"), 10), "tab 0's shell is in ~/HIH/repo")
        win.open_tab("HIH/other")
        win.show_tab(0)
        win.click_terminal(0)
        need(wait(win.at_prompt, 10), "tab 0's input takes the keys")
        self.rename = self.knows_rename()
        self.spares: list[str] = []

    def knows_rename(self) -> bool:
        try:
            self.win.owner.call(3, "tab_rename", tab_id="no-such-pane", name=None)
        except Fail as error:
            return "not_found" in str(error)
        return True

    # ------------------------------------------------ outside changes

    def groups(self) -> list[dict]:
        return self.win.workspace()["groups"]

    def api_open(self) -> str:
        count = len(self.groups())
        self.win.owner.call(1, "open_tab", allow_agent=False)
        need(wait(lambda: len(self.groups()) > count, 3), "D1: open_tab added no tab within 3 s")
        pane = self.groups()[-1]["focus"]
        self.spares.append(pane)
        return pane

    def api_close(self, pane: str) -> None:
        count = len(self.groups())
        self.win.owner.call(1, "close_tab", tab_id=pane)
        need(wait(lambda: len(self.groups()) < count, 3), "close_tab removed no tab within 3 s")
        if pane in self.spares:
            self.spares.remove(pane)

    def same_workspace(self) -> None:
        own_view(self.win)
        space = self.win.workspace()
        self.win.owner.call(
            3, "workspace_set", revision=space["revision"], groups=space["groups"], active=space["active"]
        )

    def title(self, text: str) -> None:
        self.win.input_to(self.win.pane_of(1), f"printf '\\033]0;{text}\\007'\n")

    def changes(self, window_level: bool = False) -> list[tuple[str, Callable[[], None] | None, Callable[[], None]]]:
        """The outside changes as (name, prepare, make): prepare runs before the field opens (D2 and D6 open their
        spare tab then), make while the field holds the keyboard. D7 only for a window-level field."""
        spare: list[str] = []

        def prepare_close() -> None:
            spare.append(self.api_open())
            time.sleep(1.0)

        def close_spare() -> None:
            self.api_close(spare.pop())

        def prepare_shell() -> None:
            # A tab of the owner API has no shell to exit, so the spare is a shell tab of the window's own.
            _, pane = self.win.open_tab("HIH")
            self.spares.append(pane)
            spare.append(pane)
            self.win.show_tab(0)

        def spare_exits() -> None:
            pane = spare.pop()
            count = len(self.groups())
            self.win.input_to(pane, "exit\n")
            need(wait(lambda: len(self.groups()) < count, 3), "D6: the spare tab's shell exited, its tab stayed")
            self.spares.remove(pane)

        def tab_1_active() -> None:
            own_view(self.win)
            space = self.win.workspace()
            self.win.owner.call(3, "workspace_set", revision=space["revision"], groups=space["groups"], active=1)
            need(wait(lambda: self.win.workspace()["active"] == 1, 3), "D7: workspace_set did not make tab 1 active")

        def rename_other() -> None:
            self.win.owner.call(3, "tab_rename", tab_id=self.win.pane_of(1), name="other")

        made: list[tuple[str, Callable[[], None] | None, Callable[[], None]]] = [
            ("D1 open", None, lambda: None if self.api_open() else None),
            ("D2 close", prepare_close, close_spare),
            ("D3 same", None, self.same_workspace),
            ("D4 title", None, lambda: self.title("elsewhere")),
        ]
        if self.rename:
            made.append(("D5 rename", None, rename_other))
        made.append(("D6 exit", prepare_shell, spare_exits))
        if window_level:
            made.append(("D7 active", None, tab_1_active))
        return made

    def tidy(self) -> None:
        """Closes the tabs the changes opened, shows tab 0 and gives its pane the keyboard."""
        for pane in list(self.spares):
            try:
                self.api_close(pane)
            except Fail:
                self.spares.remove(pane)
        for tab in (1, 0):
            self.win.show_tab(tab)
            self.win.click_terminal(0)
            need(wait(self.win.at_prompt, 5), f"tab {tab}'s input takes the keys again")
            clear_input(self.win)

    # ------------------------------------------------ what the pane holds

    def pane_state(self) -> tuple[str, str]:
        return self.win.input_text(), self.win.pane_text(self.win.pane_of(0))


# ---------------------------------------------------------------- the fields


class Field:
    """A field: how it opens with the keyboard, what it reads now (None while it is not shown) and how it closes."""

    name = ""
    first, second = "ab", "cd"
    window_level = False

    def opened(self, w: Window) -> None:
        raise NotImplementedError

    def text(self, w: Window) -> str | None:
        raise NotImplementedError

    def close(self, w: Window) -> None:
        w.win.key("Escape")
        time.sleep(0.5)

    def extra(self, w: Window, expect: Expect, label: str) -> None:
        """More expected results after a case."""

    def open(self, w: Window) -> None:
        self.opened(w)
        need(wait(lambda: self.text(w) is not None, 3), f"{self.name}: did not open")
        time.sleep(0.4)


def field_control(win: PaneWindow, screen: str, label: str | None = None, inside: list[int] | None = None):
    for control in (win.screen(screen) or {}).get("controls", []):
        if control.get("kind") != "field":
            continue
        if label is not None and control.get("label") != label:
            continue
        if inside is not None:
            x, y = control["box"][0] + 1, control["box"][1] + 1
            if not (inside[0] <= x <= inside[0] + inside[2] and inside[1] <= y <= inside[1] + inside[3]):
                continue
        return control
    return None


def field_text(control: dict | None) -> str | None:
    if control is None or not any(control.get("box") or [0, 0, 0, 0]):
        return None
    return str(control.get("field_text") or "")


class SideFilter(Field):
    name = "the side filter"
    window_level = True

    def opened(self, w: Window) -> None:
        w.win.click_control(need(field_control(w.win, "main-window", "Filter tabs"), "no Filter tabs field"))

    def text(self, w: Window) -> str | None:
        return field_text(field_control(w.win, "main-window", "Filter tabs"))

    def close(self, w: Window) -> None:
        control = field_control(w.win, "main-window", "Filter tabs")
        if control:
            w.win.click_control(control)
            w.win.key("ctrl+a", "BackSpace", "Escape")
        time.sleep(0.5)


class Switcher(Field):
    name = "the project switcher"
    window_level = True

    def opened(self, w: Window) -> None:
        w.win.key("ctrl+alt+p")

    def text(self, w: Window) -> str | None:
        return field_text(field_control(w.win, "project-switcher", "Filter projects"))


class Palette(Field):
    name = "the palette"
    window_level = True
    first, second = "o", "pen file"
    reference: list[str] = []

    def opened(self, w: Window) -> None:
        w.win.key("ctrl+shift+p")

    def rows(self, w: Window) -> list[str] | None:
        line = w.win.screen("palette")
        if not line or not line.get("controls"):
            return None
        return [str(c.get("label")) for c in line["controls"] if c.get("kind") == "palette-row"]

    def text(self, w: Window) -> str | None:
        rows = self.rows(w)
        if rows is None:
            return None
        return self.first + self.second if rows == self.reference else f"rows {rows[:5]}"

    def measure(self, w: Window) -> None:
        self.open(w)
        w.win.type(self.first + self.second)
        time.sleep(1.0)
        self.reference = need(self.rows(w), "the palette shows no rows for 'open file'")
        self.close(w)
        w.tidy()


class History(Field):
    name = "the history panel"

    def opened(self, w: Window) -> None:
        w.win.key("ctrl+r")

    def text(self, w: Window) -> str | None:
        line = w.win.line_of("history-panel")
        return None if line is None else str(line.get("query") or "")


class Compose(Field):
    name = "the compose box"

    def opened(self, w: Window) -> None:
        w.win.key("ctrl+shift+Return")

    def box(self, w: Window) -> dict | None:
        return w.win.line_of("compose-box")

    def text(self, w: Window) -> str | None:
        line = self.box(w)
        return None if line is None else str(line.get("text") or "")

    def open(self, w: Window) -> None:
        super().open(w)
        w.win.key("ctrl+a", "BackSpace")
        need(wait(lambda: self.text(w) == "", 2), "the compose box did not empty")

    def extra(self, w: Window, expect: Expect, label: str) -> None:
        line = self.box(w) or {}
        expect.that(line.get("keyboard") is True, f"{label}: the box's keyboard is {line.get('keyboard')!r}")


class ComposeFind(Compose):
    name = "the compose box's find"

    def text(self, w: Window) -> str | None:
        found = (self.box(w) or {}).get("find")
        return None if not isinstance(found, dict) else str(found.get("query") or "")

    def open(self, w: Window) -> None:
        Compose.opened(self, w)
        need(wait(lambda: self.box(w) is not None, 3), "the compose box did not open")
        w.win.key("ctrl+a", "BackSpace")
        time.sleep(0.3)
        w.win.key("ctrl+f")
        need(wait(lambda: self.text(w) is not None, 3), "Ctrl+F opened no find in the box")
        time.sleep(0.4)

    def close(self, w: Window) -> None:
        w.win.key("Escape", "Escape")
        time.sleep(0.5)

    def extra(self, w: Window, expect: Expect, label: str) -> None:
        draft = (self.box(w) or {}).get("text")
        expect.equal(f"{label}: the draft", draft, "")


class OpenFile(Field):
    name = "the Open file prompt"
    window_level = True

    def opened(self, w: Window) -> None:
        w.win.key("ctrl+shift+o")

    def text(self, w: Window) -> str | None:
        for screen in ("main-window", "open-file"):
            found = field_text(field_control(w.win, screen, "Open file"))
            if found is not None:
                return found
        return None


class FindBar(Field):
    name = "the find bar"

    def opened(self, w: Window) -> None:
        w.win.key("ctrl+shift+f")

    def text(self, w: Window) -> str | None:
        line = w.win.screen("find-bar")
        control = next((c for c in (line or {}).get("controls", []) if c.get("kind") == "field"), None)
        if control is None or not any(control.get("box") or [0, 0, 0, 0]):
            return None
        return str(control.get("label") or "")


class Help(Field):
    name = "the help panel's composer"
    window_level = True

    def opened(self, w: Window) -> None:
        w.win.key("ctrl+shift+h")
        composer = need(wait(lambda: w.win.line_of("help-composer"), 3), "Ctrl+Shift+H opened no help panel")
        if composer.get("focused") is not True:
            w.win.click_box(composer["box"])

    def empty(self, w: Window) -> None:
        """The composer has no Ctrl+A, so it is emptied with one BackSpace per character."""
        for _ in range(len(self.text(w) or "") + 2):
            w.win.x("key", "BackSpace")
        time.sleep(0.3)

    def control(self, w: Window) -> dict | None:
        composer = w.win.line_of("help-composer")
        return None if composer is None else field_control(w.win, "main-window", inside=composer["box"])

    def text(self, w: Window) -> str | None:
        return field_text(self.control(w))

    def open(self, w: Window) -> None:
        super().open(w)
        self.empty(w)
        time.sleep(0.3)

    def close(self, w: Window) -> None:
        self.empty(w)
        w.win.key("ctrl+shift+h")
        time.sleep(0.5)

    def extra(self, w: Window, expect: Expect, label: str) -> None:
        focused = (w.win.line_of("help-composer") or {}).get("focused")
        expect.that(focused is True, f"{label}: help-composer focused is {focused!r}")


class Editor(Field):
    """The editor's buffer. The editor stays open between cases; each case empties the buffer first."""

    name = "the editor"

    def path(self, w: Window) -> Path:
        return w.win.home / "HIH" / "notes.txt"

    def ensure(self, w: Window) -> None:
        if w.win.line_of("editor-pane"):
            return
        self.path(w).write_text(NOTES, encoding="utf-8")
        w.win.key("ctrl+shift+o")
        need(wait(lambda: OpenFile().text(w) is not None, 3), "Ctrl+Shift+O opened no prompt")
        w.win.type(str(self.path(w)))
        w.win.key("Return")
        need(wait(lambda: w.win.line_of("editor-pane"), 5), "Open file opened no editor")
        time.sleep(0.8)

    def give_keyboard(self, w: Window) -> None:
        text = need(w.win.line_of("editor-text"), "the editor draws no text")
        box = text["box"]
        # The find widget may still be open over the text, and a click on it stays in it.
        find = (w.win.line_of("editor-find") or {}).get("box") or [0, 0, 0, 0]
        top = max(box[1], find[1] + find[3])
        w.win.click_box([box[0], top, box[2], min(box[1] + box[3] - top, 40)])

    def lines(self, w: Window) -> list[str] | None:
        line = w.win.line_of("editor-text")
        return None if line is None else [str(x) for x in line.get("lines") or []]

    def opened(self, w: Window) -> None:
        self.ensure(w)
        self.give_keyboard(w)
        w.win.key("ctrl+a", "BackSpace")

    def text(self, w: Window) -> str | None:
        lines = self.lines(w)
        return None if lines is None else (lines[0] if lines else "")

    def close(self, w: Window) -> None:
        time.sleep(0.3)

    def after_all(self, w: Window, expect: Expect) -> None:
        expect.equal("the file on disk", self.path(w).read_text(encoding="utf-8"), NOTES)


class EditorWidget(Editor):
    """A field of the editor's own: find (Ctrl+F) or Go to line (Ctrl+G), over a buffer holding "start"."""

    key = ""
    landmark = ""

    def opened(self, w: Window) -> None:
        self.ensure(w)
        self.give_keyboard(w)
        w.win.key(self.key)

    def text(self, w: Window) -> str | None:
        line = w.win.line_of(self.landmark)
        if line is None:
            return None
        control = field_control(w.win, "main-window", inside=line["box"])
        return field_text(control) if control else None

    def close(self, w: Window) -> None:
        w.win.key("Escape")
        time.sleep(0.5)

    def extra(self, w: Window, expect: Expect, label: str) -> None:
        expect.equal(f"{label}: the buffer", Editor.text(self, w), "start")


class EditorFind(EditorWidget):
    name = "the editor's find"
    key = "ctrl+f"
    landmark = "editor-find"

    def open(self, w: Window) -> None:
        # The find keeps its last query when it opens again and has no Ctrl+A: one BackSpace per character.
        super().open(w)
        for _ in range(len(self.text(w) or "")):
            w.win.x("key", "BackSpace")
        need(wait(lambda: self.text(w) == "", 2), "the editor's find did not empty")


class GoTo(EditorWidget):
    name = "the editor's Go to line"
    key = "ctrl+g"
    landmark = "editor-goto"
    first, second = "1", "2"


class SettingsField(Field):
    name = "the Settings field lsp_idle_stop_s"
    window_level = True
    first, second = "6", "1"

    def control(self, w: Window) -> dict | None:
        row = w.win.settings_row(SETTING)
        return None if row is None else next((c for c in row[1] if c.get("kind") == "field"), None)

    def opened(self, w: Window) -> None:
        w.win.open_settings("Editor")
        w.win.click_control(need(self.control(w), f"no field on the row {SETTING}"))
        w.win.key("ctrl+a")

    def text(self, w: Window) -> str | None:
        found = next(
            (
                c
                for c in (w.win.screen("settings") or {}).get("controls", [])
                if c.get("kind") == "field" and c.get("group") == f"row:{SETTING}"
            ),
            None,
        )
        return field_text(found)

    def open(self, w: Window) -> None:
        self.opened(w)
        need(wait(lambda: self.text(w) is not None, 3), f"{self.name}: did not open")
        time.sleep(0.4)

    def close(self, w: Window) -> None:
        w.win.key("Escape")
        time.sleep(0.5)
        if shown(w.win.landmark_lines("settings-panel").get(0)):
            w.win.key("ctrl+comma")
            time.sleep(0.8)

    def extra(self, w: Window, expect: Expect, label: str) -> None:
        values = w.win.config_values()
        expect.that(SETTING not in values, f"{label}: half-typed value saved: {values.get(SETTING)!r}")


class Rename(Field):
    name = "the tab rename field"

    def opened(self, w: Window) -> None:
        w.win.key("ctrl+shift+r")

    def text(self, w: Window) -> str | None:
        line = w.win.line_of("tab-rename-field")
        return None if line is None else str(line.get("text") or "")

    def close(self, w: Window) -> None:
        w.win.key("Escape")
        time.sleep(0.4)
        for group in w.groups():
            if group.get("name"):
                w.win.owner.call(3, "tab_rename", tab_id=group["focus"], name=None)

    def extra(self, w: Window, expect: Expect, label: str) -> None:
        named = [g.get("name") for g in w.groups() if g.get("name") and g.get("name") != "other"]
        expect.that(not named, f"{label}: saved half-typed: {named}")


# ---------------------------------------------------------------- the cases


def cases(
    suite: Suite,
    expect: Expect,
    field: Field,
    setup: Callable[[Window], None] | None = None,
    finish: Callable[[Window, Expect], None] | None = None,
) -> None:
    with suite.window(CONFIG) as win:
        w = Window(win)
        if setup:
            setup(w)
        for name, prepare, make in w.changes(field.window_level):
            label = f"{field.name}, {name}"
            if prepare:
                prepare()
            w.win.show_tab(0)
            field.open(w)
            before = w.pane_state()
            w.win.type(field.first)
            time.sleep(0.4)
            make()
            time.sleep(SETTLE)
            w.win.type(field.second)
            time.sleep(AFTER)
            expect.equal(f"{label}: the field", field.text(w), field.first + field.second)
            after = w.pane_state()
            expect.equal(f"{label}: the active tab's input", after[0], before[0])
            expect.that(after[1] == before[1], f"{label}: tab 0's pane changed: ...{after[1][-80:]!r}")
            field.extra(w, expect, label)
            field.close(w)
            w.tidy()
        if not w.rename:
            print(f"  {field.name}: D5 not made (the server has no tab_rename)", flush=True)
        if finish:
            finish(w, expect)


def f1(suite: Suite, expect: Expect) -> None:
    with suite.window(CONFIG) as win:
        w = Window(win)
        pane = w.api_open()
        w.api_close(pane)
        w.same_workspace()
        w.title("elsewhere")
        w.tidy()
        fields: list[Field] = [
            SideFilter(),
            Switcher(),
            History(),
            Compose(),
            ComposeFind(),
            OpenFile(),
            FindBar(),
            Help(),
            Editor(),
            EditorFind(),
            GoTo(),
            SettingsField(),
        ]
        for field in fields:
            try:
                field.open(w)
                w.win.type(field.first)
                shows = wait(lambda f=field: f.text(w) == f.first, 2)
                expect.that(shows, f"{field.name}: typed {field.first!r}, reads {field.text(w)!r}")
                field.close(w)
                w.tidy()
            except Fail as error:
                expect.that(False, f"{field.name}: {error}")
                w.win.key("Escape", "Escape")
                time.sleep(0.5)
        palette = Palette()
        try:
            palette.open(w)
            palette.close(w)
        except Fail as error:
            expect.that(False, f"the palette: {error}")


def clear_input(win: PaneWindow) -> None:
    """Empties the focused pane's command input with BackSpace, one press per character."""
    for _ in range(len(win.input_text()) + 2):
        win.x("key", "BackSpace")
    time.sleep(0.3)


def fk1(suite: Suite, expect: Expect) -> None:
    with suite.window(CONFIG) as win:
        w = Window(win)
        for name, prepare, make in w.changes():
            if prepare:
                prepare()
            w.win.show_tab(0)
            w.win.click_terminal(0)
            need(wait(win.at_prompt, 5), "tab 0's input takes the keys")
            win.type("echo ab")
            time.sleep(0.4)
            make()
            time.sleep(SETTLE)
            win.type("cd")
            time.sleep(AFTER)
            expect.equal(f"{name}: tab 0's input", win.input_text(), "echo abcd")
            clear_input(win)
            w.tidy()
        if not w.rename:
            print("  FK1: D5 not made (the server has no tab_rename)", flush=True)
        # The active tab closed from outside: the keyboard goes to the tab that becomes active.
        # A shell tab of the window's own: a tab of the owner API has no shell, so its input never takes keys.
        _, third = win.open_tab("HIH")
        win.show_tab(0)
        win.click_terminal(0)
        first = win.pane_of(0)
        w.api_close(first)
        time.sleep(SETTLE)
        win.type("xy")
        time.sleep(AFTER)
        active = win.workspace()["active"]
        expect.equal("tab 0 closed from outside: the active tab's input", win.input_text(), "xy")
        expect.that(win.pane_of(active) != first, "the closed tab is still active")
        clear_input(win)
        # Another tab made active from outside.
        win.show_tab(0)
        win.click_terminal(0)
        need(wait(win.at_prompt, 5), "tab 0's input takes the keys")
        tab0 = win.input_text()
        own_view(win)
        space = win.workspace()
        win.owner.call(3, "workspace_set", revision=space["revision"], groups=space["groups"], active=1)
        need(wait(lambda: win.workspace()["active"] == 1, 3), "workspace_set did not make tab 1 active")
        time.sleep(SETTLE)
        win.type("zw")
        time.sleep(AFTER)
        expect.equal("tab 1 made active from outside: its input", win.input_text(), "zw")
        clear_input(win)
        win.show_tab(0)
        expect.equal("tab 0's input after tab 1 got the keys", win.input_text(), tab0)


def fk16(suite: Suite, expect: Expect) -> None:
    """Fields tied to tab 0's pane, while another tab is made active from outside."""
    with suite.window(CONFIG) as win:
        w = Window(win)
        # The editor's own case comes last: it leaves A in the buffer, where the find and Go to line cases want "start".
        fields: list[Field] = [Compose(), ComposeFind(), History(), FindBar(), EditorFind(), GoTo(), Editor()]
        for field in fields:
            label = f"{field.name}, tab 1 made active"
            win.show_tab(0)
            if isinstance(field, EditorWidget):
                field.ensure(w)
            field.open(w)
            before = win.pane_text(win.pane_of(0))
            win.type(field.first)
            time.sleep(0.4)
            draft = field.text(w)
            own_view(win)
            space = win.workspace()
            win.owner.call(3, "workspace_set", revision=space["revision"], groups=space["groups"], active=1)
            need(wait(lambda: win.workspace()["active"] == 1, 3), "workspace_set did not make tab 1 active")
            time.sleep(SETTLE)
            win.type(field.second)
            time.sleep(AFTER)
            expect.equal(f"{label}: tab 1's input", win.input_text(), field.second)
            expect.that(field.text(w) is None, f"{label}: the field still shows over tab 1: {field.text(w)!r}")
            clear_input(win)
            win.show_tab(0)
            time.sleep(0.8)
            expect.that(win.pane_text(win.pane_of(0)) == before, f"{label}: tab 0's pane changed")
            if isinstance(field, ComposeFind):
                expect.equal(f"{label}: the draft", (field.box(w) or {}).get("text"), "")
            elif isinstance(field, Compose):
                expect.equal(f"{label}: the draft", field.text(w), draft)
            elif isinstance(field, EditorWidget):
                expect.equal(f"{label}: the buffer", Editor.text(field, w), "start")
            elif isinstance(field, Editor):
                expect.equal(f"{label}: the buffer", field.text(w), field.first)
                field.after_all(w, expect)
            else:
                expect.that(field.text(w) is None, f"{label}: {field.name} is open again on tab 0")
            field.close(w)
            w.tidy()


def check_for(field_class: type[Field]) -> Callable[[Suite, Expect], None]:
    def run(suite: Suite, expect: Expect) -> None:
        field = field_class()
        setup: Callable[[Window], None] | None = None
        finish: Callable[[Window, Expect], None] | None = None
        if isinstance(field, Palette):
            setup = field.measure
        elif isinstance(field, EditorWidget):
            setup = field.ensure
        elif isinstance(field, Editor):
            finish = field.after_all
        cases(suite, expect, field, setup, finish)
        if isinstance(field, SettingsField):
            settings_enter(suite, expect)

    return run


def settings_enter(suite: Suite, expect: Expect) -> None:
    """FK14's last part: after Enter the value is saved."""
    with suite.window(CONFIG) as win:
        field = SettingsField()
        w = Window(win)
        field.open(w)
        win.type("61")
        win.key("Return")
        wait(lambda: win.config_values().get(SETTING) in (61, "61"), 5)
        expect.that(
            win.config_values().get(SETTING) in (61, "61"),
            f"after Enter the config holds {win.config_values().get(SETTING)!r}",
        )


def fk15(suite: Suite, expect: Expect) -> None:
    field = Rename()

    def enter_names(w: Window, expect: Expect) -> None:
        w.win.show_tab(0)
        field.open(w)
        w.win.type("abcd")
        w.win.key("Return")
        expect.that(
            wait(lambda: w.groups()[0].get("name") == "abcd", 2),
            f"Enter did not name tab 0 'abcd': {w.groups()[0].get('name')!r}",
        )
        field.close(w)

    cases(suite, expect, field, finish=enter_names)
    with suite.window(CONFIG) as win:
        w = Window(win)
        # A shell tab of the window's own: a tab of the owner API has no shell, so its input never takes keys.
        _, third = win.open_tab("HIH")
        win.show_tab(2)
        held = win.pane_of(2)
        field.open(w)
        win.type("ab")
        w.api_close(win.pane_of(0))
        time.sleep(SETTLE)
        win.type("cd")
        win.key("Return")
        time.sleep(AFTER)
        names = {g["focus"]: g.get("name") for g in w.groups()}
        expect.equal("a tab before closed: the held tab's name", names.get(held), "abcd")
        others = [name for pane, name in names.items() if pane != held and name]
        expect.that(not others, f"a tab before closed: another tab named {others}")
    with suite.window(CONFIG) as win:
        w = Window(win)
        win.show_tab(1)
        field.open(w)
        win.type("ab")
        w.api_close(win.pane_of(1))
        expect.that(wait(lambda: field.text(w) is None, 2), "the renamed tab closed: the field still shows")
        before = win.input_text()
        win.type("cd")
        time.sleep(AFTER)
        named = [g.get("name") for g in w.groups() if g.get("name")]
        expect.that(not named, f"the renamed tab closed: a tab was named {named}")
        expect.equal("the renamed tab closed: the active input", win.input_text(), before)


CHECKS: dict[str, tuple[str, Callable[[Suite, Expect], None]]] = {
    "F1": ("outside-changes", f1),
    "FK1": ("pane", fk1),
    "FK2": ("side-filter", check_for(SideFilter)),
    "FK3": ("switcher", check_for(Switcher)),
    "FK4": ("palette", check_for(Palette)),
    "FK5": ("history", check_for(History)),
    "FK6": ("compose", check_for(Compose)),
    "FK7": ("compose-find", check_for(ComposeFind)),
    "FK8": ("open-file", check_for(OpenFile)),
    "FK9": ("find-bar", check_for(FindBar)),
    "FK10": ("help", check_for(Help)),
    "FK11": ("editor", check_for(Editor)),
    "FK12": ("editor-find", check_for(EditorFind)),
    "FK13": ("go-to-line", check_for(GoTo)),
    "FK14": ("settings", check_for(SettingsField)),
    "FK15": ("rename", fk15),
    "FK16": ("hidden-tab", fk16),
}
FAULTS = (
    "field-keyboard-to-pane",
    "pane-keyboard-kept",
    "keyboard-leaves-side-filter",
    "filter-cleared-on-change",
    "keyboard-leaves-switcher",
    "keyboard-leaves-palette",
    "keyboard-leaves-history",
    "keyboard-leaves-compose",
    "open-file-closed-on-change",
    "keyboard-leaves-find-bar",
    "keyboard-leaves-help",
    "keyboard-leaves-editor",
    "keyboard-leaves-settings",
    "keyboard-leaves-rename",
    "rename-saved-on-change",
    "rename-follows-index",
    "finished-pane-takes-keyboard",
    "hidden-field-keeps-keyboard",
)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--app", default=os.environ.get("BOLTTY_BIN") or str(REPO / "target/release/boltty"))
    parser.add_argument("--fault", choices=FAULTS)
    parser.add_argument("--only", help="comma-separated check numbers")
    parser.add_argument("--keep", action="store_true")
    arguments = parser.parse_args()
    wanted = arguments.only.split(",") if arguments.only else list(CHECKS)
    if unknown := [number for number in wanted if number not in CHECKS]:
        parser.error(f"unknown checks: {unknown}")
    take_lock(Path(__file__).resolve(), sys.argv[1:])
    app = Path(arguments.app).resolve()
    if not app.is_file():
        print(f"{GATE}: FAIL no window binary at {app}")
        return 1
    suite = Suite(app, arguments.fault, arguments.keep, "fk")
    for number in wanted:
        name, check = CHECKS[number]
        if number in SKIPPED and not arguments.only:
            print(f"SKIP {number} {name}: {SKIPPED[number]}", flush=True)
            continue
        suite.run(number, name, check)
    return suite.finish(GATE)


if __name__ == "__main__":
    sys.exit(main())
