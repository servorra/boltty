#!/usr/bin/env python3
"""Gates R1 to R8: an agent's change under review in the editor (editor-plan.md sections 2, 10 and 12, step R).

Usage: gate_review.py [--app PATH] [--only R1|...|R8] [--fault NAME] [--keep]

Windows: boltty-gpui (--app, else $BOLTTY_GPUI_BIN, else target/release/boltty-gpui, built with control-faults) in the
side tabs harness (scripts/side-tabs/side_window.py) at scale 1, tools panel on. The corpus's proj/ (make_corpora.py)
is copied to ~/HIH/proj. The agent is the fake ACP agent (scripts/agent-view/fake_acp_agent.py) started on the first
pane by the owner API (agent_tool_set "Fake ACP", then agent_start with cwd ~/HIH/proj and the scenario), and given
the prompt "Fix it". Its scenarios: ask-edit (two edits, main.rs line 2 `    bta;` -> `    beta;` and lib.rs line 8
`    2` -> `    20`, each with a permission left open at once; an allowed edit is written by the agent) and
edit-then-report (main.rs written by the agent, then reported as a completed edit with no permission). README.md in
scripts/agent-view has both.

How a review is answered (the plan's reading, R step): accepting a hunk puts its new lines into the buffer as one undo
step; rejecting leaves the buffer. Once every hunk of a permission's diff is decided, Boltty answers that permission
through the same path as the Blocks card: its allow option (kind allow_once) when all were accepted, its reject option
(reject_once) otherwise. An allowed agent then writes the file itself. Nothing reaches the disk from Boltty until the
user saves.

Record contract (to go into scripts/window-chrome/RECORD.md):
  "Review N changes"   a "button" control in the agent's Blocks pane while the agent has edits under review (N
                       their files' hunks); clicking it opens the first file in the editor beside the pane.
  editor-review-bar    (W's name) the review bar, 36 high, "text" "<agent> proposed N edits in M files" and the
                       field "position": "Edit 1 of 2", "1 accepted · 1 waiting", "1 stale · 1 waiting" and the like.
                       Its buttons: "Reject all", and "Accept all" or, with a stale hunk, "Accept all others".
  editor-hunk          (W's name) one per hunk of the active file, index in file order, the 28 px band; fields
                       "file" (the path as shown, ~/...), "state" (waiting, accepted, rejected or stale), "focused"
                       (the band has the keyboard), "old" and "new" (the hunk's lines). Its buttons "Accept" and
                       "Reject" are "button-small" controls in group "editor-hunk-<index>"; a stale hunk's Accept is
                       disabled.
  editor-notice        (W's) the file-changed bar: text "The file changed on disk." with buttons "Reload" and
                       "Keep mine"; after Keep mine, a save that would overwrite the other writer's bytes is refused
                       with the text "The file changed on disk: Reload to take it, or save again after Reload.".
  keys                 F7 and Shift+F7 go to the next and previous hunk (across the review's files) and give its band
                       the keyboard; Enter there accepts, Esc rejects; any other key goes to the text.

Expected results, fixed before the run (seconds are the longest wait):
  R1 bands       ask-edit, the review opened (R2's click): within 3 s the editor shows ~/HIH/proj/src/main.rs with one
                 editor-hunk, old ["    bta;"], new ["    beta;"], state waiting, and the review bar's text "Fake ACP
                 proposed 2 edits in 2 files", position "Edit 1 of 2".
  R2 offered     ask-edit: within 5 s of both permissions being open the Blocks pane lists the button "Review 2
                 changes"; a click on it opens the editor (R1).
  R3 keys        in R1's editor: Enter while the text has the keyboard inserts a line break (Ctrl+Home, Enter:
                 line 1 is ""), the hunk stays waiting and the fake's log has no permission response; Ctrl+Z. F7: hunk 0 focused. "q" typed:
                 line 1 is "qfn main() {", the hunk still waiting and no response; Ctrl+Z, F7. Enter: hunk 0 accepted;
                 within 3 s the log has the response allow_once for e1's permission and, the agent having written
                 the file, main.rs's tab is not unsaved and its line 2 is "    beta;". F7: the editor shows
                 ~/HIH/proj/src/lib.rs with its hunk focused; Esc: rejected, the log has reject_once for e2 within 3 s,
                 lib.rs's line 8 on disk and in the buffer stays "    2", and the bar's position is "1 accepted · 1
                 rejected".
  R4 on-disk     edit-then-report: within 5 s "Review 1 change"; opened, main.rs's line 2 is "    beta;" (the disk's)
                 with one hunk old ["    bta;"], new ["    beta;"], state waiting. Reject (its button): line 2 is
                 "    bta;", the tab unsaved, the disk still "    beta;"; Ctrl+S: the disk's line 2 is "    bta;".
  R5 stale       ask-edit, R1's editor: a click on line 2 and "x" typed: within 2 s hunk 0's state is stale, its Accept
                 control disabled, and the bar has "Accept all others" and position "1 stale · 1 waiting".
  R6 post-ai     ask-edit, R1's editor, then owner v4 post_ai {enabled: true}: within 2 s no "Review 2 changes"
                 button, no editor-review-bar or editor-hunk drawn; the editor still shows main.rs.
  R7 reload      shell `cd ~/HIH/proj`, keep.txt clicked in Files (clean): the file rewritten on disk to "kept\\n" by
                 the gate: within 1.5 s editor-text's line 1 is "kept", and no editor-notice text.
  R8 conflict    keep.txt open and "x" typed (unsaved), then rewritten on disk to "other\\n": within 1.5 s the notice
                 is "The file changed on disk." with buttons Reload and Keep mine; Keep mine, then Ctrl+S: the disk
                 stays "other\\n" and the notice reads the refusal; Reload: line 1 "other", the tab not unsaved.

Prints one "PASS Rn name" or "FAIL Rn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted faults
(BOLTTY_CONTROL_FAULT), each must fail exactly its check:
  hunk-band-missing R1   review-not-offered R2   enter-in-text-accepts R3   reject-writes-disk R4
  stale-accepts R5       postai-review R6        no-reload R7               save-over-conflict R8
"""

