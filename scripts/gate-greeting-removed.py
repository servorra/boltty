#!/usr/bin/env python3
"""Greeting removal gate (Marc, 2026-12-02: the robot is gone everywhere, from Settings and everywhere else).

No robot greeting, no "Robot greeting" setting, no robot in anything a user reads, no `robot_paint` theme colour.
A user's old theme that still holds the retired colour keeps working and is told so (Y86 A). A config file that
still holds a setting Boltty itself retired keeps working, says nothing about it and loses it: Boltty keeps one list
of retired names (startup_animation, colors.robot_paint and any other retired key or colour token) and rewrites the
file once without those elements, every other byte unchanged; a name Boltty never knew (a typo) is still named and
stays (Marc, 2026-12-05, Y215 A, "fix it"). G6 and G6b expected the retired names in the notice before that decision;
their expected results changed with it, by Marc's decision, not to let a build pass.

Checks, expected results fixed before the build:
  G1  sweep       no file or path of the tree (tracked, or untracked and not ignored; *.diff scratch left out) holds
                  "robot", any case. Allowed: this file, and in crates/boltty-state/src/ lines whose only use of the
                  word is the retired colour name robot_paint, and the bundled third-party fonts
  G2  files       none of the 13 retired files exists
  G3  pictures    OCR (tesseract, the picture scaled 3x, --psm 11) of every docs/media/*.png finds neither the project's
                  old name nor "robot"; every picture README.md names exists
  G4  window      the new window's title bar, every Settings page scrolled through, the app menu, About and the
                  palette: no "robot" in any string of the control record or in OCR of what is drawn; General's rows
                  are exactly GENERAL_KEYS in that order; Animations reads "Motion in the window."; the colour rows
                  are exactly COLOR_TOKENS (18)
  G5  commands    `boltty-gui --print-defaults` holds neither retired name; `boltty --help` holds neither "robot"
                  nor "hello"; `boltty +hello` fails with "unknown argument: +hello"
  G6  old-config  config.xml with startup_animation on line 2, theme light on line 3 and a colors element on lines 4
                  to 7 (robot_paint #112233 on line 5, background #010203): window and session server start, nothing
                  says "using the default settings", the window is light with that background; 5 s after the first
                  frame neither the notice nor the error output holds "startup_animation" or "robot_paint"; the
                  file is byte for byte the original without its lines 2 and 5. A second window started on a copy of
                  that cleaned file leaves it untouched (same bytes and modification time) and names nothing.
  G6b old-values  a JSON config (indent 2, one member per line) with "startup_animation": false on its own line in
                  the middle: no notice names it and the file is the original without that line. A config.xml with
                  robot_paint "banana": no error, no notice names it, and the file loses lines 2 and 5. A JSON
                  config whose colors object ends with "robot_paint": "#112233": the file is the original with
                  ',\n    "robot_paint": "#112233"\n' replaced by '\n' (the member and the comma before it go).
  G6d mixed       config.xml with tab_styel (a typo) on line 2, startup_animation on line 3 and robot_paint on line
                  6: within 5 s the notice is exactly TYPO_NOTICE_XML (line 2, the typo's line before and after
                  the rewrite) and the error output holds it but no retired name; the file is the original without
                  lines 3 and 6, so tab_styel stays. The same in JSON (indent 2; "tab_styel", "startup_animation"
                  and a colors object starting with "robot_paint"): the notice is exactly TYPO_NOTICE_JSON and the
                  file is the original without the two retired members' lines.
  G6e locked      config.xml as G6, mode 0444: the window starts and draws, its process still runs 5 s later,
                  nothing names a retired name, and the file keeps its bytes and its mode 0444. The same file at
                  mode 0000: the window starts and draws, still runs 5 s later, and the file keeps its mode 0000 and
                  (read after its mode is set back) its bytes.
  G6c misspelt    colors.robot_pant is still the error "unknown color token: robot_pant"
  G7  old-theme   a user theme old.json (indent 2, its "ansi" list on one line) holding robot_paint (its last
                  colour), background #030201, chosen as
                  user:old: drawn, listed; 3 s after the first frame nothing names a retired name and old.json is
                  the file as written without the robot_paint member and the comma before it (a user's theme is
                  cleaned like a config, 2026-12-05; a bundled theme is never rewritten, and none holds
                  the colour: G8); "Save as new theme" writes a file without the colour
  G7b theme-limits the same theme without the colour draws with no notice; one with robot_pant is not used and its
                  file keeps its bytes (a theme that does not load is not touched); an old theme with robot_paint
                  that is present but not chosen draws no notice and is cleaned at start as G7's (every user theme
                  that loads, chosen or not, 2026-12-05)
  G8  configs     no assets/themes/*.json holds robot_paint; startup_animation appears in scripts/ only in this file
  G9  state       side-folds.json at today's place is honoured and written there; an existing first-meeting file
                  stays byte for byte; a fresh state folder never gets one
  G10 old-window  the old window on a fresh home, default config, cursor blink off: 0 frames in the 2 s that start
                  1 s after its first frame, and no first-meeting file
  G11 one-pane    scripts/check-one-pane.sh (BOLTTY_BIN) prints the one-pane PASS line with 2 or more colours;
                  gate-terminal-pane.sh runs it in place of the two retired checks; no script names them;
                  BOLTTY_GATE_FAULT=robot gate-m12-calm.sh says "FAIL: unknown M12 fault"
  G12 existing    only with --only G12 (long, and each takes the locks itself): the gates in EXISTING pass

Planted faults. The gate plants these itself in a copy of the tree: sweep-line and sweep-path (G1), file-back (G2),
old-picture (G3), gate-config-key (G8). These go to a boltty-gui built with control-faults:
  greeting-row-kept, paint-row-kept (G4; build the word with concat! so the sweep stays clean),
  old-colour-fails, retired-key-named (G6), retired-key-kept-in-file (G6b, G7, G7b: it acts on theme files too),
  typo-silenced, unknown-key-fails (G6d), file-reformatted (G6d, G7), any-colour-accepted (G6c),
  old-theme-rejected (G7), any-theme-colour-accepted (G7b),
  folds-moved, marker-written (G9).
G5 and G10 are proven by the build from before the change, which must fail them. G11 and G12 move existing gates.
Retired with Y215 A, since what they planted is now the expected behaviour: old-colour-silent (the retired names not
named), old-element-dropped (a save dropping the retired elements), old-theme-silent (the theme's retired colour
not named) and unused-theme-named (an unused theme's colour named): no notice names a theme's colour any more.

Usage: gate-greeting-removed.py [--app boltty-gui] [--old boltty] [--root DIR] [--only G1,G4] [--fault NAME] [--keep]
Without --only, G1 to G11 run. The window checks hold the gate lock (<TMPDIR>/boltty-gate.lock) while they run.
"""

