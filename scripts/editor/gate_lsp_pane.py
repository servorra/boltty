#!/usr/bin/env python3
"""Gates K1 to K14: the language server client in the editor pane (editor-plan.md section 12, K), in a real window,
with the fake language server (fake_lsp_server.py) set as Rust's server through the config's `language_servers`.

Usage: gate_lsp_pane.py [--app PATH] [--fault NAME] [--only K1|...|K14] [--keep]

Runs boltty (built with the control-faults feature) on a private Xvfb, 2000 x 1000 logical px, one terminal pane,
cursor blink off, with the window chrome gates' harness (chrome_harness.RealWindow: scratch HOME and XDG folders). The
corpus's proj/ (make_corpora.py) is copied to ~/HIH/proj; the pane's shell is sent `cd proj/src` and the file is
clicked in the Files tree, which follows the pane's folder. Each check starts its own window, with the fake on the
scenario the check names and its log in the check's folder (fake.log). Language servers run in the window process
(Y71), so "a new process" means a new descendant of the window's own process.

Record contract (settled with the pane's builder; W's names and fields are gate_pane.py's). Landmarks per editor slot:
  editor-text        W's, plus squiggles [[line, start, end, severity]] (0-based, severity "error"|"warning"|"info"|
                     "hint") and keys (+1 per key the pane takes)
  editor-marks       W's, its marks entries {"kind": "find"|"error"|"warning", "line": N (1-based), "top": device px}
  editor-bar         W's, plus problems {"error": N, "warning": M} (its text holds "1 error"), server (the chip's
                     state: "starting"|"ready"|"restarting"|"stopped"|"missing") and notice (contains, newest wins)
  editor-completion  the list: items (labels as shown, in order), selected (index)
  editor-hover       lines (plain text as drawn) and bold ([line, start, end] runs drawn bold, characters)
  editor-signature   label, and active (the text of the bold parameter)
  editor-error-card  message and source; buttons "Quick fix" and "Show in Problems"
  editor-rename      the rename field, a control of kind field in group editor-rename
  editor-lsp-notice  the once-per-language line under the tabs, text the sentence; buttons "Settings > Editor" and
                     an icon-button "Close"
  editor-server-card the chip's card: title and text; buttons "Look again" and "Settings > Editor", never "Install".
                     The chip is a control of kind editor-bar-item (24 high, as the bar's other items) in group
                     editor-bar labelled "Language server" (the maintainer, 2026-11-27: the rulebook's 32 px button does
                     not fit the 28 px bar).
  editor-problems    the drawer; editor-problem per row (index), text "<message>  <file> <line>:<column>", fields
                     file, line, column, message; each row a control of kind list-row in group editor-problems
  editor-code-actions the Ctrl+. menu; each action a control of kind menu-item in group editor-code-actions
Keys: Ctrl+Space completion, F8 next problem, F2 rename, F12 definition and Alt+Left back, Ctrl+Shift+M Problems,
Ctrl+. quick fix, Ctrl+K Ctrl+I hover, Ctrl+Shift+Space signature help, Ctrl+K S save all, Ctrl+S save.

Expected results, fixed before the run (main.rs is editor_fixture.py's: line 2 "    bta;", line 3
"    let one = proj::alpha_one();"; `basic` publishes the error "unknown name `bta`" at LSP 1:4-1:7 after each
didChange; positions below are the editor's, 1-based):
  K1 completion   basic: at the end of main.rs (Ctrl+End) "al" typed: within 2 s editor-completion's items are exactly
                  ["alpha_one", "alpha_two"] (the server's "beta" filtered out in Boltty); Enter: line 10 is exactly
                  "alpha_one" and the list is gone.
  K2 hover,       basic: cursor in alpha_one on line 3, Ctrl+K Ctrl+I: within 2 s editor-hover's non-empty lines are
     signature    exactly ["fn alpha_one()", "Returns one."], with "fn alpha_one()" drawn bold ([0, 0, 14] among bold)
                  and no "*" anywhere. At the end of the file "alpha_one(1, " typed: within 2 s editor-signature's
                  label is "alpha_one(first: u8, second: u8)" and active "second: u8".
  K3 diagnostics  basic: one character typed at the end of the file and taken back (Backspace): within 3 s
                  editor-text's squiggles are exactly [[1, 4, 7, "error"]], editor-marks holds a mark kind "error",
                  line 2, and editor-bar's problems are {"error": 1, "warning": 0} and its text holds "1 error". F8
                  (from the end of the file): the cursor is at [1, 4] and editor-error-card shows message
                  "unknown name `bta`" and source "fake-lsp".
  K4 rename       basic: cursor in alpha_one on line 3, F2, Ctrl+A, "first", Enter: within 3 s main.rs's line 3 is
                  "    let one = proj::first();", an unsaved editor-tab "lib.rs" exists, and lib.rs's line 2 (its tab
                  made active) is "pub fn first() -> u8 {"; main.rs's and lib.rs's bytes on disk are as before
                  (sha256) 2 s later; Ctrl+K S: within 3 s both files on disk hold "first" and no "alpha_one".
  K5 missing      Kotlin's command ["no-such-lsp-xyz"], a.kt opened: within 3 s editor-lsp-notice's text is exactly
     server       NOTICE_TEXT below; the chip (editor-bar-item "Language server") clicked: editor-server-card's text holds
                  "Boltty looked for no-such-lsp-xyz on PATH and did not find it.", a "Look again" button and no
                  control whose label holds "Install"; b.kt then opened (its tab active): no editor-lsp-notice drawn
                  for 2 s; no process was started under the window; a.kt's editor-text has spans (colours on).
  K6 crash        crash-on-hover: hover (Ctrl+K Ctrl+I) on line 3, then 20 letters typed at the end of the file: each
                  drawn in editor-text within 1 s and each key's frame-trace latency at most 50 ms; editor-bar's
                  server reads "restarting" at some point and "ready" within 3 s of the hover.
  K7 slow         slow: "al" typed at the end of the file, 0.3 s, then 20 spaces: each drawn and each key's latency at
                  most 50 ms; 4 s after the last key no editor-completion is drawn (the late answer was for an older
                  version).
  K8 format on    slow, editor_format_on_save true: "fn  x() {}" typed at the end of the file, Ctrl+S: main.rs on disk
     save         becomes exactly MAIN_RS + "fn  x() {}\\n" between 1.8 s and 3.5 s after the key (unformatted), and
                  editor-bar's notice holds "Formatting timed out".
  K9 definition   basic: cursor in alpha_one on line 3, F12: within 3 s lib.rs is the active tab with the cursor at
                  [2, 3] (the fake's answer, LSP line 2 character 3: the editor's 3:4), exactly one editor-pane drawn
                  and no editor-text box inside another;
                  Alt+Left: main.rs active again with the cursor where it was before F12.
  K10 problems    fixable (as basic, publishing the error only while line 2 holds "bta"): one character typed and
                  taken back, Ctrl+Shift+M: editor-problems drawn with exactly one editor-problem, text
                  "unknown name `bta`  main.rs 2:5"; a click on it puts the cursor at [1, 4]; line 2 then changed to
                  "    beta;" (Shift+End, typed): within 3 s no editor-problem is drawn; Ctrl+Shift+M closes the
                  drawer.
  K11 quick fix   basic: one character typed and taken back, F8, Ctrl+.: editor-code-actions lists exactly
                  "Replace with beta" and "Run fake.apply"; "Replace with beta" clicked: line 2 is "    beta;",
                  Ctrl+Z gives "    bta;" (one undo step); F8, Ctrl+., "Run fake.apply" clicked: within 3 s the fake's
                  log holds a message in, workspace/executeCommand with command "fake.apply", and no process other
                  than the server's was started under the window.
  K12 rename      basic: as K4, but the rename field is clicked before "first" is typed: main.rs's line 3 is
      clicked     "    let one = proj::first();"; Ctrl+End, "zz" typed then: within 2 s the editor shows "zz".
  K13 below a     basic: "al" typed at the end of main.rs, Enter, then F2, without a fold and with main folded: the
      fold        completion list and the rename field open 0 to 8 px below the cursor's row, and with the fold within
                  1 px of where they do without.
  K14 typed on    slow (each answer 3 s after its request): "a" typed at the end of main.rs, 1 s later "l", then nothing.
                  The answer to "a" is for an older text, so the server is asked once more, for column 2: within 9 s of
                  the "a" editor-completion's items are exactly alpha_one and alpha_two, and 1 s later the server's log
                  holds exactly two completion requests, at characters 1 and 2 of the last line.

Planted faults (BOLTTY_CONTROL_FAULT; each must fail exactly its check):
  completion-unfiltered K1, hover-raw-markdown K2, diag-off-by-one K3, rename-writes-disk K4, missing-silent K5,
  notice-every-file K5, crash-blocks K6, slow-blocks K7, format-waits-forever K8, definition-peeks K9,
  problems-stale K10, quickfix-runs-local K11, editor-popup-keeps-keyboard K11 (and K12 with --only K12),
  fold-popup-counts-lines K13, completion-asked-once K14

Prints one "PASS Kn name" or "FAIL Kn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). While the pane
has no language server client, every check fails with what it did not find.
"""

