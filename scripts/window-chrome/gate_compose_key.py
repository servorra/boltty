#!/usr/bin/env python3
"""Compose gate: until the new window has a compose box, Ctrl+Shift+Enter does nothing there and nothing offers it.

The defect this guards against (2026-11-30): the window had no handler for the compose chord, so it went on to the
pane. In a running program it arrived as a plain carriage return, which could send a half-typed prompt to an agent,
and the palette's Compose row replayed the same keystroke. The decision: the window takes the chord and does nothing
with it, and the palette, Settings (Keys, and the Editor page's compose settings) and the documents do not offer
Compose in the new window.

Usage: gate_compose_key.py [--app PATH] [--fault compose-key-to-pane] [--keep]

One boltty-gpui window (--app, else $BOLTTY_GPUI_BIN, else target/release/boltty-gpui), copied first into a scratch
folder so a build during the run cannot change what is tested, in the side tabs harness (side_window.SideWindow:
private Xvfb, scratch HOME and XDG folders, bash in ~/HIH) at scale 1 with the default settings. The raw reader is a
script this gate writes: it puts its terminal in raw mode, appends every chunk it reads to a log as hex and ends at
"q"; asked to, it switches to the alternate screen first, as a full-screen agent does. Keys are pressed with xdotool.
The gate takes the window-gate lock <tmp>/boltty-gate.lock (BOLTTY_GATE_LOCK, else in BOLTTY_GATE_TMP or TMPDIR),
unless BOLTTY_GATE_LOCK_HELD=1 says the caller holds it.

Expected results, fixed before the run. The bytes of Enter with its modifiers are those of v2.0.0-dev.37, recorded
before the change: Enter, Shift+Enter, Ctrl+Enter and Ctrl+Shift+Enter each sent 0d, on both screens.
  K1 chord-normal     the reader on the normal screen: Ctrl+Shift+Enter three times, then "x": the reader receives
                      exactly 78, nothing before it.
  K2 chord-alternate  the same with the reader on the alternate screen (the server's input_state must say
                      alternate_screen, or the check fails).
  K3 enter-bytes      on both screens: Enter, Shift+Enter and Ctrl+Enter each reach the reader as 0d.
  K4 prompt           at the shell's prompt, "echo marker-$((40+2))" typed into the command input, then the chord:
                      2 s later the command-input landmark is unchanged (text, mode, takes_keys, aside), the pane
                      holds no "marker-42", no screen appeared and the panes and tabs are the same. Then Enter, and
                      "marker-42" is in the pane within 5 s, so the input did have the keyboard.
  K5 palette          Ctrl+Shift+P, "Compose" typed: no palette control labelled exactly "Compose", while the row
                      that runs the typed text, 'Run “Compose” in this pane', is there (the list follows the query).
                      Reopened with "Open file" typed: a control labelled "Open file".
  K6 keys-page        Settings > Keys, scrolled from top to bottom: no row described "Write a long prompt, then send
                      it to the pane." and none whose description says "long prompt"; the rows described "Open a file
                      in the editor." and "Show or hide the tools panel." are there.
  K7 docs             scripts/gate-docs.sh exits 0; docs/shortcuts.md keeps its `Ctrl+Shift+Enter` row (gate-docs
                      wants a row for every chord of the key table, and the old window still composes); and in
                      README.md, docs/getting-started.md, docs/shortcuts.md and docs/compose-api.md every block that
                      names Ctrl+Shift+Enter says "new window" and "does nothing". A block is a paragraph, a list item or
                      a table row. K7 reads this checkout, not the binary.
  K8 editor-page      Settings > Editor, scrolled from top to bottom: no row for compose_dictionary,
                      compose_dictionary_dir or compose_send_enter (only the old window's compose box reads them);
                      7 group headings (Text, Indentation, Editing, Saving, Files, Language servers, Git; headings
                      are recorded without their text, so they are counted; dev.37 had an eighth, Compose); the rows
                      editor_git_marks and lsp_idle_stop_s are there.

Planted fault (a boltty-gpui built with control-faults, BOLTTY_CONTROL_FAULT): compose-key-to-pane brings the defect
back (the chord goes on to the pane, the palette and Keys rows and the Editor page's compose settings return). K1,
K2, K5, K6 and K8 must FAIL. K3 and K4 hold what must not change, and K7 reads the checkout.

Prints one "PASS Kn name" or "FAIL Kn name: why" line per check, "measured" lines with what was seen, then PASS
(exit 0) or FAIL (exit 1).
"""

