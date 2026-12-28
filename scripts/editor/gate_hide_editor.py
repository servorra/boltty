#!/usr/bin/env python3
"""Gates H1 to H11: hiding the editor (Marc, Y240 A; designs/gates-hide-editor.md).

Usage: gate_hide_editor.py [--app PATH] [--only H1,H2,...] [--fault NAME] [--keep]

Windows: gate_close_unsaved.py's (side tabs harness, scale 1, 2000 x 1000, tools panel on, one terminal), with the
classic command input (so text typed into the terminal reaches its shell at once), one fresh window per check. ~/HIH holds edit.txt and two.txt ("alpha\\nbeta\\n") and long.txt ("line 1" to "line 300"), and is a
git repository with the three committed. edit.txt is opened from the Files tree, the others (and edit.txt again when
nothing is typed into it) with Open file, so each is a lasting tab; "unsaved" is "kept-me-7391 " typed at
the start of edit.txt's line 1.

Record contract (to go into scripts/window-chrome/RECORD.md): a hidden editor's landmarks are written absent;
landmark `editor-hidden` (index 0) is drawn while the window holds a hidden editor, with "files" (its tabs) and
"unsaved" (how many of them are unsaved), its box the title-bar button, and absent otherwise; the title-bar button is
an icon-button "Show editor" (tooltip "Show editor") present only while a hidden editor exists; the tab bar's × is an
icon-button "Hide editor" (tooltip "Hide editor") inside the editor-tabs landmark, its right edge within 8 px of the
strip's; the palette has rows "Hide editor" (an editor shown) and "Show editor" (one hidden); the Changes tool's rows
are list-rows labelled with the file's name.

"Hides" means: within 1 s no editor-pane landmark is drawn and editor-hidden is, with the expected files and unsaved
counts; for 2 s no close-notice and no Save / Don't save / Cancel button; the terminal pane's box is wider than before
the hide; `echo hidden-typed-N` typed next shows its output in the terminal's text; the disk is unchanged.

Expected results, fixed before the build:
  H1 key            Ctrl+Shift+W in the editor hides it: (a) edit.txt unsaved, two.txt saved ({2, 1}); (b) both saved
                    ({2, 0})
  H2 tab-bar-x      a click on "Hide editor" at the tab bar's right end hides it ({2, 1})
  H3 palette-hide   the palette's "Hide editor" hides it ({2, 1})
  H4 tabs-kept      edit.txt, two.txt and long.txt open, long.txt active, hidden by the key, then the palette's "Show
                    editor": the editor-tab texts in order [edit.txt, two.txt, long.txt], long.txt active
  H5 unsaved-kept   as H4 with edit.txt unsaved: while hidden editor-hidden says unsaved 1; after Show edit.txt's tab
                    is unsaved and its line 1 starts "kept-me-7391"; the disk unchanged
  H6 place-kept     as H4 with long.txt at line 250 (Ctrl+G 250, then End and Home and four Right: column 5): after
                    Show, long.txt's editor-text "first" and "cursors" are those before the hide
  H7 open-shows     hidden with edit.txt unsaved, each of: (a) a Files tree click on two.txt, (b) the palette's Open file
                    with "HIH/two.txt", (c) `printf 'two.txt:1\\n'` in the terminal and Ctrl+click on it, (d) two.txt
                    changed on disk and its row clicked in the Changes tool: within 2 s the editor pane is drawn with
                    every tab it had plus two.txt once, two.txt active, edit.txt unsaved, and editor-hidden absent
                    (the editor is hidden again before each route)
  H8 show-button    the Show editor button and the palette's "Show editor": both absent before any hide; present while
                    hidden; a click on the button brings the editor back as H4; both absent again after; in a window
                    that never opened an editor neither exists
  H9 guard          hidden with edit.txt unsaved: (a) WM_DELETE_WINDOW and (b) Ctrl+Shift+W in the only terminal ask
                    as gate_close_unsaved.py's "asks", with "Save or discard first: edit.txt has unsaved changes." and
                    "Closing this closes the window. Save or discard first: edit.txt."; the question shows with the
                    editor drawn; Cancel: the window runs, the editor drawn and still unsaved
  H10 ctrl-w        edit.txt and two.txt saved, the editor focused: Ctrl+W leaves one editor tab, the pane drawn;
                    Ctrl+W again: no editor-pane drawn, editor-hidden absent, no Show editor button
  H11 docs          docs/shortcuts.md's line holding "Ctrl+Shift+W" holds "Hide editor"; docs/shortcuts.md names
                    "Hide editor" and "Show editor"; docs/terminal.md names "Hide editor" and "Show editor"

Planted faults (BOLTTY_CONTROL_FAULT, the window), each must fail its check: hide-asks H1, hide-x-closes H2,
palette-hide-closes H3, show-loses-active H4, hide-drops-dirty H5, show-loses-place H6, open-stays-hidden H7,
show-button-always H8, guard-skips-hidden H9, last-tab-hides H10; docs-old-row H11 (the gate's own copy of the docs
gets the old Ctrl+Shift+W row back).

Prints one "PASS Hn name" or "FAIL Hn name: why" line per check, then PASS (exit 0) or FAIL (exit 1).
"""

