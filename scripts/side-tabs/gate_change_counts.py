#!/usr/bin/env python3
"""Gates D1 to D19: a pane's uncommitted changes (mockups/pane-diff-and-rename.html, "Rules: a pane's changes"; Y113 A).

Usage: gate_change_counts.py [--app PATH] [--only D1,D2,...] [--fault NAME] [--keep]

Windows: boltty (--app, else $BOLTTY_BIN, else target/release/boltty, built with control-faults) in the
side tabs harness (side_window.py) at scale 1, 1800 logical px wide, side tabs grouped per project, tools panel on,
BOLTTY_CHANGES_LOG set. The fixtures are git repositories under ~/HIH, made by the gate with no user or system git
configuration; the gate's own git commands run with hooks and fsmonitor off.

Record contract (to go into scripts/window-chrome/RECORD.md):
  side-tab-row        gains "changes" (the count as drawn, "+A −D" with U+2212, a zero side left out, "" when none
                      shows), "changes_box" (its box, [0,0,0,0] when none), "branch_drawn" (the branch as drawn, cut
                      or not) and "branch_box".
  side-pane-row       gains "changes" (as on side-tab-row).
  change-chip         one per pane showing an input (index the pane's reading-order index among the panes shown):
                      "text" "N files +A −D" ("1 file" for one; no count part when no lines changed); absent when the
                      tree is clean, outside git, or counts are off.
  status-changes      (index 0) "text" the focused pane's count while it shows no input (a full-screen program);
                      absent otherwise.
  changes-head        (index 0) the Changes tool's head while it shows: "text" ("~/HIH/repo · 8 files"), "total"
                      ("+11 −8"), "message" ("" while files are listed, else the tool's sentence).
  change-file         one per listed file, index in list order (byte order of the path in the tree): "status" (M
                      changed, A added to the index, D deleted, U untracked), "path" (below the tree's top, escaped),
                      "file_name" (the file name, escaped: C0, DEL, C1 and bidi embeddings, overrides and isolates as U+FFFD,
                      as side_tabs::escape), "text" ("+3 −1", "−2" or "binary") and "focused" (the row has the
                      keyboard). A click on changes-head gives the list the keyboard on its first row; Up and Down
                      move it; Enter opens the row's file at its first change, as a click does.
  tools switcher      its segments (group "tools") read Files, Changes, Recent, Agents.
  the review          editor-review-bar "text" "Uncommitted changes" and "position" "K of N · against HEAD" (N every
                      change of every listed text file); editor-hunk (the active file's changes, file order) with
                      "state" "change" and "focused"; each band's Revert is a button-small "Revert" in group
                      "editor-hunk-<index>". No control with "Discard" in its label.
  BOLTTY_CHANGES_LOG  test only: the window appends "<tree top folder> <ms>" each time it reads a tree's changes.

Fixture ~/HIH/repo (HEAD: a.txt 10 lines "line N", b.txt 5, c.txt 3, d.txt 3, gen.dat 3 marked -diff, img.bin 256
binary bytes, sub/keep.txt, .gitignore "ignored/"), then: a.txt line 3 changed and two lines appended; b.txt lines 4-5
deleted and staged; c.txt line 1 changed and staged, then line 2 changed; d.txt deleted; e.txt (2 lines) added and
staged; gen.dat and img.bin changed; new.txt (4 lines) untracked; ignored/x.txt (100 lines). ~/HIH/repo-wt is a
worktree of it (branch wt) with one untracked one-line file. ~/HIH/clean is clean, ~/HIH/plain outside git.

Expected results, fixed before the run (a count shows within 3 s of a change on disk):
  D1 counted     tab row "+11 −8"; chip "8 files +11 −8"; Changes: a.txt M "+3 −1", b.txt M "−2", c.txt M "+2 −2",
                 d.txt D "−3", e.txt A "+2", gen.dat M "binary", img.bin M "binary", new.txt U "+4", nothing under
                 ignored/; head "~/HIH/repo · 8 files", total "+11 −8".
  D2 shared      tabs in ~/HIH/repo and ~/HIH/repo/sub "+11 −8"; repo-wt "+1"; clean and plain "" with no chip.
  D3 pane rows   a tab split repo | repo-wt: pane rows "+11 −8" and "+1", the tab row ""; a tab split repo | repo/sub:
                 the tab row "+11 −8", both pane rows "".
  D4 status      `less a.txt` in the repo tab: status-changes "+11 −8"; after q it is absent; less in the clean tab:
                 absent.
  D5 room        ~/HIH/longbr on branch "feature/" + 60 x with 12,345 untracked lines: "+12k" whole, branch_drawn
                 shorter than the branch and ending in "…", changes_box inside the row and clear of branch_box; chip
                 "1 file +12k". Trees with 9,999, 10,000 and 12,500 untracked lines: "+9999", "+10k", "+13k".
  D6 updating    a line added to a.txt (written to a temporary file and renamed, as an editor saves): "+12 −8"; `git
                 commit -am`: "+4" and chip "1 file +4"; `git stash -u`: "" and no chip; each within 3 s.
  D7 rate        ~/HIH/busy (one untracked line) written every 100 ms for 10 s: 4 to 6 reads of it in the log, and the
                 final count within 3 s of the last write; ~/HIH/hidden, written alike while its project is folded:
                 no read; unfolded, read and its count shown within 3 s.
  D8 no blank    during D7, sampled every 50 ms: busy's row never "" and its chip never absent.
  D9 the tool    the switcher reads Files, Changes, Recent, Agents; a click on the chip opens Changes, and so does a
                 click on the row's count; it follows the focused pane: repo-wt head "~/HIH/repo-wt · 1 file", clean
                 message "No uncommitted changes.", plain "This folder is not in a git repository."; a click on a.txt
                 opens ~/HIH/repo/a.txt with the cursor on line 3; a click on the head, Down twice: c.txt focused,
                 and Enter opens ~/HIH/repo/c.txt with the cursor on line 1.
  D10 F7 walk    ~/HIH/walk (a.txt: line 3 changed and lines 11-12 added, 2 changes; c.txt line 1; img.bin binary;
                 new.txt 2 untracked lines), N = 4: a.txt opened at "1 of 4"; F7 "2 of 4" (a.txt), "3 of 4" (c.txt),
                 "4 of 4" (new.txt), "1 of 4" again; Shift+F7 "4 of 4"; the band focused after each. With the band
                 focused, Enter and Esc each only unfocus it: buffer, disk and changes unchanged; "q" then lands in the
                 text.
  D11 revert     Revert on a.txt's first change: line 3 reads "line 3", the tab unsaved, the disk's bytes and mtime
                 unchanged, the row's count unchanged after 3 s; one Ctrl+Z gives "line 3 changed" back; Ctrl+K Ctrl+R
                 on the second change: no "line 11" in the buffer, the disk unchanged. No "Discard" control.
  D12 setting    change_counts false: no row count, chip or status count, while Changes still lists 8 files. AI
                 features off (post_ai true): the row reads "+11 −8".
  D13 unreadable ~/HIH/broken with 64 random bytes as its index: message starting "The repository could not be read: ",
                 the row "", no chip; the index restored: "+1" within 3 s.
  D14 names      five untracked one-line files named with ESC, BEL, U+202E, a newline and U+0085: names escaped, total
                 "+5", no record line with a raw ESC or BEL; the U+202E file opened: its editor-tab escaped alike.
  D15 hostile    filter, textconv, diff.external, core.fsmonitor and every hook set to touch a marker, a.txt +1: "+1",
                 and no marker after 10 s, Changes and F7 included. "*.txt binary" with a.txt changed: row "", chip
                 "1 file", the file "binary".
  D16 huge       a FIFO is not listed and blocks nothing; a symlink to /dev/zero is U "+1"; a 128 MiB untracked file of
                 2,097,152 lines reads "+2097k" within 15 s; while it is read every key typed into another tab draws
                 a frame within 0.5 s, the window's own thread (the one that draws) reads less than 32 MiB with
                 read() in those 6 s (/proc rchar of its main thread; the file is 128 MiB), and the window's RSS
                 grows less than 64 MiB.

  D17 rows       the Changes tool's rows, light and dark, with README.md, src/limits.rs and tests/routes.rs changed:
                 every change-file box is 40 high (the mockup's .cf), no two overlap, and every row keeps its text to
                 itself: no text pixel in its top or bottom 2 px or in the gap to the next row, and a row with a
                 folder line has text in both its upper and its lower half.
  D18 tool tabs  the tools switcher, light and dark: its tray (2 px round the segments) lies inside the tools panel
                 with at least 8 px free on each side (the mockup's .tools-foot), centred within 2 px; each label is
                 whole, with at least 6 px of its segment free on each side of its text. (The mockup pads a segment
                 by 8 in a 260 panel; in the rulebook's 236 column four such segments do not fit, so 6 is the floor.)
  D19 switched   an open window with tabs in ~/HIH/repo (its input shown) and ~/HIH/repo-wt (less running), nothing
                 clicked or typed after each change of the settings file: change_counts false takes the counts off
                 both rows and the chip within 3 s, true brings "+11 −8", "+1" and "8 files +11 −8" back within 3 s;
                 with the less tab shown the same holds for its status count "+1". (2.6.4 fails it: its rows keep
                 their counts.)

Prints one "PASS Dn name" or "FAIL Dn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted faults
(BOLTTY_CONTROL_FAULT), each must fail exactly its check:
  untracked-uncounted D1  worktree-shares-count D2  pane-rows-always D3  status-no-changes D4  count-cut D5
  no-watch D6             read-every-change D7      read-hidden-trees D7  blank-while-reading D8
  list-not-following-focus D9  band-enter-reverts D10  revert-writes-disk D11  counts-ignore-setting D12
  broken-keeps-old-count D13   raw-file-names D14      run-repo-programs D15   read-on-draw-thread D16
  change-rows-short D17 (the rows keep 28 px, their two lines running into the next)
  tool-tabs-wide D18 (the switcher is wider than the panel allows)
  counts-switch-unseen D19 (the side tabs are not drawn again when the counts are switched)
A known weak plant (measured 2026-12-15 on the workstation; it passes its check while planted):
  blank-while-reading D8: blanks the tree's count when a read starts but asks for no frame, and a small tree's read
      ends within the same frame, so the blank is almost never drawn while D8 samples.
"""