import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(REPO / "scripts/side-tabs"))
sys.path.insert(0, str(REPO / "scripts/window-chrome"))
import make_corpora  # noqa: E402
from side_window import SideWindow  # noqa: E402
from chrome_harness import Fail, until  # noqa: E402

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(arg("--app", os.environ.get("BOLTTY_GPUI_BIN", REPO / "target/release/boltty-gpui"))).resolve()
FAULT = arg("--fault")
ONLY = arg("--only")
KEEP = "--keep" in ARGS
PYTHON = "/usr/bin/python3"
FAKE = REPO / "scripts/agent-view/fake_acp_agent.py"
TOOL = "Fake ACP"
CONFIG = {"tools_panel": "on", "restore_layout": False, "cursor_blink": "off"}
MAIN = "~/HIH/proj/src/main.rs"
LIB = "~/HIH/proj/src/lib.rs"

NAMES = {
    "R1": "bands",
    "R2": "offered",
    "R3": "keys",
    "R4": "on-disk",
    "R5": "stale",
    "R6": "post-ai",
    "R7": "reload",
    "R8": "conflict",
}
FAULTS = {
    "hunk-band-missing": "R1",
    "review-not-offered": "R2",
    "enter-in-text-accepts": "R3",
    "reject-writes-disk": "R4",
    "stale-accepts": "R5",
    "postai-review": "R6",
    "no-reload": "R7",
    "save-over-conflict": "R8",
}
results = {}


def check(number, passed, why=""):
    if number in results:
        return
    results[number] = bool(passed)
    print(f"PASS {number} {NAMES[number]}" if passed else f"FAIL {number} {NAMES[number]}: {why}", flush=True)


def wait(test, seconds, step=0.15):
    deadline = time.monotonic() + seconds
    while True:
        value = test()
        if value or time.monotonic() >= deadline:
            return value
        time.sleep(step)


def drawn(line):
    return bool(line) and line.get("box") not in (None, [0, 0, 0, 0])