import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
for folder in (HERE, HERE.parent / "window-chrome", HERE.parent / "side-tabs"):
    sys.path.insert(0, str(folder))
import gate_close_unsaved as cu
from chrome_harness import Fail, until
from gate_tabs import click_at, text_cell

ARGS = sys.argv[1:]
ONLY = set((cu.arg("--only") or "").split(",")) - {""}
NAMES = {
    "H1": "key",
    "H2": "tab-bar-x",
    "H3": "palette-hide",
    "H4": "tabs-kept",
    "H5": "unsaved-kept",
    "H6": "place-kept",
    "H7": "open-shows",
    "H8": "show-button",
    "H9": "guard",
    "H10": "ctrl-w",
    "H11": "docs",
}
LONG = "".join(f"line {n}\n" for n in range(1, 301))
results = {}


def check(number, passed, why=""):
    results[number] = bool(passed)
    print(f"PASS {number} {NAMES[number]}" if passed else f"FAIL {number} {NAMES[number]}: {why}", flush=True)


def lines(w, name):
    return w.win.landmark_lines(name)


def drawn_editor(w):
    return any(cu.drawn(line) for line in lines(w, "editor-pane").values())


def hidden(w):
    line = lines(w, "editor-hidden").get(0)
    return line if cu.drawn(line) else None


def tabs(w):
    """[(name, unsaved, active)] of the drawn editor tabs, in order."""
    found = lines(w, "editor-tab")
    return [
        (found[i].get("text"), bool(found[i].get("unsaved")), bool(found[i].get("active")))
        for i in sorted(found)
        if cu.drawn(found[i])
    ]


def editor_text(w):
    for line in lines(w, "editor-text").values():
        if cu.drawn(line):
            return line
    return None


def button(w, label, kind="icon-button"):
    return w.control(label, kind)


def pane_width(w):
    box = w.win.landmark_box("pane", 0) or [0, 0, 0, 0]
    return box[2]


def focus_editor(w):
    box = (editor_text(w) or {}).get("box")
    if not box:
        raise Fail("no editor text to click")
    w.win.click_box(box)
    time.sleep(0.3)


def palette(w, words, label):
    w.win.key("ctrl+shift+p")
    w.win.type(words)
    row = cu.wait(
        lambda: next((c for c in (w.win.screen("palette") or {}).get("controls", []) if c.get("label") == label), None),
        5,
    )
    if row is None:
        w.win.key("Escape")
        return None
    w.win.key("Return")
    time.sleep(0.5)
    return row


def written(w):
    return [p.read_text() for p in (w.path, w.two)]


def hides(w, act, files, unsaved, typed_mark):
    """What is wrong with a hide by `act` (the module docstring's "hides")."""
    wrong = []
    width = pane_width(w)
    disk = written(w)
    act()
    if not cu.wait(lambda: not drawn_editor(w) and hidden(w), 1.0):
        wrong.append(f"not hidden within 1 s (editor drawn {drawn_editor(w)}, editor-hidden {hidden(w)})")
    line = hidden(w) or {}
    if (line.get("files"), line.get("unsaved")) != (files, unsaved):
        wrong.append(f"editor-hidden {line.get('files')}, {line.get('unsaved')}; want {files}, {unsaved}")
    end = time.monotonic() + 2
    while time.monotonic() < end:
        if w.notice() or w.question():
            wrong.append("it asked")
            break
        time.sleep(0.1)
    if not pane_width(w) > width:
        wrong.append(f"the terminal did not take the room ({width} -> {pane_width(w)})")
    w.win.type(f"echo {typed_mark}\n")
    pane = w.win.pane_of(0)
    if not cu.wait(lambda: w.win.pane_text(pane).count(typed_mark) >= 2, 3):
        wrong.append("the terminal did not get the keyboard")
    if written(w) != disk:
        wrong.append("the disk changed")
    return wrong