from __future__ import annotations

import argparse
import fcntl
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from pathlib import Path
from typing import Any

from boltty_config_xml import mark_logo_shown

HERE = Path(__file__).resolve().parent
REPO = HERE.parent
for folder in (HERE, HERE / "side-tabs", HERE / "window-chrome"):
    sys.path.insert(0, str(folder))

WORD = b"robot"
SELF = "scripts/gate-greeting-removed.py"
STATE_SOURCES = "crates/boltty-state/src/"
# The project's old name, spelled from parts so this file does not carry it.
OLD_NAME = "clan" + "ky"
# Bundled third-party fonts are not ours to edit: the symbols font names some of its glyphs after robots.
THIRD_PARTY = "assets/fonts/"
RETIRED_COLOUR = b"robot_paint"
RETIRED_FILES = (
    "crates/boltty/examples/robot-frame.rs",
    "crates/boltty/src/hello.rs",
    "crates/boltty/src/robot.rs",
    "crates/boltty/src/robot_art.rs",
    "crates/boltty/src/robot_gate_clock.rs",
    "crates/boltty/src/robot_window.rs",
    "docs/media/robot.webp",
    "docs/robot.md",
    "docs/robot-window-gate.md",
    "scripts/check-robot-startup.py",
    "scripts/check-robot-startup.sh",
    "scripts/check-robot-window.py",
    "scripts/check-robot-window.sh",
)
# change_counts (the per-tab change counts row, after Group by project) came with the pane's changes, after this gate
# was written; it has nothing to do with the greeting, so it is listed as the window has it.
GENERAL_KEYS = [
    "tab_style", "side_tabs_side", "tools_panel_side", "side_panel_order", "tab_groups", "change_counts", "post_ai",
    "restore_layout", "new_window_panes", "animations", "notify_after_seconds", "columns", "rows",
]
ANIMATIONS_TEXT = "Motion in the window."
COLOR_TOKENS = {
    "sidebar", "background", "card", "muted", "foreground", "muted_foreground", "accent", "pressed", "border",
    "input", "ring", "primary", "primary_foreground", "sidebar_accent", "ok", "err", "agent", "primary_pressed",
}
RETIRED_WORDS = ("startup_animation", "robot_paint")
TYPO_NOTICE_XML = 'Unknown setting "tab_styel" (line 2) in the config file is ignored; remove it or check its spelling'
TYPO_NOTICE_JSON = 'Unknown setting "tab_styel" in the config file is ignored; remove it or check its spelling'
# Every fixture states the AI features choice itself, so the harness's add_ai_choice leaves the file as written.
STEADY_JSON = (
    '  "restore_layout": false,\n  "new_window_panes": 1,\n  "animations": false,\n  "cursor_blink": "off",\n'
    '  "post_ai": false\n'
)
OLD_BACKGROUND = (3, 2, 1)
EXISTING = (
    ["bash", "scripts/gate-docs.sh"],
    ["bash", "scripts/gate-settings.sh"],
    ["bash", "scripts/gate-floating.sh"],
    ["python3", "-B", "scripts/gate-c1-config.py"],
    ["python3", "-B", "scripts/config/gate_unknown_keys.py"],
    ["python3", "-B", "scripts/settings/gate_themes.py"],
    ["python3", "-B", "scripts/window-chrome/gate_about.py"],
    ["python3", "-B", "scripts/themes/check_contrast.py"],
    ["cargo", "test", "--offline", "-j", "8", "-p", "boltty-state", "themes"],
)
STATIC_FAULTS = {
    "sweep-line": "G1", "sweep-path": "G1", "file-back": "G2", "old-picture": "G3", "gate-config-key": "G8",
}
WINDOW_FAULTS = {
    "greeting-row-kept": "G4", "paint-row-kept": "G4", "old-colour-fails": "G6", "retired-key-named": "G6",
    "retired-key-kept-in-file": "G6b,G7,G7b", "typo-silenced": "G6d", "unknown-key-fails": "G6d",
    "file-reformatted": "G6d,G7",
    "any-colour-accepted": "G6c",
    "old-theme-rejected": "G7", "any-theme-colour-accepted": "G7b",
    "folds-moved": "G9", "marker-written": "G9",
}
NAMES = {
    "G1": "sweep", "G2": "files", "G3": "pictures", "G4": "window", "G5": "commands", "G6": "old-config",
    "G6b": "old-values", "G6c": "misspelt", "G6d": "mixed", "G6e": "locked", "G7": "old-theme", "G7b": "theme-limits", "G8": "configs",
    "G9": "state", "G10": "old-window", "G11": "one-pane", "G12": "existing",
}
LOCKED = {"G4", "G6", "G6b", "G6c", "G6d", "G6e", "G7", "G7b", "G9", "G10"}


class Run:
    """The command line of one run, with the binaries pinned once."""

    def __init__(self, args: argparse.Namespace) -> None:
        self.app: Path = args.app.resolve()
        self.old: Path = args.old.resolve()
        self.root: Path = args.root.resolve()
        self.fault: str | None = args.fault
        self.keep: bool = args.keep


class Problems(list):
    """A check's problems, so one run reports all of them."""

    def that(self, condition: Any, why: str) -> bool:
        if not condition:
            self.append(why)
        return bool(condition)

    def equal(self, label: str, got: Any, want: Any) -> bool:
        return self.that(got == want, f"{label}: got {got!r}, want {want!r}")


def wait(test: Callable[[], Any], seconds: float) -> Any:
    """`test()`'s first true value within `seconds`, else its last value."""
    end = time.monotonic() + seconds
    while True:
        value = test()
        if value or time.monotonic() >= end:
            return value
        time.sleep(0.1)


# ---------------------------------------------------------------- the tree