class Session:
    """A window with ~/HIH/proj and, when `scenario` is given, the fake agent on its first pane."""

    def __init__(self, scenario=None):
        corpora = make_corpora.corpora()
        self.work = Path(tempfile.mkdtemp(prefix="boltty-review-"))
        self.log = self.work / "fake.log"
        self.win = SideWindow(self.work, APP, CONFIG, fault=FAULT,
                              extra_env={"SHELL": "/bin/bash", "PATH": "/usr/bin:/bin"}, keep=KEEP)
        until(lambda: self.win.screen("main-window"), "the window draws", 20)
        self.proj = self.win.work / "home/HIH/proj"
        subprocess.run(["cp", "-a", str(corpora / "proj"), str(self.proj)], check=True)
        time.sleep(1)
        if scenario:
            pane = self.win.pane_of(0)
            owner = self.win.owner
            owner.call(3, "agent_tool_set", tab_id=pane, name=TOOL)
            argv = [PYTHON, str(FAKE), "--scenario", scenario, "--log", str(self.log)]
            owner.call(4, "agent_start", tab_id=pane, argv=argv, cwd=str(self.proj))
            time.sleep(1)
            owner.call(4, "agent_prompt", tab_id=pane, text="Fix it")

    def close(self):
        try:
            self.win.close()
        finally:
            if not KEEP:
                shutil.rmtree(self.work, ignore_errors=True)

    # the record

    def line(self, name, index=0):
        return self.win.landmark_lines(name).get(index) or {}

    def control(self, label, kind=None):
        return next((c for c in self.win.controls() if c.get("label") == label
                     and (kind is None or c.get("kind") == kind)), None)

    def hunks(self):
        lines = self.win.landmark_lines("editor-hunk")
        return [lines[i] for i in sorted(lines) if drawn(lines[i])]

    def text_line(self, number):
        text = self.line("editor-text")
        lines = text.get("lines") or []
        index = number - 1 - text.get("first", 0)
        return lines[index] if 0 <= index < len(lines) else None

    def path(self):
        return self.line("editor-pane").get("path")

    def tab_unsaved(self, path):
        return next((l.get("unsaved") for l in self.win.landmark_lines("editor-tab").values()
                     if drawn(l) and l.get("path") == path), None)

    def bar(self):
        line = self.line("editor-review-bar")
        return line if drawn(line) else {}

    # the fake agent's log

    def responses(self):
        if not self.log.exists():
            return []
        lines = []
        for raw in self.log.read_text(encoding="utf-8", errors="replace").splitlines():
            try:
                lines.append(json.loads(raw))
            except ValueError:
                continue
        asked = {l["msg"]["id"]: l["msg"]["params"]["toolCall"]["toolCallId"] for l in lines
                 if l.get("dir") == "out" and l.get("msg", {}).get("method") == "session/request_permission"}
        out = []
        for l in lines:
            msg = l.get("msg", {})
            if l.get("dir") == "in" and "method" not in msg and msg.get("id") in asked:
                outcome = (msg.get("result") or {}).get("outcome") or {}
                out.append((asked[msg["id"]], outcome.get("optionId")))
        return out

    def asks_open(self):
        if not self.log.exists():
            return 0
        return self.log.read_text(errors="replace").count('"session/request_permission"')

    # actions

    def open_review(self, label):
        button = wait(lambda: self.control(label, "button"), 5)
        if button is None:
            raise Fail(f"no button {label!r} within 5 s")
        self.win.click_box(button["box"])
        if not wait(lambda: self.path() == MAIN, 3):
            raise Fail(f"the review did not open {MAIN} within 3 s (editor path {self.path()!r})")


def session_check(numbers, scenario, run):
    session = None
    try:
        session = Session(scenario)
        run(session)
    except (Fail, KeyError, IndexError, TypeError, ValueError, OSError, subprocess.CalledProcessError,
            make_corpora.CorporaError) as error:
        for number in numbers:
            check(number, False, f"stopped: {error}")
    finally:
        if session is not None:
            session.close()


# ---------------------------------------------------------------- the checks