def open_lasting(w, name):
    """Opens ~/HIH/`name` in a lasting tab with Open file (Ctrl+Shift+O): a single click in the Files tree opens a
    preview tab, which the next single click would replace."""
    w.win.key("ctrl+shift+o")
    w.win.type(f"HIH/{name}")
    w.win.key("Return")
    until(lambda: any(t[0] == name for t in tabs(w)), f"{name} open", 10)
    time.sleep(0.5)


def lasting(w):
    """Makes the editor's first tab (edit.txt, opened from the Files tree as a preview when nothing was typed) a
    lasting one, by opening it again with Open file."""
    open_lasting(w, "edit.txt")


def three(settings, typed=True):
    """A window with edit.txt (unsaved when `typed`), two.txt and long.txt open in that order, long.txt active."""
    w = cu.Unsaved(settings, typed=typed)
    (w.win.work / "home/HIH/long.txt").write_text(LONG)
    if not typed:
        lasting(w)
    open_lasting(w, "two.txt")
    open_lasting(w, "long.txt")
    until(lambda: [t[0] for t in tabs(w)] == ["edit.txt", "two.txt", "long.txt"], "three editor tabs", 10)
    return w


def show(w):
    if not palette(w, "Show editor", "Show editor"):
        raise Fail("no Show editor row in the palette")
    until(lambda: drawn_editor(w), "the editor after Show editor", 3)
    time.sleep(0.5)


def hide_by_key(w):
    focus_editor(w)
    w.win.key("ctrl+shift+w")
    until(lambda: not drawn_editor(w), "the editor hidden", 2)


# ---------------------------------------------------------------- the checks


def h1(w):
    """(a): edit.txt unsaved, two.txt saved."""
    open_lasting(w, "two.txt")
    focus_editor(w)
    return hides(w, lambda: w.win.key("ctrl+shift+w"), 2, 1, "hidden-typed-1")


def h1_saved(w):
    """(b): both saved (a window where nothing was typed)."""
    open_lasting(w, "two.txt")
    focus_editor(w)
    return [f"saved: {problem}" for problem in hides(w, lambda: w.win.key("ctrl+shift+w"), 2, 0, "hidden-typed-2")]


def h2(w):
    open_lasting(w, "two.txt")
    x = button(w, "Hide editor")
    strip = next((line.get("box") for line in lines(w, "editor-tabs").values() if cu.drawn(line)), None)
    if not x or not strip:
        return [f"no Hide editor button ({x}) or editor-tabs strip ({strip})"]
    wrong = []
    if x.get("tooltip") != "Hide editor":
        wrong.append(f"tooltip {x.get('tooltip')!r}")
    if not (
        strip[0] <= x["box"][0]
        and x["box"][0] + x["box"][2] <= strip[0] + strip[2]
        and strip[0] + strip[2] - (x["box"][0] + x["box"][2]) <= 8
    ):
        wrong.append(f"the × {x['box']} is not at the right end of the strip {strip}")
    wrong += hides(w, lambda: w.win.click_box(x["box"]), 2, 1, "hidden-typed-3")
    show(w)
    if [t[0] for t in tabs(w)] != ["edit.txt", "two.txt"]:
        wrong.append(f"tabs after Show {tabs(w)}")
    return wrong


def h3(w):
    open_lasting(w, "two.txt")
    focus_editor(w)
    missing = []
    wrong = hides(
        w,
        lambda: palette(w, "Hide editor", "Hide editor") or missing.append("no Hide editor row"),
        2,
        1,
        "hidden-typed-4",
    )
    wrong = missing + wrong
    show(w)
    if [t[0] for t in tabs(w)] != ["edit.txt", "two.txt"]:
        wrong.append(f"tabs after Show {tabs(w)}")
    return wrong