def tree_files(root: Path) -> list[str]:
    """The tree's files: git's tracked and untracked, not ignored ones; every file where `root` is no checkout."""
    if (root / ".git").exists():
        listed = subprocess.run(
            ["git", "--no-optional-locks", "ls-files", "-z", "--cached", "--others", "--exclude-standard"],
            cwd=root, check=True, capture_output=True,
        ).stdout.decode().split("\0")
    else:
        listed = [str(path.relative_to(root)) for path in root.rglob("*") if path.is_file()]
    return sorted(name for name in set(listed) if name and not name.endswith(".diff") and (root / name).is_file())


def sweep(root: Path, problems: Problems) -> None:
    paths = [name for name in tree_files(root) if "robot" in name.lower()]
    problems.that(not paths, f"{len(paths)} paths hold the word: {paths[:5]}")
    hits = []
    for name in tree_files(root):
        if name == SELF or (name.startswith(THIRD_PARTY) and name.endswith((".ttf", ".otf"))):
            continue
        for number, line in enumerate((root / name).read_bytes().lower().split(b"\n"), 1):
            if name.startswith(STATE_SOURCES):
                line = line.replace(RETIRED_COLOUR, b"")
            if WORD in line:
                hits.append(f"{name}:{number}")
    problems.that(not hits, f"{len(hits)} lines hold the word: {hits[:8]}")


def retired_files(root: Path, problems: Problems) -> None:
    there = [name for name in RETIRED_FILES if (root / name).exists()]
    problems.that(not there, f"{len(there)} of {len(RETIRED_FILES)} retired files exist: {there[:4]}")


def ocr(image: Any) -> str:
    """The text tesseract reads in a PIL image scaled 3x, lower case."""
    import io

    from PIL import Image

    grey = image.convert("L")
    grey = grey.resize((grey.width * 3, grey.height * 3), Image.LANCZOS)
    data = io.BytesIO()
    grey.save(data, "PNG")
    done = subprocess.run(
        ["tesseract", "-", "-", "--psm", "11"], input=data.getvalue(), capture_output=True, check=True,
    )
    return done.stdout.decode(errors="replace").lower()


def pictures(root: Path, problems: Problems) -> None:
    from PIL import Image

    for path in sorted((root / "docs/media").glob("*.png")):
        text = ocr(Image.open(path))
        found = {word: text.count(word) for word in (OLD_NAME, "robot") if word in text}
        problems.that(not found, f"{path.name} shows {found}")
    readme = (root / "README.md").read_text(encoding="utf-8")
    for name in re.findall(r"(?:\]\(|src=\")(docs/media/[^)\"\s]+)", readme):
        problems.that((root / name).exists(), f"README.md names {name}, which does not exist")


def configs(root: Path, problems: Problems) -> None:
    themes = sorted((root / "assets/themes").glob("*.json"))
    problems.that(themes, "no built-in theme found")
    old = [p.name for p in themes if "robot_paint" in p.read_text(encoding="utf-8")]
    problems.that(not old, f"{len(old)} built-in themes hold robot_paint")
    keyed = [
        name for name in tree_files(root)
        if name.startswith("scripts/") and name != SELF and b"startup_animation" in (root / name).read_bytes()
    ]
    problems.that(not keyed, f"{len(keyed)} scripts still set startup_animation: {keyed[:4]}")


def plant(root: Path, fault: str, work: Path) -> Path:
    """A copy of the tree with the one thing `fault` names planted in it."""
    copy = work / "tree"
    for name in tree_files(root):
        (copy / name).parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(root / name, copy / name)
    if fault == "sweep-line":
        with (copy / "docs/settings.md").open("a", encoding="utf-8") as doc:
            doc.write("\nThe Robot waves.\n")
    elif fault == "sweep-path":
        (copy / "docs/robot-notes.md").write_text("notes\n", encoding="utf-8")
    elif fault == "file-back":
        (copy / "docs/robot.md").write_text("back\n", encoding="utf-8")
    elif fault == "old-picture":
        from PIL import Image, ImageDraw, ImageFont

        image = Image.new("RGB", (400, 100), "white")
        ImageDraw.Draw(image).text((20, 30), f"{OLD_NAME.capitalize()} terminal", fill="black", font=ImageFont.load_default(28))
        (copy / "docs/media").mkdir(parents=True, exist_ok=True)
        image.save(copy / "docs/media/planted.png")
    else:
        (copy / "scripts/planted_gate.py").write_text('CONFIG = {"startup_animation": False}\n', encoding="utf-8")
    return copy


# ---------------------------------------------------------------- the window


@contextmanager
def window(
    run: Run, setup: Callable[[Path], Path], extra_env: dict[str, str] | None = None, as_written: bool = False
) -> Iterator[Any]:
    """A fresh window whose settings file `setup(work)` writes, its first frame drawn. With as_written the harness
    does not touch the file (it states the AI features choice itself)."""
    from side_window import SideWindow

    work = Path(tempfile.mkdtemp(prefix="boltty-greet-"))
    try:
        win = SideWindow(
            work, run.app, {}, fault=run.fault, keep=run.keep, config_file=setup, ask_ai=as_written,
            extra_env={"SHELL": "/bin/bash", **(extra_env or {})},
        )
        try:
            if not wait(lambda: win.screen("main-window"), 20):
                raise RuntimeError("the window does not draw")
            time.sleep(1.0)
            yield win
        finally:
            win.close()
    finally:
        if not run.keep:
            shutil.rmtree(work, ignore_errors=True)


def json_config(values: dict[str, Any]) -> Callable[[Path], Path]:
    steady = {"restore_layout": False, "new_window_panes": 1, "animations": False, "cursor_blink": "off"}

    def write(work: Path) -> Path:
        path = work / "config.json"
        path.write_text(json.dumps({**steady, **values}), encoding="utf-8")
        return path

    return write


def old_config(colours: dict[str, str], typo: bool = False, mode: int | None = None) -> Callable[[Path], Path]:
    """config.xml as a user of the earlier version wrote it, with the line numbers the module docstring gives, and a
    prompt that shows only when the session server read command_input classic. With typo, line 2 is tab_styel and
    the rest moves down one line; with mode, the file gets that mode once written."""

    def write(work: Path) -> Path:
        with (work / "home/.bashrc").open("a", encoding="utf-8") as rc:
            rc.write("PS1='g6> '\n")
        lines = [
            '<boltty version="1">',
            *(["  <tab_styel>vertical</tab_styel>"] if typo else []),
            "  <startup_animation>false</startup_animation>",
            "  <theme>light</theme>",
            "  <colors>",
            *[f"    <{token}>{value}</{token}>" for token, value in colours.items()],
            "  </colors>",
            "  <command_input>classic</command_input>",
            "  <restore_layout>false</restore_layout>",
            "  <new_window_panes>1</new_window_panes>",
            "  <animations>false</animations>",
            "  <cursor_blink>off</cursor_blink>",
            "  <post_ai>false</post_ai>",
            "</boltty>",
        ]
        path = work / "config.xml"
        path.write_text("\n".join(lines) + "\n", encoding="utf-8")
        if mode is not None:
            path.chmod(mode)
        return path

    return write