def r1_r2_r3(s):
    wrong2 = []
    if not wait(lambda: s.asks_open() >= 2, 8):
        wrong2.append("the fake opened fewer than 2 permissions within 8 s")
    button = wait(lambda: s.control("Review 2 changes", "button"), 5)
    if button is None:
        check("R2", False, "; ".join(wrong2 + ["no 'Review 2 changes' button within 5 s"]))
        check("R1", False, "the review could not be opened")
        check("R3", False, "the review could not be opened")
        return
    s.win.click_box(button["box"])
    opened = wait(lambda: s.path() == MAIN, 3)
    check("R2", opened and not wrong2, "; ".join(wrong2 + ([] if opened else [f"editor path {s.path()!r}"])))
    wrong = []
    hunks = wait(lambda: s.hunks(), 3) or []
    want = {"old": ["    bta;"], "new": ["    beta;"], "state": "waiting", "file": MAIN}
    if len(hunks) != 1 or any(hunks[0].get(k) != v for k, v in want.items()):
        wrong.append(f"hunks {hunks}, want one {want}")
    bar = s.bar()
    if bar.get("text") != "Fake ACP proposed 2 edits in 2 files" or bar.get("position") != "Edit 1 of 2":
        wrong.append(f"review bar {bar.get('text')!r} / {bar.get('position')!r}")
    check("R1", not wrong, "; ".join(wrong))
    if "R3" not in chosen():
        return
    wrong = []
    s.win.key("ctrl+Home", "Return")
    time.sleep(0.6)
    # Enter at line 1, column 1 puts the break before "fn main() {": line 1 is empty, as in VS Code.
    if s.text_line(1) != "" or (s.hunks() or [{}])[0].get("state") != "waiting" or s.responses():
        wrong.append(f"Enter in the text: line 1 {s.text_line(1)!r}, hunk {(s.hunks() or [{}])[0].get('state')}, "
                     f"responses {s.responses()}; want '', waiting, none")
    s.win.key("ctrl+z", "F7")
    if not wait(lambda: (s.hunks() or [{}])[0].get("focused") is True, 2):
        wrong.append("F7 did not give hunk 0 the keyboard")
    s.win.type("q")
    time.sleep(0.6)
    if s.text_line(1) != "qfn main() {" or (s.hunks() or [{}])[0].get("state") != "waiting" or s.responses():
        wrong.append(f"'q' with the band focused: line 1 {s.text_line(1)!r}, hunk {(s.hunks() or [{}])[0].get('state')}, "
                     f"responses {s.responses()}")
    s.win.key("ctrl+z", "F7", "Return")
    if not wait(lambda: ("e1", "allow_once") in s.responses(), 3):
        wrong.append(f"no allow_once for e1 within 3 s: {s.responses()}")
    if not wait(lambda: s.tab_unsaved(MAIN) is False and s.text_line(2) == "    beta;", 3):
        wrong.append(f"main.rs after accept: line 2 {s.text_line(2)!r}, unsaved {s.tab_unsaved(MAIN)}")
    s.win.key("F7")
    if not wait(lambda: s.path() == LIB and (s.hunks() or [{}])[0].get("focused") is True, 3):
        wrong.append(f"F7 did not go on to lib.rs's hunk (path {s.path()!r})")
    s.win.key("Escape")
    if not wait(lambda: ("e2", "reject_once") in s.responses(), 3):
        wrong.append(f"no reject_once for e2 within 3 s: {s.responses()}")
    if (s.proj / "src/lib.rs").read_text().splitlines()[7] != "    2" or s.text_line(8) != "    2":
        wrong.append("lib.rs's line 8 changed")
    if s.bar().get("position") != "1 accepted · 1 rejected":
        wrong.append(f"bar position {s.bar().get('position')!r}")
    check("R3", not wrong, "; ".join(wrong))


def r4(s):
    s.open_review("Review 1 change")
    wrong = []
    hunks = wait(lambda: s.hunks(), 3) or []
    if s.text_line(2) != "    beta;" or len(hunks) != 1 or hunks[0].get("old") != ["    bta;"]:
        wrong.append(f"opened: line 2 {s.text_line(2)!r}, hunks {hunks}")
    reject = s.control("Reject", "button-small")
    if reject is None:
        check("R4", False, "; ".join(wrong + ["no Reject button"]))
        return
    s.win.click_box(reject["box"])
    time.sleep(0.8)
    disk = (s.proj / "src/main.rs").read_text().splitlines()[1]
    if s.text_line(2) != "    bta;" or s.tab_unsaved(MAIN) is not True or disk != "    beta;":
        wrong.append(f"after Reject: line 2 {s.text_line(2)!r}, unsaved {s.tab_unsaved(MAIN)}, disk {disk!r}")
    s.win.key("ctrl+s")
    if not wait(lambda: (s.proj / "src/main.rs").read_text().splitlines()[1] == "    bta;", 2):
        wrong.append("Ctrl+S did not write the rejected file back")
    check("R4", not wrong, "; ".join(wrong))