from __future__ import annotations

import base64
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "side-tabs"))
sys.path.insert(0, str(HERE.parent))
from boltty_gate_app import pin_binaries
from chrome_harness import Fail, until
from side_window import SideWindow

ARGS = sys.argv[1:]


def arg(name: str, default: str | None = None) -> str | None:
    """The value after `name` on the command line, or `default`."""
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(arg("--app") or os.environ.get("BOLTTY_GPUI_BIN") or str(REPO / "target/release/boltty-gpui")).resolve()
FAULT = arg("--fault")
KEEP = "--keep" in ARGS
TMP = os.environ.get("BOLTTY_GATE_TMP") or os.environ.get("TMPDIR") or "/tmp"
GATE_LOCK = os.environ.get("BOLTTY_GATE_LOCK") or f"{TMP}/boltty-gate.lock"
FAULTS = {"compose-key-to-pane"}

CHORD = "ctrl+shift+Return"
CHORD_PRESSES = 3
ENTER_KEYS = (("Enter", "Return"), ("Shift+Enter", "shift+Return"), ("Ctrl+Enter", "ctrl+Return"))
ENTER_BYTES = ["0d"]  # recorded on v2.0.0-dev.37 for each of ENTER_KEYS, and for the chord itself
X_BYTES = ["78"]
TYPED, RESULT = "echo marker-$((40+2))", "marker-42"
INPUT_FIELDS = ("text", "mode", "takes_keys", "aside")
KEYS_ROW = "Write a long prompt, then send it to the pane."
KEYS_NEIGHBOURS = ("Open a file in the editor.", "Show or hide the tools panel.")
COMPOSE_KEYS = ("compose_dictionary", "compose_dictionary_dir", "compose_send_enter")
EDITOR_NEIGHBOURS = ("editor_git_marks", "lsp_idle_stop_s")
EDITOR_GROUPS = 7
DOCUMENTS = ("README.md", "docs/getting-started.md", "docs/shortcuts.md", "docs/compose-api.md")
DOCUMENT_CHORD = "Ctrl+Shift+Enter"
SHORTCUT_ROW = "| `Ctrl+Shift+Enter` |"
READER = """import os, sys, termios, tty
old = termios.tcgetattr(0)
tty.setraw(0)
try:
    if sys.argv[2:] == ["alternate"]:
        os.write(1, b"\\x1b[?1049h")
    with open(sys.argv[1], "a", encoding="ascii") as log:
        log.write("ready\\n")
        log.flush()
        while True:
            data = os.read(0, 64)
            log.write(data.hex(" ") + "\\n")
            log.flush()
            if not data or data == b"q":
                break
finally:
    if sys.argv[2:] == ["alternate"]:
        os.write(1, b"\\x1b[?1049l")
    termios.tcsetattr(0, termios.TCSADRAIN, old)
"""

NAMES = {
    "K1": "chord-normal",
    "K2": "chord-alternate",
    "K3": "enter-bytes",
    "K4": "prompt",
    "K5": "palette",
    "K6": "keys-page",
    "K7": "docs",
    "K8": "editor-page",
}
WINDOW_CHECKS = ("K1", "K2", "K3", "K4", "K5", "K6", "K8")
results: dict[str, bool] = {}


def check(number: str, problems: list[str]) -> None:
    """Records and prints one check's result: it passes when there are no problems."""
    results[number] = not problems
    verdict = f"FAIL {number} {NAMES[number]}: {'; '.join(problems)}" if problems else f"PASS {number} {NAMES[number]}"
    print(verdict, flush=True)


def true_within(test: Callable[[], Any], seconds: float) -> bool:
    """Whether `test()` becomes true within `seconds`."""
    end = time.monotonic() + seconds
    while not test():
        if time.monotonic() > end:
            return False
        time.sleep(0.05)
    return True


# ---------------------------------------------------------------- the pane