def json_text(text: str) -> Callable[[Path], Path]:
    """A JSON config file holding exactly `text`."""

    def write(work: Path) -> Path:
        path = work / "config.json"
        path.write_text(text, encoding="utf-8")
        return path

    return write


def copied_config(data: bytes) -> Callable[[Path], Path]:
    """config.xml holding exactly `data`, with G6's prompt."""

    def write(work: Path) -> Path:
        with (work / "home/.bashrc").open("a", encoding="utf-8") as rc:
            rc.write("PS1='g6> '\n")
        path = work / "config.xml"
        path.write_bytes(data)
        return path

    return write


def config_text(setup: Callable[[Path], Path]) -> str:
    """The text a setup writes, made in a scratch folder (the setups also append to home/.bashrc)."""
    scratch = Path(tempfile.mkdtemp(prefix="boltty-greet-text-"))
    try:
        (scratch / "home").mkdir()
        path = setup(scratch)
        path.chmod(0o644)
        return path.read_text(encoding="utf-8")
    finally:
        shutil.rmtree(scratch, ignore_errors=True)


def without_lines(text: str, numbers: set[int]) -> str:
    """`text` without its lines `numbers` (counted from 1), every other byte kept."""
    return "".join(line for i, line in enumerate(text.splitlines(keepends=True), 1) if i not in numbers)


def names_retired(text: str) -> list[str]:
    return [word for word in RETIRED_WORDS if word in text]


def theme_text(theme: dict) -> str:
    """A theme file as a user may keep it: indent 2, but its "ansi" list on one line, a form serde's pretty printer
    never writes, so a rewrite of the whole file shows in its bytes (file-reformatted)."""
    text = json.dumps(theme, indent=2) + "\n"
    if "ansi" in theme:
        text = re.sub(r'"ansi": \[\n[^\]]*\]', '"ansi": ' + json.dumps(theme["ansi"]), text, count=1)
    return text


def theme_setup(themes: dict[str, dict], chosen: str | None) -> Callable[[Path], Path]:
    def write(work: Path) -> Path:
        folder = work / "config/boltty/themes"
        folder.mkdir(parents=True, exist_ok=True)
        for slug, theme in themes.items():
            (folder / f"{slug}.json").write_text(theme_text(theme), encoding="utf-8")
        values: dict[str, Any] = {"theme": "dark"}
        if chosen:
            values["theme_dark"] = chosen
        return json_config(values)(work)

    return write


def user_theme(name: str, extra: dict[str, str]) -> dict:
    """The built-in Graphite dark as Boltty saves it, without the retired colour, renamed, with background #030201
    and the colour entries of `extra` added."""
    theme = json.loads((REPO / "assets/themes/graphite-dark.json").read_text(encoding="utf-8"))
    theme["name"] = name
    theme["colors"].pop("robot_paint", None)
    theme["colors"].update({"background": "#030201", **extra})
    return theme


def landmark_text(win: Any, name: str) -> str:
    return str((win.landmark_lines(name).get(0) or {}).get("text") or "")


def shot(win: Any) -> Any:
    from PIL import Image

    return Image.fromarray(win.shot("greet")[..., :3].astype("uint8"))


def pixel_near(win: Any, x: int, y: int, want: tuple[int, int, int]) -> tuple[bool, tuple]:
    got = tuple(int(v) for v in win.shot("pixel")[y, x][:3])
    return max(abs(a - b) for a, b in zip(got, want)) <= 3, got


def background_is(win: Any, want: tuple[int, int, int]) -> tuple[bool, tuple]:
    x, y, w, h = win.landmark_box("pane")
    return pixel_near(win, x + w - 30, y + h - 30, want)


def controls(win: Any) -> list[dict]:
    """The controls of the latest line of every screen."""
    latest = {}
    for line in win.records():
        if line.get("record") == "screen":
            latest[line.get("screen")] = line
    return [c for line in latest.values() for c in line.get("controls", [])]


def settings_line(win: Any) -> dict:
    return win.screen("settings") or {}


def open_settings(win: Any) -> None:
    win.x("windowfocus", "--sync", win.wid)
    win.key("ctrl+comma")
    if not wait(lambda: settings_line(win).get("controls"), 5):
        raise RuntimeError("Ctrl+, does not open Settings")
    time.sleep(0.6)


def pages(win: Any) -> list[str]:
    return [c["label"] for c in settings_line(win).get("controls", []) if c.get("group") == "settings-pages"]


def show_page(win: Any, page: str) -> None:
    if settings_line(win).get("page") == page:
        return
    item = next(
        c for c in settings_line(win)["controls"]
        if c.get("group") == "settings-pages" and c.get("label") == page
    )
    win.click_box(item["box"])
    if not wait(lambda: settings_line(win).get("page") == page, 3):
        raise RuntimeError(f"the {page} page does not open")
    time.sleep(0.5)