def h4(w):
    before = tabs(w)
    hide_by_key(w)
    show(w)
    after = tabs(w)
    wrong = []
    if [t[0] for t in after] != ["edit.txt", "two.txt", "long.txt"]:
        wrong.append(f"tabs {after}, before {before}")
    if [t[0] for t in after if t[2]] != ["long.txt"]:
        wrong.append(f"active {[t[0] for t in after if t[2]]}, want long.txt")
    return wrong


def h5(w):
    disk = written(w)
    hide_by_key(w)
    wrong = []
    if (hidden(w) or {}).get("unsaved") != 1:
        wrong.append(f"editor-hidden while hidden: {hidden(w)}")
    show(w)
    tab = button(w, "edit.txt", "tab")
    if tab:
        w.win.click_box(tab["box"])
        time.sleep(0.5)
    if not {t[0]: t[1] for t in tabs(w)}.get("edit.txt"):
        wrong.append(f"edit.txt not unsaved after Show: {tabs(w)}")
    if not (w.editor_line() or "").startswith("kept-me-7391"):
        wrong.append(f"edit.txt line 1 {w.editor_line()!r}")
    if written(w) != disk:
        wrong.append("the disk changed")
    return wrong


def h6(w):
    focus_editor(w)
    w.win.key("ctrl+g")
    w.win.type("250")
    w.win.key("Return", "End", "Home", "Right", "Right", "Right", "Right")
    time.sleep(0.8)
    text = editor_text(w) or {}
    place = (text.get("first"), text.get("cursors"))
    if not place[1] or place[1][-1] != [249, 4]:
        return [f"setup: the cursor is at {place[1]}, want [249, 4]"]
    # The editor has the keyboard already: a click to focus it would move the cursor.
    w.win.key("ctrl+shift+w")
    until(lambda: not drawn_editor(w), "the editor hidden", 2)
    show(w)
    after = editor_text(w) or {}
    got = (after.get("first"), after.get("cursors"))
    return [] if got == place else [f"first and cursors {got}, before {place}"]


def comes_back(w, route, act):
    """Hides the editor, opens two.txt by `act`, and says what is wrong."""
    hide_by_key(w)
    act()
    if not cu.wait(lambda: drawn_editor(w), 2):
        return [f"{route}: the editor stayed hidden"]
    time.sleep(0.5)
    wrong = []
    names = [t[0] for t in tabs(w)]
    if sorted(names) != sorted(set(names)) or set(names) != {"edit.txt", "two.txt", "long.txt"}:
        wrong.append(f"{route}: tabs {names}")
    if [t[0] for t in tabs(w) if t[2]] != ["two.txt"]:
        wrong.append(f"{route}: active {[t[0] for t in tabs(w) if t[2]]}")
    if not {t[0]: t[1] for t in tabs(w)}.get("edit.txt"):
        wrong.append(f"{route}: edit.txt not unsaved")
    if hidden(w):
        wrong.append(f"{route}: editor-hidden still drawn")
    return wrong


def h7(w):
    hih = w.win.work / "home/HIH"
    wrong = []
    # long.txt is made the active tab before each route, so each route has to make two.txt the active tab.

    def to_long():
        tab = button(w, "long.txt", "tab")
        if tab:
            w.win.click_box(tab["box"])

    wrong += comes_back(w, "Files", lambda: w.open_from_tree("two.txt"))
    to_long()
    wrong += comes_back(
        w, "Open file", lambda: (w.win.key("ctrl+shift+o"), w.win.type("HIH/two.txt"), w.win.key("Return"))
    )
    to_long()

    def ctrl_click():
        w.send_shell("cd ~/HIH && printf 'two.txt:1\\n'\n")
        point = cu.wait(lambda: text_cell(w.win, "two.txt:1"), 5)
        if point is None:
            raise Fail("two.txt:1 not on the terminal's screen")
        click_at(w.win, point, ctrl=True)

    wrong += comes_back(w, "path:line", ctrl_click)
    to_long()

    def changes():
        (hih / "two.txt").write_text("alpha\nbeta\nchanged\n")
        changes_tab = button(w, "Changes", None)
        if changes_tab:
            w.win.click_box(changes_tab["box"])
        row = cu.wait(
            lambda: next(
                (c for c in w.controls() if c.get("label") == "two.txt" and c.get("kind") == "list-row"), None
            ),
            5,
        )
        if row is None:
            raise Fail("two.txt not listed in the Changes tool")
        w.win.click_box(row["box"])

    wrong += comes_back(w, "Changes", changes)
    return wrong