import hashlib
import json
import os
import random
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(REPO / "scripts/window-chrome"))
import chrome_harness
from chrome_harness import Fail, until
from side_window import SideWindow

# Room for the side column, a split tab's two panes of 60 columns, the tools panel and an editor beside a pane.
chrome_harness.LOGICAL_W = 1800

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(
    arg("--app", os.environ.get("BOLTTY_BIN", REPO / "target/release/boltty"))
).resolve()
FAULT = arg("--fault")
ONLY = set((arg("--only") or "").split(",")) - {""}
KEEP = "--keep" in ARGS
M = "−"
SEEN = 3.0
GIT_ENV = {
    "GIT_CONFIG_GLOBAL": os.devnull,
    "GIT_CONFIG_NOSYSTEM": "1",
    "GIT_AUTHOR_NAME": "Fixture Author",
    "GIT_AUTHOR_EMAIL": "fixture@example.invalid",
    "GIT_COMMITTER_NAME": "Fixture Author",
    "GIT_COMMITTER_EMAIL": "fixture@example.invalid",
}
REPO_LIST = [
    ("M", "a.txt", f"+3 {M}1"),
    ("M", "b.txt", f"{M}2"),
    ("M", "c.txt", f"+2 {M}2"),
    ("D", "d.txt", f"{M}3"),
    ("A", "e.txt", "+2"),
    ("M", "gen.dat", "binary"),
    ("M", "img.bin", "binary"),
    ("U", "new.txt", "+4"),
]
REPO_COUNT = f"+11 {M}8"
WEIRD_NAMES = [
    "esc\x1b[31mred.txt",
    "bell\x07.txt",
    "rlo\u202etxt.exe",
    "line\nbreak.txt",
    "c1\u0085x.txt",
]

NAMES = {
    f"D{n}": name
    for n, name in enumerate(
        [
            "counted",
            "shared",
            "pane-rows",
            "status",
            "room",
            "updating",
            "rate",
            "no-blank",
            "tool",
            "walk",
            "revert",
            "setting",
            "unreadable",
            "names",
            "hostile",
            "huge",
            "rows",
            "tool-tabs",
            "switched",
        ],
        start=1,
    )
}
FAULTS = {
    "untracked-uncounted": "D1",
    "worktree-shares-count": "D2",
    "pane-rows-always": "D3",
    "status-no-changes": "D4",
    "count-cut": "D5",
    "no-watch": "D6",
    "read-every-change": "D7",
    "read-hidden-trees": "D7",
    "blank-while-reading": "D8",
    "list-not-following-focus": "D9",
    "band-enter-reverts": "D10",
    "revert-writes-disk": "D11",
    "counts-ignore-setting": "D12",
    "broken-keeps-old-count": "D13",
    "raw-file-names": "D14",
    "run-repo-programs": "D15",
    "read-on-draw-thread": "D16",
    "change-rows-short": "D17",
    "tool-tabs-wide": "D18",
    "counts-switch-unseen": "D19",
}
results = {}


def check(number, passed, why=""):
    if number in results:
        return
    results[number] = bool(passed)
    print(
        f"PASS {number} {NAMES[number]}"
        if passed
        else f"FAIL {number} {NAMES[number]}: {why}",
        flush=True,
    )


def chosen():
    return [n for n in NAMES if not ONLY or n in ONLY]


def wait(test, seconds, step=0.1):
    deadline = time.monotonic() + seconds
    while True:
        value = test()
        if value or time.monotonic() >= deadline:
            return value
        time.sleep(step)


def drawn(line):
    return bool(line) and line.get("box") not in (None, [0, 0, 0, 0])


def escaped(text):
    """side_tabs::escape: every control character and bidi embedding, override or isolate as U+FFFD."""

    def bad(c):
        n = ord(c)
        return (
            n < 0x20
            or 0x7F <= n <= 0x9F
            or 0x202A <= n <= 0x202E
            or 0x2066 <= n <= 0x2069
        )

    return "".join("�" if bad(c) else c for c in text)


# ---------------------------------------------------------------- fixtures


def git(folder, *args):
    subprocess.run(
        ["git", "-c", "core.hooksPath=/dev/null", "-c", "core.fsmonitor=false", *args],
        cwd=folder,
        env={**os.environ, **GIT_ENV},
        check=True,
        capture_output=True,
    )


def numbered(count, word="line"):
    return "".join(f"{word} {i}\n" for i in range(1, count + 1))


def committed(folder, files, branch="main"):
    """A repository at `folder` whose first commit holds `files` ({relative path: str or bytes})."""
    folder.mkdir(parents=True, exist_ok=True)
    for name, data in files.items():
        path = folder / name
        path.parent.mkdir(parents=True, exist_ok=True)
        if isinstance(data, bytes):
            path.write_bytes(data)
        else:
            path.write_text(data)
    git(folder, "init", "-q", "-b", branch)
    git(folder, "add", "-A")
    git(folder, "commit", "-q", "-m", "start")
    return folder