def scroll(win: Any, notches: int, down: bool) -> bool:
    """Turns the wheel over Settings; whether the page moved."""
    before = (settings_line(win).get("scroll") or {}).get("top")
    x, y, w, h = win.landmark_box("settings-panel")
    win.wheel(x + w * 2 // 3, y + h // 2, notches, down=down)
    time.sleep(0.25)
    return (settings_line(win).get("scroll") or {}).get("top") != before


def page_steps(win: Any) -> Iterator[None]:
    """Each screenful of the open page, from its top to its end."""
    for _ in range(100):
        if not scroll(win, 5, down=False):
            break
    yield
    for _ in range(200):
        if not scroll(win, 3, down=True):
            break
        yield


def find_control(win: Any, test: Callable[[dict], bool], what: str) -> dict:
    """The first control passing `test` that is in view, on any page, the open one first."""
    first = settings_line(win).get("page")
    for page in [first] + [p for p in pages(win) if p != first]:
        show_page(win, page)
        for _ in page_steps(win):
            found = next(
                (c for c in settings_line(win).get("controls", []) if test(c) and c.get("visible", True)), None
            )
            if found:
                return found
    raise RuntimeError(f"Settings has no {what}")


def drawn_rows(win: Any, mark: int, name: str) -> dict[int, dict]:
    """{place: line} of the landmark `name` drawn since record `mark`."""
    found = {}
    for line in win.records()[mark:]:
        if line.get("record") == "landmark" and line.get("name") == name and any(line.get("box") or []):
            found[line.get("index", 0)] = line
    return found


def strings(value: Any) -> Iterator[str]:
    if isinstance(value, str):
        yield value
    elif isinstance(value, dict):
        for item in value.values():
            yield from strings(item)
    elif isinstance(value, list):
        for item in value:
            yield from strings(item)


def g4(run: Run, problems: Problems) -> None:
    seen: dict[str, bool] = {}

    def look(win: Any, where: str) -> None:
        if "robot" in ocr(shot(win)):
            seen[where] = True

    with window(run, json_config({"theme": "dark"})) as win:
        look(win, "the main window")
        open_settings(win)
        names = pages(win)
        problems.that({"General", "Appearance"} <= set(names), f"Settings pages: {names}")
        show_page(win, "Appearance")
        mark = len(win.records())
        show_page(win, "General")
        for _ in page_steps(win):
            pass
        rows = drawn_rows(win, mark, "settings-row")
        keys = [rows[place].get("key") for place in sorted(rows)]
        problems.equal("General's rows", keys, GENERAL_KEYS)
        place = next((p for p, line in rows.items() if line.get("key") == "animations"), None)
        text = drawn_rows(win, mark, "settings-row-description").get(place, {}).get("text")
        problems.equal("Animations reads", text, ANIMATIONS_TEXT)
        colours: set[str] = set()
        for page in names:
            show_page(win, page)
            for _ in page_steps(win):
                colours |= {
                    str(c.get("group"))[len("color:"):] for c in settings_line(win).get("controls", [])
                    if str(c.get("group")).startswith("color:")
                }
                look(win, f"Settings, {page}")
        problems.that(
            colours == COLOR_TOKENS,
            f"{len(colours)} colour rows; extra {sorted(colours - COLOR_TOKENS)}, "
            f"missing {sorted(COLOR_TOKENS - colours)}",
        )
        win.key("Escape")
        time.sleep(0.8)
        button = next((c for c in controls(win) if c.get("label") == "Boltty menu"), None)
        if problems.that(button, "no app menu button"):
            win.click_box(button["box"])
            time.sleep(1.0)
            look(win, "the app menu")
            about = next((c for c in controls(win) if c.get("label") == "About Boltty"), None)
            if problems.that(about, "the app menu has no About Boltty"):
                win.click_box(about["box"])
                time.sleep(1.0)
                problems.that(any(win.landmark_box("about") or []), "About does not open")
                look(win, "About")
                win.key("Escape")
                time.sleep(0.8)
        win.key("ctrl+shift+p")
        time.sleep(1.0)
        problems.that((win.screen("palette") or {}).get("controls"), "the palette does not open")
        look(win, "the palette")
        win.key("Escape")
        held = sorted({s for record in win.records() for s in strings(record) if "robot" in s.lower()})
        problems.that(not held, f"{len(held)} recorded strings hold the word: {held[:3]}")
    problems.that(not seen, f"OCR reads the word in: {sorted(seen)}")


def g5(run: Run, problems: Problems) -> None:
    work = Path(tempfile.mkdtemp(prefix="boltty-greet-"))
    mark_logo_shown(str(work))
    env = {"PATH": os.environ["PATH"], "HOME": str(work), "XDG_CONFIG_HOME": str(work), "XDG_STATE_HOME": str(work),
           "XDG_RUNTIME_DIR": str(work)}

    def say(*argv: object) -> tuple[int | None, str]:
        try:
            done = subprocess.run(
                [str(a) for a in argv], env=env, cwd=work, capture_output=True, text=True, timeout=10, check=False
            )
        except subprocess.TimeoutExpired:
            return None, ""
        return done.returncode, done.stdout + done.stderr

    try:
        code, text = say(run.app, "--print-defaults")
        problems.that(code == 0 and "columns" in text, f"--print-defaults exits {code}")
        for name in ("startup_animation", "robot_paint"):
            problems.that(name not in text, f"--print-defaults holds {name}")
        code, text = say(run.old, "--help")
        problems.that(code == 0 and "boltty" in text, f"boltty --help exits {code}")
        found = [word for word in ("robot", "hello") if word in text.lower()]
        problems.that(not found, f"boltty --help holds {found}")
        code, text = say(run.old, "+hello")
        problems.that(code not in (0, None), f"boltty +hello exits {code}")
        problems.that("unknown argument: +hello" in text, f"boltty +hello says {text.strip()[-120:]!r}")
    finally:
        shutil.rmtree(work, ignore_errors=True)


def started_well(win: Any, problems: Problems) -> None:
    problems.that("using the default settings" not in win.errors(), "the config falls back to the defaults")
    problems.that(
        wait(lambda: any(l.startswith("g6>") for l in win.pane_text(win.pane_of(0)).splitlines()), 10),
        "the session server did not read command_input classic",
    )


def quiet_about_retired(win: Any, problems: Problems, label: str) -> None:
    """5 s after the first frame (the window helper waited 1 s already), nothing names a retired name."""
    time.sleep(4.0)
    problems.equal(f"{label}: retired names in the notice", names_retired(landmark_text(win, "notice")), [])
    problems.equal(f"{label}: retired names in the error output", names_retired(win.errors()), [])


def g6(run: Run, problems: Problems) -> None:
    colours = {"robot_paint": "#112233", "background": "#010203"}
    want = without_lines(config_text(old_config(colours)), {2, 5})
    with window(run, old_config(colours)) as win:
        path = Path(win.config_path)
        started_well(win, problems)
        quiet_about_retired(win, problems, "first start")
        ok, got = background_is(win, (1, 2, 3))
        problems.that(ok, f"the pane background is {got}, want (1, 2, 3)")
        red, green, blue = (int(v) for v in win.shot("bar")[4, win.pw // 2][:3])
        luma = 0.299 * red + 0.587 * green + 0.114 * blue
        problems.that(luma > 160, f"the title bar is not light (luma {luma:.0f})")
        cleaned = path.read_bytes()
        problems.equal("the file after the first start", cleaned.decode("utf-8", "replace"), want)
    with window(run, copied_config(cleaned)) as second:
        path = Path(second.config_path)
        before = path.read_bytes(), path.stat().st_mtime_ns
        quiet_about_retired(second, problems, "second start")
        problems.that((path.read_bytes(), path.stat().st_mtime_ns) == before, "a second start rewrote a clean file")


def g6b(run: Run, problems: Problems) -> None:
    middle = '{\n  "theme": "light",\n  "startup_animation": false,\n  "command_input": "classic",\n' + STEADY_JSON
    middle += "}\n"
    with window(run, json_text(middle)) as win:
        quiet_about_retired(win, problems, "JSON")
        problems.that("using the default settings" not in win.errors(), "JSON: falls back to the defaults")
        problems.equal("JSON: the file", Path(win.config_path).read_text(encoding="utf-8"), without_lines(middle, {3}))
    banana = {"robot_paint": "banana", "background": "#010203"}
    want = without_lines(config_text(old_config(banana)), {2, 5})
    with window(run, old_config(banana)) as win:
        started_well(win, problems)
        quiet_about_retired(win, problems, "banana")
        problems.equal("banana: the file", Path(win.config_path).read_text(encoding="utf-8"), want)
    last = '{\n  "theme": "dark",\n  "colors": {\n    "background": "#010203",\n    "robot_paint": "#112233"\n  },\n'
    last += STEADY_JSON + "}\n"
    with window(run, json_text(last)) as win:
        quiet_about_retired(win, problems, "JSON, last member")
        want = last.replace(',\n    "robot_paint": "#112233"\n', "\n")
        problems.equal("JSON, last member: the file", Path(win.config_path).read_text(encoding="utf-8"), want)


def g6d(run: Run, problems: Problems) -> None:
    colours = {"robot_paint": "#112233", "background": "#010203"}
    want = without_lines(config_text(old_config(colours, typo=True)), {3, 6})
    with window(run, old_config(colours, typo=True)) as win:
        started_well(win, problems)
        wait(lambda: landmark_text(win, "notice") == TYPO_NOTICE_XML, 5)
        problems.equal("XML: the notice", landmark_text(win, "notice"), TYPO_NOTICE_XML)
        problems.that(f"boltty: {TYPO_NOTICE_XML}" in win.errors(), f"XML: error output {win.errors().strip()[-200:]!r}")
        problems.equal("XML: retired names in the error output", names_retired(win.errors()), [])
        problems.equal("XML: the file", Path(win.config_path).read_text(encoding="utf-8"), want)
    text = '{\n  "tab_styel": "vertical",\n  "startup_animation": false,\n  "colors": {\n'
    text += '    "robot_paint": "#112233",\n    "background": "#010203"\n  },\n' + STEADY_JSON + "}\n"
    with window(run, json_text(text)) as win:
        wait(lambda: landmark_text(win, "notice") == TYPO_NOTICE_JSON, 5)
        problems.equal("JSON: the notice", landmark_text(win, "notice"), TYPO_NOTICE_JSON)
        problems.equal("JSON: retired names in the error output", names_retired(win.errors()), [])
        problems.equal("JSON: the file", Path(win.config_path).read_text(encoding="utf-8"), without_lines(text, {3, 5}))


def g6e(run: Run, problems: Problems) -> None:
    colours = {"robot_paint": "#112233", "background": "#010203"}
    original = config_text(old_config(colours))
    for mode in (0o444, 0o000):
        label = f"mode {mode:04o}"
        with window(run, old_config(colours, mode=mode), as_written=True) as win:
            path = Path(win.config_path)
            time.sleep(4.0)
            problems.that(win.process.poll() is None, f"{label}: the window exited")
            if mode:
                problems.equal(f"{label}: retired names in the notice", names_retired(landmark_text(win, "notice")), [])
            problems.equal(f"{label}: the file's mode", oct(path.stat().st_mode & 0o777), oct(mode))
            path.chmod(0o644)
            problems.equal(f"{label}: the file", path.read_text(encoding="utf-8"), original)


def g6c(run: Run, problems: Problems) -> None:
    with window(run, old_config({"robot_pant": "#112233"})) as win:
        problems.that(
            wait(lambda: "unknown color token: robot_pant" in win.errors(), 5),
            f"error output: {win.errors().strip()[-200:]!r}",
        )


def theme_listed(win: Any, name: str) -> bool:
    open_settings(win)
    show_page(win, "Appearance")
    for _ in page_steps(win):
        for control in settings_line(win).get("controls", []):
            if control.get("group") == "theme-dark" and control.get("label") == name:
                return True
    return False


def theme_cleaned() -> str:
    """old.json as theme_setup writes it for G7, without its last colour robot_paint and the comma before it."""
    text = theme_text(user_theme("Gate Old", {"robot_paint": "#e0956b"}))
    member = ',\n    "robot_paint": "#e0956b"\n'
    if member not in text:
        raise RuntimeError("the G7 theme does not end its colours with robot_paint")
    return text.replace(member, "\n")


def g7(run: Run, problems: Problems) -> None:
    cleaned = theme_cleaned()
    themes = {"old": user_theme("Gate Old", {"robot_paint": "#e0956b"})}
    with window(run, theme_setup(themes, "user:old")) as win:
        ok, got = background_is(win, OLD_BACKGROUND)
        problems.that(ok, f"the pane background is {got}, want {OLD_BACKGROUND}")
        time.sleep(3.0)
        problems.equal("retired names in the notice", names_retired(landmark_text(win, "notice")), [])
        problems.equal("retired names in the error output", names_retired(win.errors()), [])
        path = win.work / "config/boltty/themes/old.json"
        problems.equal("the theme file", path.read_text(encoding="utf-8"), cleaned)
        if not problems.that(theme_listed(win, "Gate Old"), "Settings does not list the old theme"):
            return
        button = find_control(win, lambda c: c.get("label") == "Save as new theme", "'Save as new theme'")
        win.click_box(button["box"])
        for label, text in (("Name", "Gate Resaved"), ("File name", "resaved")):
            field = find_control(win, lambda c, l=label: c.get("kind") == "field" and c.get("label") == l, label)
            win.click_box(field["box"])
            win.key("ctrl+a")
            win.type(text)
        apply = find_control(win, lambda c: c.get("kind") == "button" and c.get("label") == "Apply", "Apply")
        win.click_box(apply["box"])
        saved = win.work / "config/boltty/themes/resaved.json"
        if problems.that(wait(saved.exists, 5), "no resaved.json"):
            text = saved.read_text(encoding="utf-8")
            problems.that("robot_paint" not in text, "the saved theme still holds robot_paint")
            problems.equal("saved background", json.loads(text)["colors"].get("background"), "#030201")


def g7b(run: Run, problems: Problems) -> None:
    with window(run, theme_setup({"old": user_theme("Gate New", {})}, "user:old")) as win:
        ok, got = background_is(win, OLD_BACKGROUND)
        problems.that(ok, f"new format: the pane background is {got}")
        time.sleep(2)
        said = landmark_text(win, "notice") + win.errors()
        problems.that("Unknown" not in said, f"new format: {said.strip()[-200:]!r}")
    pant = user_theme("Gate Pant", {"robot_pant": "#e0956b"})
    with window(run, theme_setup({"old": pant}, "user:old")) as win:
        ok, _ = background_is(win, OLD_BACKGROUND)
        problems.that(not ok, "a theme with robot_pant is drawn")
        problems.that(not theme_listed(win, "Gate Pant"), "a theme with robot_pant is listed")
        text = (win.work / "config/boltty/themes/old.json").read_text(encoding="utf-8")
        problems.equal("robot_pant: the theme file", text, theme_text(pant))
    unused = {"old": user_theme("Gate Old", {"robot_paint": "#e0956b"})}
    with window(run, theme_setup(unused, None)) as win:
        time.sleep(3)
        said = landmark_text(win, "notice") + win.errors()
        problems.that("Unknown" not in said and not names_retired(said), f"unused theme: {said.strip()[-200:]!r}")
        text = (win.work / "config/boltty/themes/old.json").read_text(encoding="utf-8")
        problems.equal("unused theme: the file", text, theme_cleaned())


def g9(run: Run, problems: Problems) -> None:
    marker = b"gate marker 7\n"
    side = {"theme": "dark", "tab_style": "vertical", "tab_groups": "project", "tools_panel": "off",
            "command_input": "classic"}

    def seeded(work: Path) -> Path:
        state = work / "state/boltty"
        state.mkdir(parents=True, exist_ok=True)
        folds = {str(work / "home/alpha"): False, str(work / "home/beta"): True}
        (state / "side-folds.json").write_text(json.dumps(folds), encoding="utf-8")
        (state / "first-meeting").write_bytes(marker)
        return json_config(side)(work)

    def header(win: Any, project: str) -> dict | None:
        return next(
            (line for line in win.landmark_lines("side-tab-group").values()
             if line.get("project") == project and any(line.get("box") or [])),
            None,
        )

    def folded(win: Any, project: str) -> Any:
        return (header(win, project) or {}).get("folded")

    def open_projects(win: Any) -> None:
        win.send(0, "cd ~/alpha\n")
        wait(lambda: win.cwd(win.pane_of(0)).endswith("/alpha"), 10)
        index = win.new_tab()
        win.send(index, "cd ~/beta\n")
        wait(lambda: header(win, "alpha") and header(win, "beta"), 10)
        time.sleep(1.0)

    with window(run, seeded) as win:
        open_projects(win)
        problems.equal("alpha folded", folded(win, "alpha"), True)
        problems.equal("beta folded", folded(win, "beta"), False)
        path = win.work / "state/boltty/side-folds.json"
        if header(win, "alpha"):
            win.click_box(header(win, "alpha")["box"])
        key = str(win.work / "home/alpha")
        problems.that(
            wait(lambda: json.loads(path.read_text(encoding="utf-8")).get(key) is True, 3),
            "unfolding alpha is not written to side-folds.json",
        )
        problems.equal("first-meeting", (win.work / "state/boltty/first-meeting").read_bytes(), marker)
    with window(run, json_config(side)) as win:
        open_projects(win)
        time.sleep(2)
        problems.that(not (win.work / "state/boltty/first-meeting").exists(), "a fresh state got first-meeting")


def g10(run: Run, problems: Problems) -> None:
    import boltty_config_xml
    from boltty_gate_app import isolated_env
    from chrome_harness import render_env, start_xvfb

    work = Path(tempfile.mkdtemp(prefix="boltty-greet-"))
    env = isolated_env()
    env.pop("BOLTTY_FRAME_TRACE", None)
    for name in ("home", "config", "state", "runtime", "data", "cache"):
        (work / name).mkdir(mode=0o700)
    mark_logo_shown(str(work / "state"))
    env.update(
        HOME=str(work / "home"), XDG_CONFIG_HOME=str(work / "config"), XDG_STATE_HOME=str(work / "state"),
        XDG_RUNTIME_DIR=str(work / "runtime"), XDG_DATA_HOME=str(work / "data"),
        XDG_CACHE_HOME=str(work / "cache"), SHELL="/bin/sh", WINIT_UNIX_BACKEND="x11",
    )
    render_env(env)
    settings = {"restore_layout": False, "cursor_blink": "off", "osc52_write": False, "osc52_read": False}
    (work / "config/boltty").mkdir()
    boltty_config_xml.write(work / "config/boltty/config.xml", settings)
    boltty_config_xml.write(work / "config.xml", settings)
    trace = work / "frames.csv"
    processes: list[subprocess.Popen] = []

    def frames() -> int:
        if not trace.exists():
            return 0
        return sum(line.startswith("frame,") for line in trace.read_text().splitlines())

    def launch(argv: list[object], child: dict[str, str], log: str) -> subprocess.Popen:
        with (work / log).open("wb") as errors:
            process = subprocess.Popen(
                [str(a) for a in argv], env=child, cwd=work, stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL, stderr=errors,
            )
        processes.append(process)
        return process

    try:
        xvfb, env["DISPLAY"] = start_xvfb("1600x1000x24")
        processes.append(xvfb)
        socket = work / "s.sock"
        launch([run.old, "--server", "--socket", socket, "--config", work / "config.xml"], env, "server.log")
        if not problems.that(wait(socket.exists, 15), "the server does not start"):
            return
        old = launch(
            [run.old, "--socket", socket, "--config", work / "config.xml"],
            dict(env, BOLTTY_FRAME_TRACE=str(trace)), "window.log",
        )
        if not problems.that(wait(lambda: frames() > 0, 15), "no first frame in 15 s"):
            return
        time.sleep(1.0)
        before = frames()
        time.sleep(2.0)
        problems.equal("frames in the 2 quiet seconds", frames() - before, 0)
        problems.that(old.poll() is None, "the window ended")
        problems.that(not (work / "state/boltty/first-meeting").exists(), "the old window wrote first-meeting")
    finally:
        for process in reversed(processes):
            process.terminate()
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
        if not run.keep:
            shutil.rmtree(work, ignore_errors=True)


@contextmanager
def gate_lock() -> Iterator[None]:
    """The window-gate lock, unless the caller holds it. Held only around this gate's own windows, so that the gates
    G11 and G12 start can take it themselves."""
    if os.environ.get("BOLTTY_GATE_LOCK_HELD") == "1":
        yield
        return
    temp = os.environ.get("BOLTTY_GATE_TMP") or os.environ.get("TMPDIR") or "/tmp"
    path = os.environ.get("BOLTTY_GATE_LOCK") or f"{temp}/boltty-gate.lock"
    with open(path, "a", encoding="utf-8") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        yield


def g11(run: Run, problems: Problems) -> None:
    script = REPO / "scripts/check-one-pane.sh"
    terminal = (REPO / "scripts/gate-terminal-pane.sh").read_text(encoding="utf-8")
    problems.that("check-one-pane" in terminal, "gate-terminal-pane.sh does not run check-one-pane")
    named = [
        name for name in tree_files(REPO)
        if name.startswith("scripts/") and name != SELF
        and re.search(rb"check-robot|robot::tests|BOLTTY_ROBOT_", (REPO / name).read_bytes())
    ]
    problems.that(not named, f"scripts still name the retired checks: {named[:4]}")
    calm = subprocess.run(
        ["bash", "scripts/gate-m12-calm.sh"], cwd=REPO, env=dict(os.environ, BOLTTY_GATE_FAULT="robot"),
        capture_output=True, text=True, timeout=60, check=False,
    ) if not named else None
    if calm:
        problems.that("FAIL: unknown M12 fault" in calm.stdout + calm.stderr, "gate-m12-calm.sh takes fault robot")
    if not problems.that(script.exists(), "scripts/check-one-pane.sh is missing"):
        return
    env = dict(os.environ, BOLTTY_BIN=str(run.app))
    for name in ("DISPLAY", "WAYLAND_DISPLAY", "DBUS_SESSION_BUS_ADDRESS"):
        env.pop(name, None)
    with gate_lock():
        done = subprocess.run(
            ["bash", str(script)], cwd=REPO, env=env, capture_output=True, text=True, timeout=600, check=False
        )
    last = (done.stdout.strip().splitlines() or [done.stderr.strip()[-200:]])[-1]
    match = re.match(
        r"PASS: one-pane window: first frame \d+ ms, 0 idle frames, key x reached the pane and was drawn, "
        r"(\d+) colours on screen", last,
    )
    problems.that(done.returncode == 0 and match and int(match.group(1)) >= 2, f"check-one-pane ends: {last!r}")


def g12(run: Run, problems: Problems) -> None:
    env = dict(os.environ, BOLTTY_BIN=str(run.app), BOLTTY_GPUI_BIN=str(run.app))
    for command in EXISTING:
        done = subprocess.run(command, cwd=REPO, env=env, capture_output=True, text=True, check=False)
        last = (done.stdout.strip().splitlines() or done.stderr.strip().splitlines() or [""])[-1]
        print(f"  {command[-1]}: exit {done.returncode}: {last[:200]}", flush=True)
        problems.that(done.returncode == 0, f"{command[-1]} exits {done.returncode}")


CHECKS: dict[str, Callable[[Run, Problems], None]] = {
    "G1": lambda run, problems: sweep(run.root, problems),
    "G2": lambda run, problems: retired_files(run.root, problems),
    "G3": lambda run, problems: pictures(run.root, problems),
    "G4": g4, "G5": g5, "G6": g6, "G6b": g6b, "G6c": g6c, "G6d": g6d, "G6e": g6e, "G7": g7, "G7b": g7b,
    "G8": lambda run, problems: configs(run.root, problems),
    "G9": g9, "G10": g10, "G11": g11, "G12": g12,
}


def main() -> int:
    parser = argparse.ArgumentParser(description="Greeting removal gate.")
    release = REPO / "target/release"
    parser.add_argument("--app", type=Path, default=release / "boltty-gui")
    parser.add_argument("--old", type=Path, default=release / "boltty")
    parser.add_argument("--root", type=Path, default=REPO)
    parser.add_argument("--only")
    parser.add_argument("--fault", choices=sorted({**STATIC_FAULTS, **WINDOW_FAULTS}))
    parser.add_argument("--keep", action="store_true")
    args = parser.parse_args()
    run = Run(args)
    aimed = {**STATIC_FAULTS, **WINDOW_FAULTS}.get(args.fault)  # one check, or several joined by commas
    if args.only:
        wanted = args.only.split(",")
        if set(wanted) - set(CHECKS):
            parser.error(f"unknown check in --only; the checks are {', '.join(CHECKS)}")
    else:
        wanted = aimed.split(",") if aimed else [name for name in CHECKS if name != "G12"]
    work = Path(tempfile.mkdtemp(prefix="boltty-greet-"))
    failed = []
    try:
        if args.fault in STATIC_FAULTS:
            run.root = plant(run.root, args.fault, work)
            run.fault = None
        for name in wanted:
            problems = Problems()
            try:
                if name in LOCKED:
                    with gate_lock():
                        CHECKS[name](run, problems)
                else:
                    CHECKS[name](run, problems)
            except Exception as error:  # noqa: BLE001  (a check that cannot finish fails, and says why)
                problems.append(f"stopped: {error!r}")
            if problems:
                failed.append(name)
                print(f"FAIL {name} {NAMES[name]}: {'; '.join(problems)[:900]}", flush=True)
            else:
                print(f"PASS {name} {NAMES[name]}", flush=True)
    finally:
        if not args.keep:
            shutil.rmtree(work, ignore_errors=True)
    print("gate-greeting-removed: " + (f"FAIL {' '.join(failed)}" if failed else "PASS"))
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