def h8(w):
    wrong = []

    def palette_has(label):
        w.win.key("ctrl+shift+p")
        w.win.type(label)
        time.sleep(0.8)
        found = any(c.get("label") == label for c in (w.win.screen("palette") or {}).get("controls", []))
        w.win.key("Escape")
        time.sleep(0.3)
        return found

    if button(w, "Show editor") or palette_has("Show editor"):
        wrong.append("Show editor offered before any hide")
    hide_by_key(w)
    shown_button = cu.wait(lambda: button(w, "Show editor"), 2)
    if not shown_button or not palette_has("Show editor"):
        wrong.append(f"while hidden: button {bool(shown_button)}, palette row {palette_has('Show editor')}")
    if shown_button:
        w.win.click_box(button(w, "Show editor")["box"])
        if not cu.wait(lambda: drawn_editor(w), 2):
            wrong.append("the button did not bring the editor back")
        elif [t[0] for t in tabs(w)] != ["edit.txt", "two.txt", "long.txt"]:
            wrong.append(f"tabs after the button {tabs(w)}")
    time.sleep(0.5)
    if button(w, "Show editor") or palette_has("Show editor"):
        wrong.append("Show editor still offered after Show")
    return wrong


def h8_bare():
    """H8's last part: a window that never opened an editor offers no Show editor."""
    work = Path(cu.tempfile.mkdtemp(prefix="boltty-hide-"))
    win = cu.SideWindow(
        work,
        cu.APP,
        cu.config(command_input="classic"),
        fault=cu.FAULT,
        extra_env={"SHELL": "/bin/bash", "PATH": "/usr/bin:/bin"},
    )
    try:
        until(lambda: win.screen("main-window"), "the window draws", 20)
        time.sleep(1)
        labels = [c.get("label") for c in (win.screen("main-window") or {}).get("controls", [])]
        win.key("ctrl+shift+p")
        win.type("Show editor")
        time.sleep(0.8)
        rows = [c.get("label") for c in (win.screen("palette") or {}).get("controls", [])]
        return (
            [f"Show editor offered with no editor ({'button' if 'Show editor' in labels else 'palette'})"]
            if ("Show editor" in labels or "Show editor" in rows)
            else []
        )
    finally:
        win.close()
        if not cu.KEEP:
            shutil.rmtree(work, ignore_errors=True)


def h9(w, route):
    hide_by_key(w)
    if route == "window":
        w.wm_close()
        text = cu.WINDOW_TEXT.format("edit.txt", "has")
    else:
        w.focus_terminal()
        w.win.key("ctrl+shift+w")
        text = cu.LAST_TEXT.format("edit.txt")
    wrong = [f"{route}: {problem}" for problem in w.asks(text)]
    if not drawn_editor(w):
        wrong.append(f"{route}: the question shows without the editor")
    w.press("Cancel")
    time.sleep(1)
    if not w.running():
        wrong.append(f"{route}: the window ended after Cancel")
    if not drawn_editor(w) or not w.unsaved():
        wrong.append(f"{route}: after Cancel the editor drawn {drawn_editor(w)}, unsaved {w.unsaved()}")
    return wrong


def h10(w):
    open_lasting(w, "two.txt")
    focus_editor(w)
    w.win.key("ctrl+w")
    wrong = []
    if not cu.wait(lambda: len(tabs(w)) == 1, 2) or not drawn_editor(w):
        wrong.append(f"after one Ctrl+W: tabs {tabs(w)}, drawn {drawn_editor(w)}")
    focus_editor(w)
    w.win.key("ctrl+w")
    time.sleep(1.5)
    if drawn_editor(w) or hidden(w) or button(w, "Show editor"):
        wrong.append(
            f"after the last tab: drawn {drawn_editor(w)}, editor-hidden {hidden(w)}, "
            f"button {bool(button(w, 'Show editor'))}"
        )
    return wrong