def replace_line(path, number, text):
    lines = path.read_text().splitlines(keepends=True)
    lines[number - 1] = text + "\n"
    path.write_text("".join(lines))


def save(path, text):
    """Writes `path` as an editor saves: a temporary file beside it, renamed over it."""
    temporary = path.with_name(path.name + ".saving")
    temporary.write_text(text)
    temporary.replace(path)


def make_repo(hih):
    repo = committed(
        hih / "repo",
        {
            "a.txt": numbered(10),
            "b.txt": numbered(5),
            "c.txt": numbered(3),
            "d.txt": numbered(3),
            "gen.dat": numbered(3, "gen"),
            "img.bin": bytes(range(256)),
            "sub/keep.txt": "keep\n",
            ".gitattributes": "gen.dat -diff\n",
            ".gitignore": "ignored/\n",
        },
    )
    git(repo, "worktree", "add", "-q", "-b", "wt", "../repo-wt")
    (hih / "repo-wt/wt-new.txt").write_text("one\n")
    replace_line(repo / "a.txt", 3, "line 3 changed")
    with (repo / "a.txt").open("a") as stream:
        stream.write("line 11\nline 12\n")
    lines = (repo / "b.txt").read_text().splitlines(keepends=True)
    (repo / "b.txt").write_text("".join(lines[:3]))
    git(repo, "add", "b.txt")
    replace_line(repo / "c.txt", 1, "line 1 staged")
    git(repo, "add", "c.txt")
    replace_line(repo / "c.txt", 2, "line 2 unstaged")
    (repo / "d.txt").unlink()
    (repo / "e.txt").write_text("e 1\ne 2\n")
    git(repo, "add", "e.txt")
    replace_line(repo / "gen.dat", 2, "gen 2 changed")
    (repo / "img.bin").write_bytes(bytes(reversed(range(256))))
    (repo / "new.txt").write_text(numbered(4, "new"))
    (repo / "ignored").mkdir()
    (repo / "ignored/x.txt").write_text(numbered(100))
    committed(hih / "clean", {"README": "clean\n"})
    (hih / "plain").mkdir(exist_ok=True)


def untracked(hih, name, lines, branch="main"):
    folder = committed(hih / name, {"README": f"{name}\n"}, branch)
    with (folder / "big.txt").open("w") as stream:
        for i in range(lines):
            stream.write(f"{i}\n")
    return folder


# ---------------------------------------------------------------- the window


class Counts:
    """One window; `make` builds its fixtures under ~/HIH before any tab is opened."""

    def __init__(self, make, settings=None):
        self.work = Path(tempfile.mkdtemp(prefix="boltty-counts-"))
        self.log = self.work / "changes.log"
        base = {
            "tab_style": "vertical",
            "tab_groups": "project",
            "tools_panel": "on",
            "restore_layout": False,
            "new_window_panes": 1,
            "animations": False,
            "cursor_blink": "off",
        }
        env = {
            "SHELL": "/bin/bash",
            "PATH": "/usr/bin:/bin",
            "BOLTTY_CHANGES_LOG": str(self.log),
        }
        self.win = SideWindow(
            self.work,
            APP,
            {**base, **(settings or {})},
            fault=FAULT,
            extra_env=env,
            keep=KEEP,
        )
        until(lambda: self.win.screen("main-window"), "the window draws", 20)
        self.hih = self.win.work / "home/HIH"
        make(self.hih)

    def close(self):
        try:
            self.win.close()
        finally:
            if not KEEP:
                shutil.rmtree(self.work, ignore_errors=True)

    # tabs

    def cd(self, tab, folder):
        self.win.send(tab, f"cd ~/HIH/{folder}; clear\n")
        pane = self.win.pane_of(tab)
        until(
            lambda: self.win.cwd(pane).endswith(f"/HIH/{folder}"),
            f"tab {tab} in {folder}",
            10,
        )

    def tabs(self, folders):
        """Tab 0 cd'd to the first folder, one new tab for each other; returns their indexes."""
        indexes = []
        for folder in folders:
            index = 0 if not indexes else self.win.new_tab()
            self.cd(index, folder)
            indexes.append(index)
        unfold_all(self.win)
        return indexes

    def split(self, tab, folder):
        """Splits tab `tab` (Ctrl+Shift+D, with a click in its pane first so the pane has the keyboard) and takes
        the new pane to `folder`. A second try covers a key that reached the window before the tab was shown."""
        self.focus(tab)
        first = self.win.pane_of(tab)
        for _ in range(2):
            box = self.win.landmark_box("pane", 0)
            if box and box != [0, 0, 0, 0]:
                self.win.click_box(box)
            self.win.x("windowfocus", "--sync", self.win.wid)
            self.win.key("ctrl+shift+d")
            if wait(lambda: self.win.pane_of(tab) != first, 5):
                break
        until(lambda: self.win.pane_of(tab) != first, f"tab {tab} split", 1)
        self.cd(tab, folder)

    def focus(self, index):
        """Shows tab `index` as a person does, with a click on its row in the side tabs. A change of the active tab
        made from outside (workspace_set) does not move what this window shows, so a key sent after one would reach
        the tab still on screen."""
        if self.shown_tab() != index:
            box = (self.win.rows_by_tab().get(index) or {}).get("box")
            if not box or box == [0, 0, 0, 0]:
                raise Fail(f"tab {index} has no row in the side tabs to click")
            self.win.click_box(box)
        until(lambda: self.shown_tab() == index, f"the window shows tab {index}", 5)
        until(lambda: self.win.workspace()["active"] == index, f"tab {index} active", 5)
        time.sleep(0.5)
        # The click left the keyboard in the side tabs; keys meant for the tab go to its pane, so click that.
        pane = self.win.landmark_box("pane", 0)
        if pane and pane != [0, 0, 0, 0]:
            self.win.click_box(pane)
            time.sleep(0.3)

    def shown_tab(self):
        """The tab the window shows: the side-tab-row whose box is the checked side-tabs row's."""
        checked = [c for c in self.win.controls() if c.get("group") == "side-tabs" and c.get("checked")]
        if len(checked) != 1:
            return None
        return next(
            (tab for tab, line in self.win.rows_by_tab().items() if line.get("box") == checked[0].get("box")),
            None,
        )

    # the record

    def line(self, name, index=0):
        line = self.win.landmark_lines(name).get(index)
        return line if drawn(line) else None

    def row(self, tab):
        return self.win.rows_by_tab().get(tab) or {}

    def count(self, tab):
        return self.row(tab).get("changes")

    def shows(self, tab, text, seconds=SEEN):
        return wait(lambda: self.count(tab) == text, seconds)

    def pane_rows(self, tab):
        lines = self.win.landmark_lines("side-pane-row")
        return [
            lines[i]
            for i in sorted(lines)
            if drawn(lines[i]) and lines[i].get("tab") == tab
        ]

    def chip(self):
        lines = self.win.landmark_lines("change-chip")
        texts = [lines[i].get("text") for i in sorted(lines) if drawn(lines[i])]
        return texts[0] if texts else None

    def files(self):
        lines = self.win.landmark_lines("change-file")
        return [lines[i] for i in sorted(lines) if drawn(lines[i])]

    def listed(self):
        return [(f.get("status"), f.get("path"), f.get("text")) for f in self.files()]

    def head(self):
        return self.line("changes-head") or {}

    def segments(self):
        return [c for c in self.win.controls() if c.get("group") == "tools"]

    def tool(self, label):
        segment = next((c for c in self.segments() if c.get("label") == label), None)
        if segment is None:
            raise Fail(
                f"no tools segment {label!r} (segments {[c.get('label') for c in self.segments()]})"
            )
        self.win.click_box(segment["box"])
        time.sleep(0.4)

    def open_file(self, path):
        row = wait(
            lambda: next((f for f in self.files() if f.get("path") == path), None), SEEN
        )
        if row is None:
            raise Fail(f"no change-file {path!r} (listed {self.listed()})")
        self.win.click_box(row["box"])

    def editor_path(self):
        return (self.win.landmark_lines("editor-pane").get(0) or {}).get("path")

    def editor_lines(self):
        return list(
            (self.win.landmark_lines("editor-text").get(0) or {}).get("lines") or []
        )

    def text_line(self, number):
        text = self.win.landmark_lines("editor-text").get(0) or {}
        lines = text.get("lines") or []
        index = number - 1 - text.get("first", 0)
        return lines[index] if 0 <= index < len(lines) else None

    def cursor_line(self):
        cursors = (self.win.landmark_lines("editor-text").get(0) or {}).get(
            "cursors"
        ) or [[None]]
        return cursors[-1][0]

    def bar(self):
        return self.line("editor-review-bar") or {}

    def hunks(self):
        lines = self.win.landmark_lines("editor-hunk")
        return [lines[i] for i in sorted(lines) if drawn(lines[i])]

    def focused_hunk(self):
        return next((i for i, h in enumerate(self.hunks()) if h.get("focused")), None)

    def tab_unsaved(self, path):
        return next(
            (
                line.get("unsaved")
                for line in self.win.landmark_lines("editor-tab").values()
                if drawn(line) and line.get("path") == path
            ),
            None,
        )

    def all_controls(self):
        latest = {}
        for line in self.win.records():
            if line.get("record") == "screen":
                latest[line.get("screen")] = line
        return [c for screen in latest.values() for c in screen.get("controls", [])]

    def reads(self, tree):
        """Lines of the changes log for `tree` (a folder below ~/HIH)."""
        try:
            text = self.log.read_text(encoding="utf-8", errors="replace")
        except OSError:
            return 0
        return sum(
            1
            for raw in text.splitlines()
            if raw.rsplit(" ", 1)[0].endswith(f"/HIH/{tree}")
        )