def r5(s):
    s.open_review("Review 2 changes")
    text = s.line("editor-text")
    tops, left, advance = text.get("row_tops") or [], text.get("left"), text.get("advance")
    box, height = text.get("box"), text.get("line_height")
    if len(tops) < 2 or left is None or not advance or not box or not height:
        raise Fail(f"editor-text has no row_tops, left, advance, box or line_height: {text}")
    # row_tops are device px below the landmark's own top: the click goes to the middle of row 1 (line 2).
    s.win.click_box([round(left + 6 * advance), round(box[1] + tops[1] + height / 2), 2, 2])
    s.win.type("x")
    wrong = []
    if not wait(lambda: (s.hunks() or [{}])[0].get("state") == "stale", 2):
        wrong.append(f"hunk state {(s.hunks() or [{}])[0].get('state')}, want stale")
    accept = next((c for c in s.win.controls() if c.get("label") == "Accept" and c.get("group") == "editor-hunk-0"),
                  None)
    if not accept or accept.get("state") != "disabled":
        wrong.append(f"hunk 0's Accept {accept}, want disabled")
    if not s.control("Accept all others"):
        wrong.append("no 'Accept all others' button")
    if s.bar().get("position") != "1 stale · 1 waiting":
        wrong.append(f"bar position {s.bar().get('position')!r}")
    check("R5", not wrong, "; ".join(wrong))


def r6(s):
    s.open_review("Review 2 changes")
    s.win.owner.call(4, "post_ai", enabled=True)

    def gone():
        return (not s.control("Review 2 changes") and not s.bar() and not s.hunks())

    wrong = []
    if not wait(gone, 2):
        wrong.append(f"after Post-AI: review button {bool(s.control('Review 2 changes'))}, bar {bool(s.bar())}, "
                     f"hunks {len(s.hunks())}")
    if s.path() != MAIN:
        wrong.append(f"the editor no longer shows main.rs ({s.path()!r})")
    check("R6", not wrong, "; ".join(wrong))


def open_keep(s):
    s.win.send(0, "cd ~/HIH/proj\n")
    row = wait(lambda: next((c for c in s.win.controls() if c.get("label") == "keep.txt" and c.get("kind") == "list-row"
                             and c.get("group") != "side-tabs"), None), 6)
    if row is None:
        raise Fail("no keep.txt row in Files")
    s.win.click_box(row["box"])
    if not wait(lambda: (s.path() or "").endswith("keep.txt"), 3):
        raise Fail("keep.txt did not open")


def r7(s):
    open_keep(s)
    (s.proj / "keep.txt").write_text("kept\n")
    ok = wait(lambda: s.text_line(1) == "kept", 1.5)
    notice = s.line("editor-notice").get("text") or ""
    check("R7", ok and not notice, f"line 1 {s.text_line(1)!r}, notice {notice!r}; want 'kept' and no notice")


def r8(s):
    open_keep(s)
    s.win.type("x")
    time.sleep(0.5)
    (s.proj / "keep.txt").write_text("other\n")
    wrong = []
    if not wait(lambda: s.line("editor-notice").get("text") == "The file changed on disk." and s.control("Reload")
                and s.control("Keep mine"), 1.5):
        check("R8", False, f"no changed-on-disk bar: notice {s.line('editor-notice').get('text')!r}")
        return
    s.win.click_box(s.control("Keep mine")["box"])
    s.win.key("ctrl+s")
    time.sleep(0.8)
    if (s.proj / "keep.txt").read_text() != "other\n":
        wrong.append(f"Ctrl+S after Keep mine wrote {(s.proj / 'keep.txt').read_text()!r}")
    refusal = "The file changed on disk: Reload to take it, or save again after Reload."
    if s.line("editor-notice").get("text") != refusal:
        wrong.append(f"notice {s.line('editor-notice').get('text')!r}, want the refusal")
    reload = s.control("Reload")
    if reload:
        s.win.click_box(reload["box"])
    if not wait(lambda: s.text_line(1) == "other" and not s.tab_unsaved(s.path()), 2):
        wrong.append(f"after Reload: line 1 {s.text_line(1)!r}, unsaved {s.tab_unsaved(s.path())}")
    check("R8", not wrong, "; ".join(wrong))


def chosen():
    return [ONLY] if ONLY else list(NAMES)


def main():
    if FAULT and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    first = [n for n in ("R1", "R2", "R3") if n in chosen()]
    if first:
        session_check(first, "ask-edit", r1_r2_r3)
    for number, scenario, run in (("R4", "edit-then-report", r4), ("R5", "ask-edit", r5), ("R6", "ask-edit", r6),
                                  ("R7", None, r7), ("R8", None, r8)):
        if number in chosen():
            session_check([number], scenario, run)
    for number in chosen():
        check(number, False, "not run")
    passed = all(results.get(n) for n in chosen())
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