import hashlib
import json
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(REPO / "scripts/window-chrome"))
sys.path.insert(0, str(REPO / "scripts"))
sys.path.insert(0, str(HERE))
import chrome_harness
import editor_fixture
import make_corpora
from gate_work import work_folder

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(arg("--app", os.environ.get("BOLTTY_BIN", REPO / "target/release/boltty"))).resolve()
FAULT = arg("--fault")
ONLY = arg("--only")
KEEP = "--keep" in ARGS
WORK = work_folder("BOLTTY_LSP_PANE_WORK", "lsp-pane-k")
FAKE = HERE / "fake_lsp_server.py"
WIDE, TALL = 2000, 1000
MAIN_RS = editor_fixture.FILES["src/main.rs"]
LIB_RS = editor_fixture.FILES["src/lib.rs"]
NOTICE_TEXT = (
    "No language server for Kotlin, so no completions, errors or rename; colours, folding and the outline still "
    "work. Install no-such-lsp-xyz and put it on PATH, or set its command in Settings."
)
CONFIG = {
    "restore_layout": False,
    "new_window_panes": 1,
    "history": False,
    "animations": False,
    "cursor_blink": "off",
    "theme": "dark",
    # Files follows the pane's folder (proj/src) rather than listing the project from its top (grouping per project).
    "tab_groups": "none",
}
NAMES = {
    "K1": "completion",
    "K2": "hover-signature",
    "K3": "diagnostics",
    "K4": "rename",
    "K5": "missing-server",
    "K6": "crash",
    "K7": "slow",
    "K8": "format-on-save",
    "K9": "definition",
    "K10": "problems",
    "K11": "quick-fix",
    "K12": "rename-clicked",
    "K13": "below-a-fold",
    "K14": "typed-on",
}
FAULTS = {
    "completion-unfiltered": "K1",
    "hover-raw-markdown": "K2",
    "diag-off-by-one": "K3",
    "rename-writes-disk": "K4",
    "missing-silent": "K5",
    "notice-every-file": "K5",
    "crash-blocks": "K6",
    "slow-blocks": "K7",
    "format-waits-forever": "K8",
    "definition-peeks": "K9",
    "problems-stale": "K10",
    "quickfix-runs-local": "K11",
    "fold-popup-counts-lines": "K13",
    "completion-asked-once": "K14",
    "editor-popup-keeps-keyboard": "K11",
}
results = {}