def unfold_all(win, seconds=6.0):
    """Opens every folded project header until every tab's row is drawn and stays drawn, for up to `seconds`: a
    project met for the first time starts folded, and a tab moves from Other to its own project only on the window's
    next status look (about once a second) after it changed folder."""
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        lines = win.landmark_lines("side-tab-group")
        folded = [
            line
            for line in lines.values()
            if drawn(line) and line.get("folded") is True
        ]
        if folded:
            win.click_box(folded[0]["box"])
            time.sleep(0.4)
            continue
        tabs = len(win.workspace()["groups"])
        rows = win.rows_by_tab()
        if all(drawn(rows.get(tab)) for tab in range(tabs)):
            time.sleep(1.5)
            lines = win.landmark_lines("side-tab-group")
            rows = win.rows_by_tab()
            if not any(
                drawn(line) and line.get("folded") is True for line in lines.values()
            ) and all(drawn(rows.get(tab)) for tab in range(tabs)):
                return
            continue
        time.sleep(0.2)


def with_counts(numbers, make, run, settings=None):
    numbers = [n for n in numbers if n in chosen()]
    if not numbers:
        return
    counts = None
    try:
        counts = Counts(make, settings)
        run(counts, numbers)
    except (
        Fail,
        KeyError,
        IndexError,
        TypeError,
        ValueError,
        OSError,
        subprocess.CalledProcessError,
    ) as error:
        for number in numbers:
            check(number, False, f"stopped: {error}")
    finally:
        if counts is not None:
            counts.close()


def guarded(number, numbers, run, *args):
    if number not in numbers:
        return
    try:
        run(*args)
    except (
        Fail,
        KeyError,
        IndexError,
        TypeError,
        ValueError,
        OSError,
        subprocess.CalledProcessError,
    ) as error:
        check(number, False, f"stopped: {error}")


def digest(path):
    stat = path.stat()
    return hashlib.sha256(path.read_bytes()).hexdigest(), stat.st_mtime_ns


# ---------------------------------------------------------------- window 1: ~/HIH/repo and its neighbours


def main_window(s, numbers):
    # 0 repo, 1 repo/sub, 2 repo-wt, 3 clean, 4 plain, 5 repo | repo-wt, 6 repo | repo/sub
    s.tabs(["repo", "repo/sub", "repo-wt", "clean", "plain", "repo", "repo"])
    s.split(5, "repo-wt")
    s.split(6, "repo/sub")
    s.focus(0)
    guarded("D1", numbers, d1, s)
    guarded("D2", numbers, d2, s)
    guarded("D3", numbers, d3, s)
    guarded("D4", numbers, d4, s)
    guarded("D9", numbers, d9, s)
    guarded("D6", numbers, d6, s)


def d1(s):
    wrong = []
    s.focus(0)
    if not s.shows(0, REPO_COUNT):
        wrong.append(f"tab row {s.count(0)!r}, want {REPO_COUNT!r}")
    if not wait(lambda: s.chip() == f"8 files {REPO_COUNT}", SEEN):
        wrong.append(f"chip {s.chip()!r}, want '8 files {REPO_COUNT}'")
    s.tool("Changes")
    if not wait(lambda: s.listed() == REPO_LIST, SEEN):
        wrong.append(f"Changes lists {s.listed()}, want {REPO_LIST}")
    head = s.head()
    if head.get("text") != "~/HIH/repo · 8 files" or head.get("total") != REPO_COUNT:
        wrong.append(f"head {head.get('text')!r} total {head.get('total')!r}")
    check("D1", not wrong, "; ".join(wrong))


def d2(s):
    wrong = []
    for tab, want in ((0, REPO_COUNT), (1, REPO_COUNT), (2, "+1"), (3, ""), (4, "")):
        if not s.shows(tab, want):
            wrong.append(f"tab {tab} row {s.count(tab)!r}, want {want!r}")
    for tab in (3, 4):
        s.focus(tab)
        time.sleep(1)
        if s.chip() is not None:
            wrong.append(f"tab {tab} has a chip {s.chip()!r}")
    s.focus(0)
    check("D2", not wrong, "; ".join(wrong))


def d3(s):
    wrong = []
    for tab, rows, whole in (
        (5, ["+11 " + M + "8", "+1"], ""),
        (6, ["", ""], REPO_COUNT),
    ):
        s.focus(tab)
        got = wait(
            lambda tab=tab, rows=rows: (
                [r.get("changes") for r in s.pane_rows(tab)] == rows
            ),
            SEEN,
        )
        if not got:
            wrong.append(
                f"tab {tab} pane rows {[r.get('changes') for r in s.pane_rows(tab)]}, want {rows}"
            )
        if not s.shows(tab, whole):
            wrong.append(f"tab {tab} row {s.count(tab)!r}, want {whole!r}")
    s.focus(0)
    check("D3", not wrong, "; ".join(wrong))


def d4(s):
    wrong = []
    s.focus(0)
    s.win.send(0, "less a.txt\n")
    status = wait(
        lambda: (s.line("status-changes") or {}).get("text") == REPO_COUNT, SEEN
    )
    if not status:
        wrong.append(
            f"less in repo: status-changes {s.line('status-changes')}, want {REPO_COUNT!r}"
        )
    s.win.send(0, "q")
    if not wait(lambda: s.line("status-changes") is None, 2):
        wrong.append("status-changes still drawn after less ended")
    s.focus(3)
    s.win.send(3, "less README\n")
    time.sleep(2)
    if s.line("status-changes") is not None:
        wrong.append(
            f"less in the clean tree: status-changes {s.line('status-changes')}"
        )
    s.win.send(3, "q")
    s.focus(0)
    check("D4", not wrong, "; ".join(wrong))