def h11():
    docs = REPO / "docs"
    shortcuts = (docs / "shortcuts.md").read_text(encoding="utf-8")
    terminal = (docs / "terminal.md").read_text(encoding="utf-8")
    if cu.FAULT == "docs-old-row":
        shortcuts = "\n".join(
            "| Ctrl+Shift+W | Close the focused pane |" if "Ctrl+Shift+W" in line else line
            for line in shortcuts.splitlines()
        )
    wrong = []
    rows = [line for line in shortcuts.splitlines() if "Ctrl+Shift+W" in line]
    if not rows or not any("Hide editor" in line for line in rows):
        wrong.append(f"shortcuts.md's Ctrl+Shift+W lines {rows}")
    for name, text in (("shortcuts.md", shortcuts), ("terminal.md", terminal)):
        for words in ("Hide editor", "Show editor"):
            if words not in text:
                wrong.append(f"{name} lacks {words!r}")
    return wrong


def run(number, make, body):
    if ONLY and number not in ONLY:
        return
    w = None
    try:
        w = make() if make else None
        wrong = body(w) if make else body()
    except (Fail, KeyError, IndexError, TypeError, ValueError, OSError, subprocess.CalledProcessError) as error:
        wrong = [f"stopped: {error}"]
    finally:
        if w is not None:
            w.close()
    check(number, not wrong, "; ".join(wrong))


def git_fixture(w):
    hih = w.win.work / "home/HIH"
    (hih / "long.txt").write_text(LONG)
    env = dict(
        os.environ,
        GIT_AUTHOR_NAME="gate",
        GIT_AUTHOR_EMAIL="gate@example.invalid",
        GIT_COMMITTER_NAME="gate",
        GIT_COMMITTER_EMAIL="gate@example.invalid",
        HOME=str(w.win.work / "home"),
    )
    for argv in (["init", "-q"], ["add", "edit.txt", "two.txt", "long.txt"], ["commit", "-q", "-m", "fixture"]):
        subprocess.run(["git", "-C", str(hih), *argv], env=env, check=True, capture_output=True)


def main():
    if unknown := [number for number in sorted(ONLY) if number not in NAMES]:
        print(f"no such check: {', '.join(unknown)}; the checks are {', '.join(NAMES)}", file=sys.stderr)
        return 2
    # The classic input: text typed after a hide goes straight to the shell, whose output shows in the pane text.
    settings = cu.config(command_input="classic")

    def unsaved_window():
        return cu.Unsaved(settings)

    def saved_window():
        w = cu.Unsaved(settings, typed=False)
        lasting(w)
        return w

    def three_unsaved():
        return three(settings)

    def three_saved():
        return three(settings, typed=False)

    def three_git():
        w = three(settings)
        git_fixture(w)
        return w

    if not ONLY or "H1" in ONLY:
        wrong = []
        for make, body in ((unsaved_window, h1), (saved_window, h1_saved)):
            w = None
            try:
                w = make()
                wrong += body(w)
            except (Fail, KeyError, IndexError, TypeError, ValueError, OSError) as error:
                wrong.append(f"stopped: {error}")
            finally:
                if w is not None:
                    w.close()
        check("H1", not wrong, "; ".join(wrong))
    run("H2", unsaved_window, h2)
    run("H3", unsaved_window, h3)
    run("H4", three_saved, h4)
    run("H5", three_unsaved, h5)
    run("H6", three_saved, h6)
    run("H7", three_git, h7)
    if not ONLY or "H8" in ONLY:
        wrong = []
        try:
            w = three(settings)
            try:
                wrong += h8(w)
            finally:
                w.close()
            wrong += h8_bare()
        except (Fail, KeyError, IndexError, TypeError, ValueError, OSError) as error:
            wrong.append(f"stopped: {error}")
        check("H8", not wrong, "; ".join(wrong))
    if not ONLY or "H9" in ONLY:
        wrong = []
        for route in ("window", "terminal"):
            w = None
            try:
                w = cu.Unsaved(settings)
                wrong += h9(w, route)
            except (Fail, KeyError, IndexError, TypeError, ValueError, OSError) as error:
                wrong.append(f"{route}: stopped: {error}")
            finally:
                if w is not None:
                    w.close()
        check("H9", not wrong, "; ".join(wrong))

    run("H10", saved_window, h10)
    run("H11", None, h11)
    failed = [n for n, ok in results.items() if not ok]
    print("FAIL" if failed or not results else "PASS", flush=True)
    return 1 if failed or not results else 0


if __name__ == "__main__":
    sys.exit(main())