class Fail(Exception):
    pass


def check(number, passed, why=""):
    results[number] = passed
    print(f"PASS {number} {NAMES[number]}" if passed else f"FAIL {number} {NAMES[number]}: {why}", flush=True)


# ---------------------------------------------------------------- the window and its record


WINDOWS = iter(range(1, 1000))


class Reader:
    """The control record read incrementally: the latest line of each landmark and screen, and every editor-bar line
    in order (K6 looks for a state the chip held only for a moment)."""

    def __init__(self, path):
        self.path, self.offset, self.partial = path, 0, b""
        self.landmarks, self.screens, self.bars = {}, {}, []

    def update(self):
        try:
            with self.path.open("rb") as stream:
                stream.seek(self.offset)
                data = stream.read()
        except OSError:
            return self
        self.offset += len(data)
        lines = (self.partial + data).split(b"\n")
        self.partial = lines.pop()
        for raw in lines:
            try:
                line = json.loads(raw)
            except ValueError:
                continue
            if line.get("record") == "landmark":
                self.landmarks[(line.get("name"), line.get("index", 0))] = line
                if line.get("name") == "editor-bar":
                    self.bars.append(line)
            elif line.get("record") == "screen":
                self.screens[line.get("screen")] = line
        return self


class Story:
    """One window with proj/ in ~/HIH and the fake as Rust's server on `scenario`, logging to fake.log."""

    def __init__(self, scenario="basic", servers=None, **config):
        chrome_harness.LOGICAL_W, chrome_harness.LOGICAL_H = WIDE, TALL
        self.folder = WORK / f"window-{next(WINDOWS)}"
        self.folder.mkdir(parents=True)
        self.log = self.folder / "fake.log"
        rust = {"command": [str(FAKE), "--scenario", scenario, "--log", str(self.log)], "root_markers": ["Cargo.toml"]}
        language_servers = {"rust": rust, **(servers or {})}
        self.win = chrome_harness.RealWindow(
            1, self.folder, APP, {**CONFIG, "language_servers": language_servers, **config}, FAULT, KEEP
        )
        self.reader = Reader(self.win.record_path)
        self.home = self.win.work / "home"
        self.proj = self.home / "HIH/proj"
        subprocess.run(["cp", "-a", str(make_corpora.corpora() / "proj"), str(self.proj)], check=True)
        self.window_pid = next(p.pid for p in self.win.procs if getattr(p, "args", [None])[0] == str(APP))
        self.before = descendants(self.window_pid)
        self.win.type("cd proj/src")
        self.win.key("Return")

    def close(self):
        self.win.close()

    def update(self):
        return self.reader.update()

    def lines_of(self, name):
        return {index: line for (each, index), line in self.update().landmarks.items() if each == name}

    def present(self, name):
        return next((line for _, line in sorted(self.lines_of(name).items()) if shown(line)), None)

    def drawn(self, name):
        return [line for _, line in sorted(self.lines_of(name).items()) if shown(line)]

    def text(self):
        return self.present("editor-text") or {}

    def bar(self):
        return self.present("editor-bar") or {}

    def controls(self):
        return (self.update().screens.get("main-window") or {}).get("controls", [])

    def control(self, label, kind=None, group=None):
        return next(
            (
                c
                for c in self.controls()
                if c["label"] == label and (kind is None or c["kind"] == kind) and (group is None or c.get("group") == group)
            ),
            None,
        )

    def click(self, box):
        x, y, w, h = box
        self.win.move(x + w // 2, y + h // 2)
        self.win.x("click", "1")
        time.sleep(0.3)

    def open(self, name):
        """Clicks `name` in the Files tree and waits for its tab to be active."""
        row = wait(lambda: self.control(name, "list-row"), 8)
        if row is None:
            raise Fail(f"no Files row {name!r} within 8 s")
        self.win.away()
        self.click(row["box"])
        if wait(lambda: self.active_tab(name), 4) is None:
            raise Fail(f"{name} clicked in the Files tree: no active editor tab {name!r} within 4 s")

    def active_tab(self, name):
        return next(
            (line for line in self.drawn("editor-tab") if line.get("text") == name and line.get("active")), None
        )

    def line(self, number):
        """Line `number` (1-based) as editor-text draws it, or None when it is not drawn."""
        area = self.text()
        index = number - 1 - area.get("first", 0)
        lines = area.get("lines") or []
        return lines[index] if 0 <= index < len(lines) else None

    def cursor(self):
        return (self.text().get("cursors") or [None])[-1]

    def go_to(self, line, column):
        """The cursor to 1-based line:column: Ctrl+G to the line (column 1), then Right."""
        self.win.key("ctrl+g")
        time.sleep(0.3)
        self.win.type(str(line))
        self.win.key("Return", "Home")
        if self.cursor() and self.cursor()[1] != 0:
            self.win.key("Home")
        for _ in range(column - 1):
            self.win.x("key", "Right")
        time.sleep(0.3)

    def touch(self):
        """One character typed at the end of the file and taken back: two didChange, the text as it was."""
        self.win.key("ctrl+End")
        self.win.type("z")
        time.sleep(0.2)
        self.win.key("BackSpace")
        time.sleep(0.3)

    def log_in(self):
        """The messages the fake read."""
        if not self.log.exists():
            return []
        out = []
        for raw in self.log.read_text(encoding="utf-8").splitlines():
            try:
                line = json.loads(raw)
            except ValueError:
                continue
            if line.get("dir") == "in" and "msg" in line:
                out.append(line["msg"])
        return out

    def new_processes(self):
        """Processes under the window that were not there when the story started."""
        return sorted(descendants(self.window_pid) - self.before)

    def latencies_since(self, seen):
        """{key id: ms} from the frame trace's latency rows after row `seen`."""
        out = {}
        trace = self.win.work / "frames.csv"
        rows = trace.read_text().splitlines() if trace.exists() else []
        for row in rows[seen:]:
            if row.startswith("latency,"):
                fields = row.split(",")
                out[fields[1]] = int(fields[4]) / 1000
        return out

    def trace_rows(self):
        trace = self.win.work / "frames.csv"
        return len(trace.read_text().splitlines()) if trace.exists() else 0


def shown(line):
    return bool(line) and any(line.get("box") or [0, 0, 0, 0])


def wait(condition, timeout=4.0, step=0.05):
    deadline = time.monotonic() + timeout
    while True:
        value = condition()
        if value:
            return value
        if time.monotonic() >= deadline:
            return None
        time.sleep(step)


def descendants(pid):
    """Every process below `pid`, from /proc (zombies left out)."""
    children = {}
    for entry in Path("/proc").iterdir():
        if not entry.name.isdigit():
            continue
        try:
            stat = (entry / "stat").read_text()
        except OSError:
            continue
        rest = stat.rsplit(")", 1)[-1].split()
        if len(rest) > 2 and rest[0] != "Z":
            children.setdefault(int(rest[1]), []).append(int(entry.name))
    found, todo = set(), [pid]
    while todo:
        for child in children.get(todo.pop(), []):
            if child not in found:
                found.add(child)
                todo.append(child)
    return found


def command_line(pid):
    try:
        return Path(f"/proc/{pid}/cmdline").read_bytes().replace(b"\0", b" ").decode(errors="replace").strip()
    except OSError:
        return "?"


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def typed_keys(story, keys, wrong, what):
    """Types `keys` one by one at the end of the file; each must show in editor-text within 1 s, and each key's
    frame-trace latency must be at most 50 ms."""
    seen = story.trace_rows()
    story.win.key("ctrl+End")
    missing = []
    for key in keys:
        before = story.text().get("keys", 0)
        story.win.x("key", key)
        if not wait(lambda before=before: story.text().get("keys", 0) > before, 1, 0.002):
            missing.append(key)
    time.sleep(0.5)
    latencies = story.latencies_since(seen)
    slow = sorted(ms for ms in latencies.values() if ms > 50)
    if missing:
        wrong.append(f"{what}: {len(missing)} of {len(keys)} keys not taken within 1 s")
    if len(latencies) < len(keys) or slow:
        wrong.append(
            f"{what}: {len(latencies)} keys in the frame trace (want {len(keys)}), {len(slow)} over 50 ms "
            f"({', '.join(f'{ms:.0f} ms' for ms in slow[:5])})"
        )


def run(number, body, **story):
    wrong = []
    s = None
    try:
        s = Story(**story)
        body(s, wrong)
    except (Fail, chrome_harness.Fail, KeyError, IndexError, TypeError, ValueError, OSError,
            subprocess.CalledProcessError, make_corpora.CorporaError) as error:
        wrong.append(f"{type(error).__name__}: {error}")
    finally:
        if s is not None:
            s.close()
    check(number, not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- the checks


def k1(s, wrong):
    s.open("main.rs")
    s.win.key("ctrl+End")
    s.win.type("al")
    items = wait(lambda: (s.present("editor-completion") or {}).get("items"), 2)
    if items != ["alpha_one", "alpha_two"]:
        raise Fail(f"completion items {items}, want ['alpha_one', 'alpha_two']")
    s.win.key("Return")
    if not wait(lambda: s.line(10) == "alpha_one" and s.present("editor-completion") is None, 2):
        wrong.append(f"after Enter: line 10 {s.line(10)!r}, list drawn {s.present('editor-completion') is not None}")


def k2(s, wrong):
    s.open("main.rs")
    s.go_to(3, 23)
    s.win.key("ctrl+k", "ctrl+i")
    hover = wait(lambda: s.present("editor-hover"), 2)
    if hover is None:
        raise Fail("no editor-hover within 2 s of Ctrl+K Ctrl+I")
    lines = [line for line in hover.get("lines") or [] if line.strip()]
    if lines != ["fn alpha_one()", "Returns one."]:
        wrong.append(f"hover lines {lines}")
    if [0, 0, 14] not in (hover.get("bold") or []):
        wrong.append(f"hover bold {hover.get('bold')}, want [0, 0, 14] among them")
    if any("*" in line for line in hover.get("lines") or []):
        wrong.append("a '*' is drawn in the hover")
    s.win.key("Escape", "ctrl+End")
    s.win.type("alpha_one(1, ")
    signature = wait(lambda: s.present("editor-signature"), 2)
    if signature is None:
        wrong.append("no editor-signature within 2 s of 'alpha_one(1, '")
    elif (signature.get("label"), signature.get("active")) != ("alpha_one(first: u8, second: u8)", "second: u8"):
        wrong.append(f"signature {signature.get('label')!r} active {signature.get('active')!r}")


def k3(s, wrong):
    s.open("main.rs")
    s.touch()
    if not wait(lambda: s.text().get("squiggles") == [[1, 4, 7, "error"]], 3):
        raise Fail(f"squiggles {s.text().get('squiggles')}, want [[1, 4, 7, 'error']]")
    marks = (s.present("editor-marks") or {}).get("marks") or []
    if not any(m.get("kind") == "error" and m.get("line") == 2 for m in marks):
        wrong.append(f"marks {marks}, want an error mark on line 2")
    bar = s.bar()
    if bar.get("problems") != {"error": 1, "warning": 0} or "1 error" not in (bar.get("text") or ""):
        wrong.append(f"editor bar problems {bar.get('problems')}, text {bar.get('text')!r}")
    s.win.key("ctrl+End", "F8")
    if not wait(lambda: s.cursor() == [1, 4], 2):
        wrong.append(f"F8: cursor {s.cursor()}, want [1, 4]")
    card = wait(lambda: s.present("editor-error-card"), 2)
    if card is None or (card.get("message"), card.get("source")) != ("unknown name `bta`", "fake-lsp"):
        wrong.append(f"error card {card and (card.get('message'), card.get('source'))}")


def k4(s, wrong):
    main, lib = s.proj / "src/main.rs", s.proj / "src/lib.rs"
    sums = (sha(main), sha(lib))
    s.open("main.rs")
    s.go_to(3, 23)
    s.win.key("F2")
    if wait(lambda: s.present("editor-rename"), 2) is None:
        raise Fail("no editor-rename field within 2 s of F2")
    s.win.key("ctrl+a")
    s.win.type("first")
    s.win.key("Return")
    if not wait(lambda: s.line(3) == "    let one = proj::first();", 3):
        wrong.append(f"main.rs line 3 {s.line(3)!r}")
    tab = wait(lambda: next((t for t in s.drawn("editor-tab") if t.get("text") == "lib.rs"), None), 3)
    if tab is None or not tab.get("unsaved"):
        wrong.append(f"lib.rs tab {tab}, want an unsaved tab")
    else:
        s.click(tab["box"])
        if not wait(lambda: s.active_tab("lib.rs") and s.line(2) == "pub fn first() -> u8 {", 2):
            wrong.append(f"lib.rs line 2 {s.line(2)!r}")
    time.sleep(2)
    if (sha(main), sha(lib)) != sums:
        wrong.append("a file on disk changed before saving")
    s.win.key("ctrl+k", "s")

    def saved():
        texts = main.read_text(), lib.read_text()
        return all("first" in t and "alpha_one" not in t for t in texts)

    if not wait(saved, 3):
        wrong.append("Ctrl+K S: main.rs and lib.rs on disk do not both hold the rename")


def k5(s, wrong):
    (s.proj / "src/a.kt").write_text("fun main() {\n    val x = 1\n}\n")
    (s.proj / "src/b.kt").write_text("fun other() = 2\n")
    s.open("a.kt")
    notice = wait(lambda: s.present("editor-lsp-notice"), 3)
    if notice is None or notice.get("text") != NOTICE_TEXT:
        wrong.append(f"notice {notice and notice.get('text')!r}")
    if not s.text().get("spans"):
        wrong.append("a.kt is drawn without colours")
    chip = wait(lambda: s.control("Language server", "editor-bar-item", "editor-bar"), 2)
    if chip is None:
        wrong.append("no Language server chip in the editor bar")
    else:
        s.click(chip["box"])
        card = wait(lambda: s.present("editor-server-card"), 2)
        text = (card or {}).get("text") or ""
        if "Boltty looked for no-such-lsp-xyz on PATH and did not find it." not in text:
            wrong.append(f"server card text {text!r}")
        if s.control("Look again") is None:
            wrong.append("no Look again button")
        if any("Install" in c["label"] for c in s.controls()):
            wrong.append("a control offers to install")
        s.win.key("Escape")
    s.open("b.kt")
    time.sleep(2)
    if s.present("editor-lsp-notice") is not None:
        wrong.append("the notice is drawn again for the second Kotlin file")
    started = s.new_processes()
    if started:
        wrong.append(f"processes started under the window: {[command_line(p) for p in started]}")


def k6(s, wrong):
    s.open("main.rs")
    s.go_to(3, 23)
    hovered = time.monotonic()
    s.win.key("ctrl+k", "ctrl+i")
    typed_keys(s, list("abcdefghijklmnopqrst"), wrong, "while the server restarts")
    if not wait(lambda: s.bar().get("server") == "ready" and time.monotonic() - hovered <= 3.5, 3):
        wrong.append(f"the chip reads {s.bar().get('server')!r} 3 s after the hover, want 'ready'")
    states = [line.get("server") for line in s.update().bars]
    if "restarting" not in states:
        wrong.append(f"the chip never read 'restarting' (states {sorted(set(map(str, states)))})")


def k7(s, wrong):
    s.open("main.rs")
    s.win.key("ctrl+End")
    s.win.type("al")
    time.sleep(0.3)
    typed_keys(s, ["space"] * 20, wrong, "while completion waits")
    time.sleep(4)
    if s.present("editor-completion") is not None:
        wrong.append(f"a completion list is drawn 4 s later: {(s.present('editor-completion') or {}).get('items')}")


def k8(s, wrong):
    main = s.proj / "src/main.rs"
    s.open("main.rs")
    s.win.key("ctrl+End")
    s.win.type("fn  x() {}")
    time.sleep(0.5)
    want = MAIN_RS + "fn  x() {}\n"
    pressed = time.monotonic()
    s.win.key("ctrl+s")
    if not wait(lambda: main.read_text() == want, 6, 0.02):
        raise Fail(f"main.rs on disk is not the unformatted text within 6 s: {main.read_text()[-40:]!r}")
    took = time.monotonic() - pressed
    if not 1.8 <= took <= 3.5:
        wrong.append(f"saved {took:.2f} s after Ctrl+S, want 1.8 to 3.5 s")
    if "Formatting timed out" not in (s.bar().get("notice") or ""):
        wrong.append(f"editor bar notice {s.bar().get('notice')!r}")


def k9(s, wrong):
    s.open("main.rs")
    s.go_to(3, 23)
    before = s.cursor()
    s.win.key("F12")
    if not wait(lambda: s.active_tab("lib.rs") and s.cursor() == [2, 3], 3):
        wrong.append(f"F12: lib.rs active {bool(s.active_tab('lib.rs'))}, cursor {s.cursor()}, want [2, 3]")
    panes = s.drawn("editor-pane")
    texts = [t.get("box") for t in s.drawn("editor-text")]

    def inside(a, b):
        return a != b and b[0] <= a[0] and b[1] <= a[1] and a[0] + a[2] <= b[0] + b[2] and a[1] + a[3] <= b[1] + b[3]

    if len(panes) != 1 or any(inside(a, b) for a in texts for b in texts):
        wrong.append(f"{len(panes)} editor panes drawn, editor-text boxes {texts}: the definition opened nested")
    s.win.key("alt+Left")
    if not wait(lambda: s.active_tab("main.rs") and s.cursor() == before, 3):
        wrong.append(f"Alt+Left: main.rs active {bool(s.active_tab('main.rs'))}, cursor {s.cursor()}, want {before}")


def k10(s, wrong):
    s.open("main.rs")
    s.touch()
    s.win.key("ctrl+shift+m")
    rows = wait(lambda: s.present("editor-problems") and s.drawn("editor-problem"), 3)
    texts = [row.get("text") for row in rows or []]
    if texts != ["unknown name `bta`  main.rs 2:5"]:
        raise Fail(f"Problems rows {texts}")
    s.click(rows[0]["box"])
    if not wait(lambda: s.cursor() == [1, 4], 2):
        wrong.append(f"a click on the row: cursor {s.cursor()}, want [1, 4]")
    s.go_to(2, 1)
    s.win.key("shift+End")
    s.win.type("    beta;")
    if not wait(lambda: s.line(2) == "    beta;" and not s.drawn("editor-problem"), 3):
        wrong.append(f"line 2 {s.line(2)!r}; Problems rows after the fix {[r.get('text') for r in s.drawn('editor-problem')]}")
    s.win.key("ctrl+shift+m")
    if not wait(lambda: s.present("editor-problems") is None, 2):
        wrong.append("Ctrl+Shift+M did not close the drawer")


def k11(s, wrong):
    s.open("main.rs")
    s.touch()
    if not wait(lambda: s.text().get("squiggles"), 3):
        raise Fail("no diagnostic within 3 s of an edit")
    s.win.key("ctrl+End", "F8")
    s.win.key("ctrl+period")

    def actions():
        return [c["label"] for c in s.controls() if c.get("group") == "editor-code-actions" and c["kind"] == "menu-item"]

    listed = wait(actions, 2)
    if listed != ["Replace with beta", "Run fake.apply"]:
        raise Fail(f"Ctrl+. lists {listed}")
    s.click(s.control("Replace with beta", "menu-item")["box"])
    if not wait(lambda: s.line(2) == "    beta;", 2):
        wrong.append(f"Replace with beta: line 2 {s.line(2)!r}")
    s.win.key("ctrl+z")
    if not wait(lambda: s.line(2) == "    bta;", 2):
        wrong.append(f"one Ctrl+Z: line 2 {s.line(2)!r}, want '    bta;'")
    if not wait(lambda: s.text().get("squiggles"), 3):
        wrong.append("no diagnostic again after the undo")
    s.win.key("ctrl+End", "F8", "ctrl+period")
    item = wait(lambda: s.control("Run fake.apply", "menu-item"), 2)
    if item is None:
        raise Fail("the second Ctrl+. lists no Run fake.apply")
    server_pids = set(s.new_processes())
    s.click(item["box"])

    def sent():
        return any(
            m.get("method") == "workspace/executeCommand" and (m.get("params") or {}).get("command") == "fake.apply"
            for m in s.log_in()
        )

    if not wait(sent, 3):
        wrong.append("the fake's log holds no workspace/executeCommand fake.apply")
    time.sleep(0.5)
    started = [p for p in s.new_processes() if p not in server_pids and str(FAKE) not in command_line(p)]
    if started:
        wrong.append(f"processes started under the window: {[command_line(p) for p in started]}")


def k12(s, wrong):
    s.open("main.rs")
    s.go_to(3, 23)
    s.win.key("F2")
    if wait(lambda: s.present("editor-rename"), 2) is None:
        raise Fail("no editor-rename field within 2 s of F2")
    s.click(s.control("Rename", "field")["box"])
    s.win.key("ctrl+a")
    s.win.type("first")
    s.win.key("Return")
    if not wait(lambda: s.line(3) == "    let one = proj::first();", 3):
        raise Fail(f"main.rs line 3 {s.line(3)!r}")
    time.sleep(0.5)
    s.win.key("ctrl+End")
    s.win.type("zz")
    if not wait(lambda: any("zz" in line for line in s.text().get("lines") or []), 2):
        wrong.append("typed after the rename: not in the editor")


def k13(s, wrong):
    def gap(name):
        """From the bottom of the cursor's row to the top of the landmark `name`, in px."""
        box = (wait(lambda: s.present(name), 3) or {}).get("box")
        if box is None:
            raise Fail(f"{name} did not open (folded {folded})")
        area = s.text()
        line = area["cursors"][-1][0] - area["first"]
        # The rows drawn are fewer than the lines above a fold, so the cursor's row is found from the file's last.
        row = area["row_tops"][-1] if line >= len(area["row_tops"]) or folded else area["row_tops"][line]
        return round(box[1] - (area["box"][1] + row + area["line_height"]))

    s.open("main.rs")
    # Typed before the server is ready, "al" asks nobody for a list.
    if not wait(lambda: s.bar().get("server") == "ready", 15):
        raise Fail(f"the language server is {s.bar().get('server')!r}")
    gaps = {}
    for folded in (False, True):
        if folded:
            s.go_to(1, 1)
            s.win.key("ctrl+shift+bracketleft")
            if not wait(lambda: len(s.text().get("lines") or []) <= 2, 3):
                raise Fail("main did not fold")
        s.win.key("ctrl+End")
        s.win.type("al")
        completion = gap("editor-completion")
        s.win.key("Return")
        time.sleep(0.5)
        s.win.key("F2")
        gaps[folded] = (completion, gap("editor-rename"))
        s.win.key("Escape", *["BackSpace"] * len("alpha_one"))
        time.sleep(0.4)
    for place, name in enumerate(("completion", "rename")):
        if not 0 <= gaps[False][place] <= 8:
            wrong.append(f"the {name} box opens {gaps[False][place]} px below the cursor's row without a fold")
        if abs(gaps[True][place] - gaps[False][place]) > 1:
            wrong.append(f"the {name} box is {gaps[True][place]} px below the row under a fold, {gaps[False][place]} without")


def k14(s, wrong):
    s.open("main.rs")
    if not wait(lambda: s.bar().get("server") == "ready", 15):
        raise Fail(f"the language server is {s.bar().get('server')!r}")
    s.win.key("ctrl+End")
    time.sleep(0.5)
    before = time.monotonic()
    s.win.type("a")
    time.sleep(1)
    s.win.type("l")
    want = ["alpha_one", "alpha_two"]
    items = wait(lambda: (s.present("editor-completion") or {}).get("items"), before + 9 - time.monotonic())
    if items != want:
        wrong.append(f"completion items {items} 9 s after the first letter, want {want}")
    time.sleep(1)
    asked = [m["params"]["position"] for m in s.log_in() if m.get("method") == "textDocument/completion"]
    if [place["character"] for place in asked] != [1, 2] or len({place["line"] for place in asked}) != 1:
        wrong.append(f"the server was asked at {asked}, want characters 1 and 2 of one line")


KOTLIN = {"kotlin": {"command": ["no-such-lsp-xyz"], "root_markers": ["build.gradle.kts"]}}
CHECKS = {
    "K1": lambda: run("K1", k1),
    "K2": lambda: run("K2", k2),
    "K3": lambda: run("K3", k3),
    "K4": lambda: run("K4", k4),
    "K5": lambda: run("K5", k5, servers=KOTLIN),
    "K6": lambda: run("K6", k6, scenario="crash-on-hover"),
    "K7": lambda: run("K7", k7, scenario="slow"),
    "K8": lambda: run("K8", k8, scenario="slow", editor_format_on_save=True),
    "K9": lambda: run("K9", k9),
    "K10": lambda: run("K10", k10, scenario="fixable"),
    "K11": lambda: run("K11", k11),
    "K12": lambda: run("K12", k12),
    "K13": lambda: run("K13", k13),
    "K14": lambda: run("K14", k14, scenario="slow"),
}


def main():
    if FAULT is not None and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    if not APP.is_file():
        print(f"FAIL: no boltty at {APP}")
        return 1
    chosen = [ONLY] if ONLY else ([FAULTS[FAULT]] if FAULT else list(CHECKS))
    WORK.mkdir(mode=0o700, parents=True, exist_ok=True)
    try:
        for number in chosen:
            CHECKS[number]()
    finally:
        if not KEEP:
            shutil.rmtree(WORK, ignore_errors=True)
    passed = all(results.get(number) for number in chosen)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