def d9(s):
    wrong = []
    labels = [c.get("label") for c in s.segments()]
    if labels != ["Files", "Changes", "Recent", "Agents"]:
        wrong.append(f"tools switcher {labels}")
    s.focus(0)
    s.tool("Files")
    chip = s.line("change-chip")
    if chip:
        s.win.click_box(chip["box"])
        if not wait(lambda: s.head().get("text"), 1.5):
            wrong.append("a click on the chip did not open Changes")
    else:
        wrong.append("no chip to click")
    s.tool("Files")
    box = s.row(0).get("changes_box")
    if box and box != [0, 0, 0, 0]:
        s.win.click_box(box)
        if not wait(lambda: s.head().get("text"), 1.5):
            wrong.append("a click on the row's count did not open Changes")
    else:
        wrong.append("tab 0's row has no changes_box")
    s.tool("Changes")
    for tab, key, want in (
        (2, "text", "~/HIH/repo-wt · 1 file"),
        (3, "message", "No uncommitted changes."),
        (4, "message", "This folder is not in a git repository."),
    ):
        s.focus(tab)
        if not wait(lambda key=key, want=want: s.head().get(key) == want, SEEN):
            wrong.append(f"tab {tab}: head {key} {s.head().get(key)!r}, want {want!r}")
    s.focus(0)
    s.open_file("a.txt")
    if not wait(
        lambda: s.editor_path() == "~/HIH/repo/a.txt" and s.cursor_line() == 2, SEEN
    ):
        wrong.append(
            f"a.txt clicked: editor {s.editor_path()!r} cursor line {s.cursor_line()}, want line index 2"
        )
    # By keyboard: a click on the head gives the list the keyboard on its first row; Down twice reaches c.txt.
    head = s.head()
    if head.get("box"):
        s.win.click_box(head["box"])
        s.win.key("Down", "Down")
        focused = wait(
            lambda: (
                next((f.get("path") for f in s.files() if f.get("focused")), None)
                == "c.txt"
            ),
            1,
        )
        if not focused:
            wrong.append(
                f"keyboard: the focused row is {[f.get('path') for f in s.files() if f.get('focused')]}, "
                "want ['c.txt'] after a click on the head and Down twice"
            )
        else:
            s.win.key("Return")
            if not wait(
                lambda: s.editor_path() == "~/HIH/repo/c.txt" and s.cursor_line() == 0,
                SEEN,
            ):
                wrong.append(
                    f"Enter on c.txt: editor {s.editor_path()!r} cursor line {s.cursor_line()}, want line index 0"
                )
    else:
        wrong.append("no changes-head to click")
    check("D9", not wrong, "; ".join(wrong))