def command_input(win: SideWindow) -> dict[str, Any]:
    """The command input's landmark: its text, mode, whether it takes the keys and why it stepped aside."""
    line = win.landmark_lines("command-input").get(0) or {}
    return {key: line.get(key) for key in INPUT_FIELDS}


def at_prompt(win: SideWindow) -> bool:
    """Whether the pane's command input has the keys."""
    now = command_input(win)
    return now["takes_keys"] is True and now["aside"] is None


def received(log: Path) -> list[str]:
    """The chunks the reader has logged, as hex."""
    return log.read_text(encoding="ascii").splitlines()


def press(win: SideWindow, log: Path, key: str) -> list[str]:
    """Presses `key` and gives what the reader received from it: waits up to 3 s for a chunk, then 0.5 s for more."""
    mark = len(received(log))
    win.key(key)
    true_within(lambda: len(received(log)) > mark, 3.0)
    time.sleep(0.5)
    return received(log)[mark:]


def reader_checks(win: SideWindow, pane: str, enter_problems: list[str], screen: str, number: str) -> None:
    """K1 or K2 on one screen, and that screen's share of K3."""
    script = win.work / "reader.py"
    script.write_text(READER, encoding="utf-8")
    log = win.work / f"reader-{screen}.log"
    extra = " alternate" if screen == "alternate" else ""
    line = f"python3 {script} {log}{extra}\r"
    win.owner.call(3, "input", tab_id=pane, data=base64.b64encode(line.encode()).decode())
    until(lambda: log.exists() and "ready" in received(log), f"the reader starts on the {screen} screen", 20)
    until(lambda: not at_prompt(win), "the command input steps aside for the reader", 10)
    time.sleep(1.0)
    problems = []
    if screen == "alternate":
        state = win.owner.call(4, "input_state", tab_id=pane)
        if state.get("alternate_screen") is not True:
            problems.append(f"the reader is not on the alternate screen: {state}")
    mark = len(received(log))
    for _ in range(CHORD_PRESSES):
        win.key(CHORD)
        time.sleep(0.3)
    time.sleep(1.0)
    win.key("x")
    true_within(lambda: X_BYTES[0] in received(log)[mark:], 5.0)
    time.sleep(0.5)
    got = received(log)[mark:]
    print(f"measured: {screen} screen, {CHORD_PRESSES} x Ctrl+Shift+Enter then x: the program got {got}", flush=True)
    if got != X_BYTES:
        problems.append(f"the program got {got}, want {X_BYTES}")
    check(number, problems)
    for name, key in ENTER_KEYS:
        got = press(win, log, key)
        print(f"measured: {screen} screen, {name}: the program got {got}", flush=True)
        if got != ENTER_BYTES:
            enter_problems.append(f"{name} on the {screen} screen: {got}, want {ENTER_BYTES}")
    win.key("q")
    until(lambda: at_prompt(win), "the command input is back after the reader", 20)
    time.sleep(0.5)


def screen_names(win: SideWindow) -> set[str]:
    """Every screen the control record has named so far."""
    return {str(line.get("screen")) for line in win.records() if line.get("record") == "screen"}


def prompt_check(win: SideWindow, pane: str) -> None:
    """K4."""
    win.type(TYPED)
    until(lambda: command_input(win)["text"] == TYPED, "the command input holds the typed text", 5)
    time.sleep(0.5)
    before, screens = command_input(win), screen_names(win)
    layout = (len(win.panes()), len(win.workspace()["groups"]))
    win.key(CHORD)
    time.sleep(2.0)
    problems = []
    after = command_input(win)
    if after != before:
        problems.append(f"the command input changed: {before} -> {after}")
    if RESULT in win.pane_text(pane):
        problems.append("the typed command ran")
    if new := screen_names(win) - screens:
        problems.append(f"new screens: {sorted(new)}")
    now = (len(win.panes()), len(win.workspace()["groups"]))
    if now != layout:
        problems.append(f"panes and tabs changed: {layout} -> {now}")
    win.key("Return")
    if not true_within(lambda: RESULT in win.pane_text(pane), 5.0):
        problems.append(f"Enter did not run the typed command ({RESULT!r} not in the pane within 5 s)")
    check("K4", problems)