def d6(s):
    wrong = []
    repo = s.hih / "repo"
    s.focus(0)
    save(repo / "a.txt", (repo / "a.txt").read_text() + "line 13\n")
    if not s.shows(0, f"+12 {M}8"):
        wrong.append(f"after a save: {s.count(0)!r}, want '+12 {M}8'")
    git(repo, "commit", "-q", "-am", "work")
    if not s.shows(0, "+4") or not wait(lambda: s.chip() == "1 file +4", SEEN):
        wrong.append(
            f"after a commit: row {s.count(0)!r} chip {s.chip()!r}, want '+4' and '1 file +4'"
        )
    git(repo, "stash", "-q", "-u")
    if not s.shows(0, "") or not wait(lambda: s.chip() is None, SEEN):
        wrong.append(
            f"after stash -u: row {s.count(0)!r} chip {s.chip()!r}, want '' and none"
        )
    check("D6", not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- window 2: room, format, the walk and revert


def make_walk(hih):
    untracked(hih, "longbr", 12_345, "feature/" + "x" * 60)
    for lines in (9_999, 10_000, 12_500):
        untracked(hih, f"f{lines}", lines)
    walk = committed(
        hih / "walk",
        {"a.txt": numbered(10), "c.txt": numbered(3), "img.bin": bytes(range(256))},
    )
    replace_line(walk / "a.txt", 3, "line 3 changed")
    with (walk / "a.txt").open("a") as stream:
        stream.write("line 11\nline 12\n")
    replace_line(walk / "c.txt", 1, "line 1 changed")
    (walk / "img.bin").write_bytes(bytes(reversed(range(256))))
    (walk / "new.txt").write_text("new 1\nnew 2\n")


WALK_COUNT = f"+6 {M}2"


def walk_window(s, numbers):
    s.tabs(["longbr", "f9999", "f10000", "f12500", "walk"])
    guarded("D5", numbers, d5, s)
    if "D10" in numbers or "D11" in numbers:
        s.focus(4)
        s.tool("Changes")
        s.open_file("a.txt")
        until(lambda: s.editor_path() == "~/HIH/walk/a.txt", "walk/a.txt opens", SEEN)
        guarded("D10", numbers, d10, s)
        guarded("D11", numbers, d11, s)


def inside(inner, outer):
    return (
        inner[0] >= outer[0]
        and inner[1] >= outer[1]
        and inner[0] + inner[2] <= outer[0] + outer[2]
        and inner[1] + inner[3] <= outer[1] + outer[3]
    )


def apart(a, b):
    return (
        a[0] + a[2] <= b[0]
        or b[0] + b[2] <= a[0]
        or a[1] + a[3] <= b[1]
        or b[1] + b[3] <= a[1]
    )


def d5(s):
    wrong = []
    branch = "feature/" + "x" * 60
    if not s.shows(0, "+12k"):
        wrong.append(f"longbr row {s.count(0)!r}, want '+12k'")
    row = s.row(0)
    drawn_branch = row.get("branch_drawn") or ""
    if not (len(drawn_branch) < len(branch) and drawn_branch.endswith("…")):
        wrong.append(f"branch_drawn {drawn_branch!r}: want it cut, ending in '…'")
    count_box, branch_box = row.get("changes_box"), row.get("branch_box")
    if (
        not count_box
        or not branch_box
        or not inside(count_box, row.get("box"))
        or not apart(count_box, branch_box)
    ):
        wrong.append(
            f"changes_box {count_box} branch_box {branch_box} row {row.get('box')}: the count must sit "
            "whole inside the row, clear of the branch"
        )
    s.focus(0)
    if not wait(lambda: s.chip() == "1 file +12k", SEEN):
        wrong.append(f"longbr chip {s.chip()!r}, want '1 file +12k'")
    for tab, want in ((1, "+9999"), (2, "+10k"), (3, "+13k")):
        if not s.shows(tab, want):
            wrong.append(f"tab {tab} row {s.count(tab)!r}, want {want!r}")
    check("D5", not wrong, "; ".join(wrong))


WALK = [
    ("~/HIH/walk/a.txt", 1),
    ("~/HIH/walk/a.txt", 2),
    ("~/HIH/walk/c.txt", 3),
    ("~/HIH/walk/new.txt", 4),
]


def at(s, place):
    path, k = WALK[place]
    return (
        s.editor_path() == path
        and s.bar().get("position") == f"{k} of 4 · against HEAD"
        and s.focused_hunk() is not None
    )


def d10(s):
    wrong = []
    if (
        s.bar().get("text") != "Uncommitted changes"
        or s.bar().get("position") != "1 of 4 · against HEAD"
    ):
        wrong.append(f"review bar {s.bar().get('text')!r} {s.bar().get('position')!r}")
    for place in (1, 2, 3, 0):
        s.win.key("F7")
        if not wait(lambda place=place: at(s, place), 1.5):
            wrong.append(
                f"F7: {s.editor_path()!r} {s.bar().get('position')!r} focused {s.focused_hunk()}, "
                f"want {WALK[place]}"
            )
    s.win.key("shift+F7")
    if not wait(lambda: at(s, 3), 1.5):
        wrong.append(
            f"Shift+F7: {s.editor_path()!r} {s.bar().get('position')!r}, want 4 of 4"
        )
    s.win.key("F7")
    wait(lambda: at(s, 0), 1.5)
    disk = digest(s.hih / "walk/a.txt")
    for key in ("Return", "Escape"):
        before = s.editor_lines()
        s.win.key("F7", "shift+F7")
        wait(lambda: at(s, 0), 1.5)
        s.win.key(key)
        if not wait(lambda: s.focused_hunk() is None, 1):
            wrong.append(f"{key} on the band left it focused")
        time.sleep(0.4)
        if (
            s.editor_lines() != before
            or digest(s.hih / "walk/a.txt") != disk
            or len(s.hunks()) != 2
        ):
            wrong.append(
                f"{key} on the band changed the buffer, the disk or the changes ({len(s.hunks())} bands)"
            )
    before = s.editor_lines()
    s.win.key("q")
    if not wait(
        lambda: (
            s.editor_lines() != before and any("q" in line for line in s.editor_lines())
        ),
        1,
    ):
        wrong.append("'q' after the band let go did not reach the text")
    s.win.key("ctrl+z")
    check("D10", not wrong, "; ".join(wrong))


def d11(s):
    wrong = []
    path = s.hih / "walk/a.txt"
    disk = digest(path)
    s.win.key("F7", "shift+F7")
    wait(lambda: at(s, 0), 1.5)
    button = next(
        (
            c
            for c in s.win.controls()
            if c.get("label") == "Revert" and c.get("group") == "editor-hunk-0"
        ),
        None,
    )
    if button is None:
        check("D11", False, "no Revert button in group editor-hunk-0")
        return
    s.win.click_box(button["box"])
    if not wait(lambda: s.text_line(3) == "line 3", 1.5):
        wrong.append(f"after Revert line 3 reads {s.text_line(3)!r}, want 'line 3'")
    if s.tab_unsaved("~/HIH/walk/a.txt") is not True:
        wrong.append("the tab is not unsaved after Revert")
    time.sleep(SEEN)
    if digest(path) != disk:
        wrong.append("Revert changed the file on disk")
    if s.count(4) != WALK_COUNT:
        wrong.append(f"the row reads {s.count(4)!r} after Revert, want {WALK_COUNT!r}")
    s.win.key("ctrl+z")
    if not wait(lambda: s.text_line(3) == "line 3 changed", 1.5):
        wrong.append(f"one Ctrl+Z: line 3 {s.text_line(3)!r}, want 'line 3 changed'")
    s.win.key("F7")
    wait(lambda: at(s, 1), 1.5)
    s.win.key("ctrl+k", "ctrl+r")
    if not wait(lambda: "line 11" not in s.editor_lines(), 1.5):
        wrong.append("Ctrl+K Ctrl+R left 'line 11' in the buffer")
    time.sleep(1)
    if digest(path) != disk:
        wrong.append("Ctrl+K Ctrl+R changed the file on disk")
    discard = [
        c.get("label") for c in s.all_controls() if "Discard" in (c.get("label") or "")
    ]
    if discard:
        wrong.append(f"controls offering a discard: {discard}")
    check("D11", not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- window 3: the rate, blanking and a huge file


def make_busy(hih):
    for name in ("busy", "hidden"):
        folder = committed(hih / name, {"a.txt": numbered(10)})
        (folder / "seed.txt").write_text("seed\n")
    huge = committed(hih / "huge", {"README": "huge\n"})
    os.mkfifo(huge / "pipe")
    (huge / "zero").symlink_to("/dev/zero")
    (hih / "plain").mkdir(exist_ok=True)


def busy_window(s, numbers):
    # 0 busy, 1 hidden, 2 huge, 3 plain
    s.tabs(["busy", "hidden", "huge", "plain"])
    if "D7" in numbers or "D8" in numbers:
        try:
            d7_d8(s, numbers)
        except (Fail, KeyError, IndexError, TypeError, ValueError, OSError) as error:
            for number in ("D7", "D8"):
                if number in numbers:
                    check(number, False, f"stopped: {error}")
    guarded("D16", numbers, d16, s)


def headers(s):
    lines = s.win.landmark_lines("side-tab-group")
    return [lines[i] for i in sorted(lines) if drawn(lines[i])]


def fold(s, name, folded):
    line = next(
        (h for h in headers(s) if (h.get("project") or "").endswith(name)), None
    )
    if line is None:
        raise Fail(f"no {name} header ({[h.get('project') for h in headers(s)]})")
    if line.get("folded") is not folded:
        s.win.click_box(line["box"])
        until(
            lambda: (
                next(
                    (
                        h.get("folded")
                        for h in headers(s)
                        if (h.get("project") or "").endswith(name)
                    ),
                    None,
                )
                is folded
            ),
            f"{name} folded {folded}",
            2,
        )


def d7_d8(s, numbers):
    wrong7, wrong8 = [], []
    s.focus(0)
    # The hidden tab's project may only appear (folded) after the first unfolding: open it again.
    unfold_all(s.win)
    if not s.shows(0, "+1") or not s.shows(1, "+1"):
        raise Fail(
            f"busy {s.count(0)!r} hidden {s.count(1)!r} before the writes, want '+1' each"
        )
    fold(s, "hidden", True)
    time.sleep(2.5)
    busy_before, hidden_before = s.reads("busy"), s.reads("hidden")
    written, blanks, chips = 0, 0, 0
    start = time.monotonic()
    next_write = start
    while time.monotonic() - start < 10:
        now = time.monotonic()
        if now >= next_write:
            for name in ("busy", "hidden"):
                with (s.hih / name / "a.txt").open("a") as stream:
                    stream.write(f"w {written}\n")
            written += 1
            next_write += 0.1
        if s.count(0) == "":
            blanks += 1
        if s.chip() is None:
            chips += 1
        time.sleep(0.05)
    busy_reads = s.reads("busy") - busy_before
    hidden_reads = s.reads("hidden") - hidden_before
    want = f"+{written + 1}"
    if not 4 <= busy_reads <= 6:
        wrong7.append(f"busy read {busy_reads} times in 10 s of writes, want 4 to 6")
    if not s.shows(0, want):
        wrong7.append(
            f"busy reads {s.count(0)!r} 3 s after the last write, want {want!r}"
        )
    if hidden_reads:
        wrong7.append(f"the folded hidden tree was read {hidden_reads} times")
    fold(s, "hidden", False)
    if not s.shows(1, want) or s.reads("hidden") == hidden_before:
        wrong7.append(
            f"hidden unfolded: {s.count(1)!r} and {s.reads('hidden') - hidden_before} reads, want {want!r}"
        )
    if blanks or chips:
        wrong8.append(
            f"while busy was written: the row read '' {blanks} times and the chip was absent {chips} times"
        )
    if "D7" in numbers:
        check("D7", not wrong7, "; ".join(wrong7))
    if "D8" in numbers:
        check("D8", not wrong8, "; ".join(wrong8))


def thread_read(pid):
    """Bytes the process's main thread (the window's drawing thread) has passed through read() and its kin."""
    for line in Path(f"/proc/{pid}/task/{pid}/io").read_text().splitlines():
        if line.startswith("rchar:"):
            return int(line.split()[1])
    raise Fail(f"no rchar in /proc/{pid}/task/{pid}/io")


def rss(pid):
    for raw in Path(f"/proc/{pid}/status").read_text().splitlines():
        if raw.startswith("VmRSS:"):
            return int(raw.split()[1]) * 1024
    return 0


def d16(s):
    wrong = []
    s.focus(2)
    s.tool("Changes")
    if not s.shows(2, "+1") or not wait(
        lambda: s.listed() == [("U", "zero", "+1")], SEEN
    ):
        wrong.append(
            f"pipe and link: row {s.count(2)!r} list {s.listed()}, want '+1' and [('U', 'zero', '+1')]"
        )
    staging = s.hih / "huge-staging.txt"
    with staging.open("w") as stream:
        line = "x" * 63 + "\n"
        block = line * 4096
        for _ in range(2_097_152 // 4096):
            stream.write(block)
    s.focus(3)
    pid = s.win.process.pid
    base = rss(pid)
    peak = base
    drawn_read = thread_read(pid)
    staging.replace(s.hih / "huge/huge.txt")
    slow = []
    start = time.monotonic()
    while time.monotonic() - start < 6:
        frames = s.win.frame_count()
        s.win.x("key", "a")
        sent = time.monotonic()
        if not wait(lambda frames=frames: s.win.frame_count() > frames, 0.5, 0.02):
            slow.append(round(time.monotonic() - sent, 2))
        peak = max(peak, rss(pid))
        time.sleep(0.2)
    if slow:
        wrong.append(
            f"{len(slow)} keys drew no frame within 0.5 s while the huge file was read"
        )
    drawn_read = thread_read(pid) - drawn_read
    print(f"note: D16 the drawing thread read {drawn_read >> 10} KiB in 6 s", file=sys.stderr)
    if drawn_read >= 32 << 20:
        wrong.append(f"the window's drawing thread read {drawn_read >> 20} MiB while the huge file was read, want under 32")
    deadline = start + 15
    while time.monotonic() < deadline and s.count(2) != "+2097k":
        peak = max(peak, rss(pid))
        time.sleep(0.1)
    if s.count(2) != "+2097k":
        wrong.append(f"huge row {s.count(2)!r} 15 s later, want '+2097k'")
    peak = max(peak, rss(pid))
    if peak - base >= 64 << 20:
        wrong.append(f"the window's RSS grew {(peak - base) >> 20} MiB, want under 64")
    check("D16", not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- window 4: broken, weird names, hostile


def make_hostile(hih, marker):
    broken = committed(hih / "broken", {"a.txt": numbered(3)})
    (broken / "a.txt").write_text(numbered(4))
    names = committed(hih / "names", {"README": "names\n"})
    for name in WEIRD_NAMES:
        (names / name).write_text("one\n")
    hostile = committed(
        hih / "hostile",
        {"a.txt": numbered(3), ".gitattributes": "* filter=evil diff=evil\n"},
    )
    touch = f"touch {marker}"
    hooks = hostile / ".git/evil-hooks"
    hooks.mkdir()
    for hook in (
        "pre-commit",
        "post-commit",
        "post-checkout",
        "post-index-change",
        "reference-transaction",
        "fsmonitor-watchman",
        "pre-auto-gc",
        "post-rewrite",
        "post-merge",
        "pre-push",
    ):
        script = hooks / hook
        script.write_text(f"#!/bin/sh\n{touch}\n")
        script.chmod(0o755)
    with (hostile / ".git/config").open("a") as stream:
        stream.write(
            f'[filter "evil"]\n\tclean = {touch}\n\tsmudge = {touch}\n\tprocess = {touch}\n\trequired = true\n'
            f'[diff "evil"]\n\ttextconv = {touch}\n\tcommand = {touch}\n'
            f"[diff]\n\texternal = {touch}\n"
            f"[core]\n\tfsmonitor = {touch}\n\thooksPath = {hooks}\n"
        )
    (hostile / "a.txt").write_text(numbered(4))
    binonly = committed(
        hih / "binonly", {"a.txt": numbered(3), ".gitattributes": "*.txt binary\n"}
    )
    (binonly / "a.txt").write_text(numbered(4))


def hostile_window(s, numbers, marker):
    # 0 broken, 1 names, 2 hostile, 3 binonly
    s.tabs(["broken", "names", "hostile", "binonly"])
    guarded("D13", numbers, d13, s)
    guarded("D14", numbers, d14, s)
    guarded("D15", numbers, d15, s, marker)


def d13(s):
    wrong = []
    s.focus(0)
    s.tool("Changes")
    if not s.shows(0, "+1"):
        wrong.append(f"before: {s.count(0)!r}, want '+1'")
    index = s.hih / "broken/.git/index"
    kept = index.read_bytes()
    index.write_bytes(random.Random(13).randbytes(64))
    prefix = "The repository could not be read: "
    if not wait(lambda: (s.head().get("message") or "").startswith(prefix), SEEN):
        wrong.append(
            f"damaged index: message {s.head().get('message')!r}, want it to start {prefix!r}"
        )
    if not s.shows(0, "") or s.chip() is not None:
        wrong.append(
            f"damaged index: row {s.count(0)!r} chip {s.chip()!r}, want '' and none"
        )
    index.write_bytes(kept)
    if not s.shows(0, "+1"):
        wrong.append(f"index restored: {s.count(0)!r}, want '+1' within 3 s")
    check("D13", not wrong, "; ".join(wrong))


def d14(s):
    wrong = []
    mark = len(s.win.records())
    s.focus(1)
    s.tool("Changes")
    want = sorted(escaped(name) for name in WEIRD_NAMES)
    if not wait(lambda: sorted(f.get("file_name") for f in s.files()) == want, SEEN):
        wrong.append(f"names {[f.get('file_name') for f in s.files()]}, want {want}")
    if s.head().get("total") != "+5":
        wrong.append(f"total {s.head().get('total')!r}, want '+5'")
    raw = [
        line
        for line in s.win.records()[mark:]
        if "\x1b" in str(line) or "\x07" in str(line)
    ]
    if raw:
        wrong.append(f"{len(raw)} record lines hold a raw ESC or BEL")
    rlo = escaped(WEIRD_NAMES[2])
    row = next((f for f in s.files() if f.get("file_name") == rlo), None)
    if row:
        s.win.click_box(row["box"])
        texts = lambda: [
            line.get("text")
            for line in s.win.landmark_lines("editor-tab").values()
            if drawn(line)
        ]
        if not wait(lambda: rlo in texts(), SEEN):
            wrong.append(f"the U+202E file opened: editor tabs {texts()}, want {rlo!r}")
    check("D14", not wrong, "; ".join(wrong))


def d15(s, marker):
    wrong = []
    s.focus(2)
    s.tool("Changes")
    if not s.shows(2, "+1"):
        wrong.append(f"hostile row {s.count(2)!r}, want '+1'")
    try:
        s.open_file("a.txt")
        time.sleep(1)
        s.win.key("F7")
    except Fail as error:
        wrong.append(str(error))
    time.sleep(10)
    if marker.exists():
        wrong.append("a repository-configured program ran (the marker exists)")
    s.focus(3)
    if not s.shows(3, "") or not wait(lambda: s.chip() == "1 file", SEEN):
        wrong.append(
            f"binary-only: row {s.count(3)!r} chip {s.chip()!r}, want '' and '1 file'"
        )
    if not wait(lambda: s.listed() == [("M", "a.txt", "binary")], SEEN):
        wrong.append(f"binary-only list {s.listed()}, want [('M', 'a.txt', 'binary')]")
    check("D15", not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- window 5: the setting


def d12():
    wrong = []

    def off(s, _numbers):
        s.tabs(["repo"])
        time.sleep(SEEN + 1)
        if s.count(0) not in ("", None) or s.chip() is not None:
            wrong.append(f"change_counts false: row {s.count(0)!r} chip {s.chip()!r}")
        s.win.send(0, "less a.txt\n")
        time.sleep(2)
        if s.line("status-changes") is not None:
            wrong.append("change_counts false: a status count shows")
        s.win.send(0, "q")
        s.tool("Changes")
        if not wait(lambda: len(s.files()) == 8, SEEN):
            wrong.append(
                f"change_counts false: Changes lists {len(s.files())} files, want 8"
            )

    def ai_off(s, _numbers):
        s.tabs(["repo"])
        if not s.shows(0, REPO_COUNT):
            wrong.append(f"AI features off: row {s.count(0)!r}, want {REPO_COUNT!r}")

    with_counts(["D12"], make_repo, off, {"change_counts": False})
    with_counts(["D12"], make_repo, ai_off, {"post_ai": True})
    check("D12", not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- D17, D18: the tool's rows and tabs

CHANGE_ROW = 40
TOOL_TABS = ["Files", "Changes", "Recent", "Agents"]
INK = 30  # grey levels between a text pixel and its ground


def make_nested(hih):
    names = ("README.md", "src/limits.rs", "tests/routes.rs")
    repo = committed(hih / "nested", dict.fromkeys(names, "a\n"))
    for name in names:
        save(repo / name, "b\n")


def ink_rows(image, box):
    """The y positions, from the box's top, of the pixel rows of `box` that hold anything but their ground."""
    x, y, w, h = box
    crop = image[y : y + h, x : x + w]
    ground = np.median(crop[:, :4], axis=1, keepdims=True)
    return np.nonzero((np.abs(crop - ground) > INK).any(axis=1))[0]


def change_rows(s, image, theme):
    wrong = []
    rows = s.files()
    if len(rows) != 3:
        return [f"{theme}: {len(rows)} rows, want 3"]
    for number, row in enumerate(rows):
        x, y, w, h = row["box"]
        path = row.get("path")
        if h != CHANGE_ROW:
            wrong.append(f"{theme} {path}: row {h} high, want {CHANGE_ROW}")
        if number + 1 < len(rows):
            below = rows[number + 1]["box"][1]
            if below < y + h:
                wrong.append(f"{theme} {path}: the next row starts {y + h - below} px inside it")
            elif len(ink_rows(image, [x, y + h, w, below - y - h])) if below > y + h else False:
                wrong.append(f"{theme} {path}: text in the gap below it")
        found = ink_rows(image, row["box"])
        if any(line < 2 or line >= h - 2 for line in found):
            wrong.append(f"{theme} {path}: text reaches the row's edge (text rows {found.min()} to {found.max()} of {h})")
        if "/" in path and not (any(found < h * 0.4) and any(found > h * 0.6)):
            wrong.append(f"{theme} {path}: not two lines of text inside the row")
    return wrong


def tool_tabs(s, image, theme):
    wrong = []
    segments = sorted(s.segments(), key=lambda c: c["box"][0])
    labels = [c.get("label") for c in segments]
    if labels != TOOL_TABS:
        return [f"{theme}: tools switcher {labels}"]
    left, _, width, _ = s.win.landmark_box("tools-panel")
    start = segments[0]["box"][0] - 2
    end = segments[-1]["box"][0] + segments[-1]["box"][2] + 2
    before, after = start - left, left + width - end
    if before < 8 or after < 8:
        wrong.append(f"{theme}: the switcher keeps {before} px left and {after} px right of the panel, want 8 or more")
    elif abs(before - after) > 2:
        wrong.append(f"{theme}: the switcher is off centre ({before} px left, {after} px right)")
    for control in segments:
        x, y, w, h = control["box"]
        crop = image[y + 3 : y + h - 3, x + 1 : x + w - 1]
        ground = np.median(crop[:, :2])
        columns = np.nonzero((np.abs(crop - ground) > INK).any(axis=0))[0]
        if not len(columns):
            wrong.append(f"{theme} {control['label']}: no text")
            continue
        free = (int(columns.min()) + 1, w - 2 - int(columns.max()))
        if min(free) < 6:
            wrong.append(f"{theme} {control['label']}: text {free[0]} px and {free[1]} px from its segment's sides")
    return wrong


def d17_d18():
    wrong = {"D17": [], "D18": []}
    for theme in ("light", "dark"):

        def look(s, numbers, theme=theme):
            s.tabs(["nested"])
            s.tool("Changes")
            if not wait(lambda: len(s.files()) == 3, SEEN + 1):
                wrong["D17"].append(f"{theme}: Changes lists {len(s.files())} files, want 3")
            s.win.away()
            time.sleep(1.0)
            image = np.asarray(s.win.shot("tool"))[:, :, :3].astype(float).mean(axis=2)
            if "D17" in numbers:
                wrong["D17"] += change_rows(s, image, theme)
            if "D18" in numbers:
                wrong["D18"] += tool_tabs(s, image, theme)

        with_counts(["D17", "D18"], make_nested, look, {"theme": theme})
    for number in ("D17", "D18"):
        if number in chosen():
            check(number, not wrong[number], "; ".join(wrong[number][:8]))


def d19(s):
    wrong = []
    s.tabs(["repo", "repo-wt"])
    s.win.send(1, "less wt-new.txt\n")
    path = Path(s.win.config_path)
    settings = json.loads(path.read_text(encoding="utf-8"))

    # By the tab in front: both rows, and the count of the pane in front, on its chip or in the status line.
    chip, status = s.chip, lambda: (s.line("status-changes") or {}).get("text")
    for tab, place, text in ((0, chip, f"8 files {REPO_COUNT}"), (1, status, "+1")):

        def shown(place=place):
            return s.count(0) or "", s.count(1) or "", place()

        on = (REPO_COUNT, "+1", text)
        s.focus(tab)
        if not wait(lambda on=on, shown=shown: shown() == on, SEEN + 2):
            wrong.append(f"tab {tab} in front, at first: {shown()}, want {on}")
        for setting, want in ((False, ("", "", None)), (True, on)):
            save(path, json.dumps({**settings, "change_counts": setting}))
            if not wait(lambda want=want, shown=shown: shown() == want, SEEN):
                wrong.append(f"tab {tab} in front, change_counts {setting}: {shown()}, want {want}")
    check("D19", not wrong, "; ".join(wrong))


def main():
    if unknown := [number for number in sorted(ONLY) if number not in NAMES]:
        print(f"no such check: {', '.join(unknown)}; the checks are {', '.join(NAMES)}", file=sys.stderr)
        return 2
    if FAULT and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    with_counts(["D1", "D2", "D3", "D4", "D6", "D9"], make_repo, main_window)
    with_counts(["D5", "D10", "D11"], make_walk, walk_window)
    with_counts(["D7", "D8", "D16"], make_busy, busy_window)
    marker = Path(tempfile.mkdtemp(prefix="boltty-marker-")) / "ran"
    try:
        with_counts(
            ["D13", "D14", "D15"],
            lambda hih: make_hostile(hih, marker),
            lambda s, numbers: hostile_window(s, numbers, marker),
        )
    finally:
        shutil.rmtree(marker.parent, ignore_errors=True)
    if "D12" in chosen():
        d12()
    if {"D17", "D18"} & set(chosen()):
        d17_d18()
    with_counts(["D19"], make_repo, lambda s, numbers: guarded("D19", numbers, d19, s))
    for number in chosen():
        check(number, False, "not run")
    passed = all(results.get(n) for n in chosen())
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