# ---------------------------------------------------------------- the palette and Settings


def palette_labels(win: SideWindow, query: str) -> list[str]:
    """The labels of the palette's controls with `query` typed into a freshly opened palette; closes it again."""
    mark = len(win.records())
    win.key("ctrl+shift+p")
    until(
        lambda: any(r.get("screen") == "palette" for r in win.records()[mark:]), "Ctrl+Shift+P opens the palette", 5
    )
    time.sleep(0.5)
    win.type(query)
    time.sleep(1.0)
    line = win.screen("palette") or {}
    labels = [str(c.get("label")) for c in line.get("controls", [])]
    win.key("Escape")
    time.sleep(0.8)
    return labels


def palette_check(win: SideWindow) -> None:
    """K5."""
    problems = []
    labels = palette_labels(win, "Compose")
    print(f'measured: palette, "Compose" typed: {labels}', flush=True)
    if "Compose" in labels:
        problems.append(f"the palette offers Compose: {labels}")
    if "Run “Compose” in this pane" not in labels:
        problems.append(f"the list does not follow the query (no row running the typed text): {labels}")
    labels = palette_labels(win, "Open file")
    if "Open file" not in labels:
        problems.append(f'control: no "Open file" row with it typed: {labels}')
    check("K5", problems)


def shown(line: dict[str, Any]) -> bool:
    """Whether a landmark line is a drawn one: an absent landmark has an empty box."""
    return any(line.get("box") or [0, 0, 0, 0])


def open_settings_page(win: SideWindow, page: str) -> None:
    """Settings open on `page`."""
    panel = win.landmark_box("settings-panel")
    if not panel or not any(panel):
        win.key("ctrl+comma")
        until(lambda: any(win.landmark_box("settings-panel") or []), "Ctrl+, opens Settings", 5)

    def item() -> dict[str, Any] | None:
        line = win.screen("settings") or {}
        return next(
            (c for c in line.get("controls", []) if c.get("group") == "settings-pages" and c.get("label") == page),
            None,
        )

    win.click_box(until(item, f"the section list holds {page}", 5)["box"])
    until(lambda: (win.screen("settings") or {}).get("page") == page, f"the {page} page opens", 5)
    time.sleep(0.8)


def whole_page(win: SideWindow) -> tuple[set[str], set[str], set[int]]:
    """(row descriptions, row keys, group heading numbers) of the open Settings page, scrolled top to bottom."""
    box = win.landmark_box("settings-panel") or [0, 0, 800, 600]
    x, y = box[0] + box[2] * 2 // 3, box[1] + box[3] // 2
    descriptions: set[str] = set()
    keys: set[str] = set()
    groups: set[int] = set()
    for _ in range(20):
        win.wheel(x, y, 2, down=False)
    time.sleep(0.5)
    for _ in range(40):
        descriptions |= {
            str(line.get("text")) for line in win.landmark_lines("settings-row-description").values() if shown(line)
        }
        keys |= {
            str(line["key"]) for line in win.landmark_lines("settings-row").values() if line.get("key") and shown(line)
        }
        groups |= {index for index, line in win.landmark_lines("settings-group-label").items() if shown(line)}
        win.wheel(x, y, 2, down=True)
        time.sleep(0.1)
    return descriptions, keys, groups


def keys_page_check(win: SideWindow) -> None:
    """K6."""
    open_settings_page(win, "Keys")
    descriptions, _, _ = whole_page(win)
    print(f"measured: Keys page, {len(descriptions)} row descriptions", flush=True)
    problems = []
    if offered := sorted(d for d in descriptions if d == KEYS_ROW or "long prompt" in d.lower()):
        problems.append(f"the Keys page offers Compose: {offered}")
    if missing := [d for d in KEYS_NEIGHBOURS if d not in descriptions]:
        problems.append(f"control: rows missing: {missing}")
    check("K6", problems)


def editor_page_check(win: SideWindow) -> None:
    """K8."""
    open_settings_page(win, "Editor")
    _, keys, groups = whole_page(win)
    print(f"measured: Editor page, {len(keys)} rows with a key, {len(groups)} group headings", flush=True)
    problems = []
    if offered := sorted(set(COMPOSE_KEYS) & keys):
        problems.append(f"compose settings shown: {offered}")
    if len(groups) != EDITOR_GROUPS:
        problems.append(f"{len(groups)} group headings, want {EDITOR_GROUPS}")
    if missing := [key for key in EDITOR_NEIGHBOURS if key not in keys]:
        problems.append(f"control: rows missing: {missing}")
    check("K8", problems)


# ---------------------------------------------------------------- the documents


def blocks(text: str) -> list[str]:
    """A Markdown text's paragraphs, list items and table rows, each on one line."""
    found: list[list[str]] = [[]]
    for line in text.splitlines():
        stripped = line.strip()
        if not stripped or re.match(r"(- |\* |\d+\. |\||#)", stripped):
            found.append([])
        if stripped:
            found[-1].append(stripped)
    return [" ".join(block) for block in found if block]


def docs_check() -> None:
    """K7."""
    problems = []
    env = {key: value for key, value in os.environ.items() if key != "BOLTTY_GATE_FAULT"}
    run = subprocess.run(
        ["bash", str(REPO / "scripts/gate-docs.sh")], env=env, capture_output=True, text=True, check=False
    )
    if run.returncode != 0:
        problems.append(f"gate-docs.sh exits {run.returncode}: {(run.stdout + run.stderr).strip()[-300:]}")
    for name in DOCUMENTS:
        for block in blocks((REPO / name).read_text(encoding="utf-8")):
            words = block.lower()
            if DOCUMENT_CHORD in block and not ("new window" in words and "does nothing" in words):
                problems.append(f"{name} offers the chord without saying the new window does nothing: {block[:90]!r}")
    shortcuts = (REPO / "docs/shortcuts.md").read_text(encoding="utf-8").splitlines()
    if not any(line.startswith(SHORTCUT_ROW) for line in shortcuts):
        problems.append(f"docs/shortcuts.md has no {SHORTCUT_ROW} row")
    check("K7", problems)


# ---------------------------------------------------------------- the run


def window_checks(app: Path) -> None:
    """K1 to K6 and K8 in one window, closed however they end."""
    work = Path(tempfile.mkdtemp(prefix="ck-"))
    try:
        win = SideWindow(work, app, {}, fault=FAULT, keep=KEEP)
        try:
            until(lambda: win.screen("main-window"), "the window draws", 20)
            pane = win.pane_of(0)
            until(lambda: win.cwd(pane).endswith("/HIH"), "the first shell starts", 20)
            until(lambda: at_prompt(win), "the command input has the keys", 20)
            enter_problems: list[str] = []
            reader_checks(win, pane, enter_problems, "normal", "K1")
            reader_checks(win, pane, enter_problems, "alternate", "K2")
            check("K3", enter_problems)
            prompt_check(win, pane)
            time.sleep(1.0)
            palette_check(win)
            keys_page_check(win)
            editor_page_check(win)
        finally:
            win.close()
    except (Fail, KeyError, IndexError, TypeError, ValueError, OSError, subprocess.CalledProcessError) as error:
        for number in WINDOW_CHECKS:
            if number not in results:
                check(number, [f"stopped: {error!r}"])
    finally:
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)


def main() -> int:
    """Takes the gate lock, pins the binary, runs the checks and prints the verdict."""
    if FAULT and FAULT not in FAULTS:
        print(f"unknown fault {FAULT!r}; known: {', '.join(sorted(FAULTS))}", file=sys.stderr)
        return 2
    if os.environ.get("BOLTTY_GATE_LOCK_HELD") != "1":
        env = dict(os.environ, BOLTTY_GATE_LOCK_HELD="1")
        os.execvpe("flock", ["flock", GATE_LOCK, sys.executable, str(Path(__file__).resolve()), *ARGS], env)
    if not APP.exists():
        print(f"FAIL no window binary at {APP} (cargo build --release -j 8 -p boltty-gpui --features control-faults)")
        return 1
    pinned = Path(tempfile.mkdtemp(prefix="ck-pin-"))
    try:
        (app,) = pin_binaries([APP], pinned)
        window_checks(app)
    finally:
        shutil.rmtree(pinned, ignore_errors=True)
    docs_check()
    passed = all(results.get(number) for number in NAMES)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
