#!/usr/bin/env python3
"""Gates G1 to G4, G6 and A8: the editor's git gutter and the Files tree's status, read through gix (editor-plan.md
sections 7 and 12, step G), never running a program a repository configures.

Usage: gate_git.py [--app PATH] [--only G1|G2|G3|G4|G6|A8] [--fault NAME] [--faults] [--keep]

Prints "PASS <check> <name>" or "FAIL <check> <name>: why" per check, then PASS (exit 0) or FAIL (exit 1).

Two parts:
  core    crates/boltty-git/tests/git_gate.rs (its module comment holds the crate's contract and the expected
          values), each test in a process of its own, built with `cargo test --release -j 4` into the repository's
          target/ under the build lock. While the crate does not exist or does not compile against the tests, the
          checks that need it fail with cargo's first error.
  window  boltty (--app, else $BOLTTY_BIN, else target/release/boltty, built with control-faults) on
          a private Xvfb at scale 1, 2000 x 1000 logical px, with the window chrome gates' harness. The corpus's
          proj/ (make_corpora.py) is copied to ~/HIH/proj; the pane's shell is sent `cd proj/src` and the file is
          clicked in the Files tree, which follows the pane's folder.

Record contract (to go into scripts/window-chrome/RECORD.md):
  landmark editor-gutter   (W's) gains the field "git": the gutter's git marks for the active file, in line order,
                           [{"kind": "add"|"mod"|"del", "line": N, "count": C}], N 1-based (for "del", the line after
                           which lines were removed), C the lines the mark covers (0 for "del").
  landmark editor-marks    (W's) its "marks" gain one entry per git mark, kind "add", "mod" or "del".
  landmark files-status    one per Files tree row whose file has a git state, index the row's place in the tree from
                           0, written each frame the tree shows; fields "file" (the row's name) and "status": "M"
                           (modified), "U" (untracked), "A" (added), "D" (deleted) or "ignored" (the row is dimmed). Every
                           row inside an ignored folder is "ignored" too.
  key Ctrl+K Ctrl+R        (VS Code's "Revert Selected Ranges") puts back HEAD's lines for every git mark that touches
                           a selection's lines, as one undo step.

Expected results, fixed before the run (seconds are the longest wait):
  G1 marks       core: git_gate.rs g1_marks. window: main.rs written to disk as the core test's MAIN_RS_EDITED, then
                 opened: within 3 s editor-gutter's "git" is exactly [{"kind": "mod", "line": 2, "count": 1},
                 {"kind": "add", "line": 5, "count": 1}, {"kind": "del", "line": 8, "count": 0}], and editor-marks
                 holds exactly one mark of each of the kinds mod, add and del.
  G2 revert      window: in G1's editor, the cursor on line 2 (Ctrl+Home, Down), Ctrl+K Ctrl+R: within 2 s
                 editor-text's line 2 is "    bta;" and "git" is [{"kind": "add", "line": 5, "count": 1},
                 {"kind": "del", "line": 8, "count": 0}]; then Ctrl+Z: line 2 is "    changed;" again and "git" is
                 G1's three marks (one undo step); the file on disk is unchanged throughout (MAIN_RS_EDITED).
  G3 raw bytes   core: git_gate.rs g3_raw_bytes.
  G4 status      core: git_gate.rs g4_status, g4_ignored_folders and g4_ignored_folder_size. window: in the copy,
                 src/main.rs edited on disk (bta -> btb), src/extra.rs written (untracked), "*.log" appended to
                 proj/.gitignore, src/scratch.log written, and src/target/out.bin and src/target/deep/a.o (matched by
                 proj's "target/"): within 4 s of the tree showing proj/src, files-status holds exactly {main.rs: M,
                 extra.rs: U, scratch.log: ignored, target: ignored} and nothing for lib.rs; after a click on target and
                 one on deep, within 4 s it holds those and {deep: ignored, out.bin: ignored, a.o: ignored}.
  G6 no network  `cargo tree -p boltty-git -e normal -f "{p} [{f}]" --prefix none` lists gix, and no gix crate
                 (gix, gix-*) has an enabled feature whose name holds "network", "http" or "transport". Crate names
                 are not judged: gix-transport is in the tree through gix-protocol with only its default features.
  A8 no programs core: git_gate.rs a8_no_program_from_the_repository. window: the copy's .git/config and
                 .gitattributes set as in that test (fsmonitor, pager, hooksPath, diff.external, a textconv and
                 command diff driver, a filter driver with clean, smudge and process, each a script writing a
                 marker), main.rs written as MAIN_RS_EDITED and opened: within 3 s the gutter's "git" is G1's three
                 marks, and 2 s later the marker does not exist.

Planted faults (--fault NAME; each must fail exactly its check). The window's and the crate's faults go in
BOLTTY_CONTROL_FAULT (boltty-git reads it when built with its feature `faults`, which boltty's control-faults
turns on); gix-network is the crate feature `fault-gix-network`, which turns on a gix network feature.
  diff-off-by-one        line_changes puts every mark one line late                      -> G1
  revert-whole-file      Ctrl+K Ctrl+R puts back HEAD's whole file                       -> G2
  blob-converted         head_bytes applies the line ending conversion of .gitattributes -> G3
  status-ignores-index   status compares the work tree with HEAD, not with the index     -> G4
  status-walks-ignored   status walks ignored folders and lists each file in them        -> G4
  ignored-children-plain the Files tree gives rows inside an ignored folder no state     -> G4
  gix-network            gix is built with a network feature                             -> G6
  git-runs-config        status and head_bytes run the git program in the work tree      -> A8
"""

import base64
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(REPO / "scripts/window-chrome"))
import make_corpora  # noqa: E402

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


FAULT = arg("--fault")
ONLY = arg("--only")
KEEP = "--keep" in ARGS
APP = Path(arg("--app", os.environ.get("BOLTTY_BIN", REPO / "target/release/boltty"))).resolve()
TARGET = Path(os.environ.get("CARGO_TARGET_DIR") or REPO / "target")
TMP = os.environ.get("BOLTTY_GATE_TMP") or os.environ.get("TMPDIR") or "/tmp"
LOCK = os.environ.get("BOLTTY_BUILD_LOCK") or f"{TMP}/boltty-build.lock"

NAMES = {
    "G1": "marks",
    "G2": "revert",
    "G3": "raw-bytes",
    "G4": "status",
    "G6": "no-network",
    "A8": "no-programs",
}
FAULTS = {
    "diff-off-by-one": "G1",
    "revert-whole-file": "G2",
    "blob-converted": "G3",
    "status-ignores-index": "G4",
    "status-walks-ignored": "G4",
    "ignored-children-plain": "G4",
    "gix-network": "G6",
    "git-runs-config": "A8",
}
CORE_TESTS = {
    "G1": ("g1_marks",),
    "G3": ("g3_raw_bytes",),
    "G4": ("g4_status", "g4_ignored_folders", "g4_ignored_folder_size"),
    "A8": ("a8_no_program_from_the_repository",),
}
MAIN_RS_EDITED = (
    "fn main() {\n    changed;\n    let one = proj::alpha_one();\n    let two = proj::alpha_two();\n"
    "    let added = 5;\n    let beta = proj::Beta::new();\n    println!(\"{one} {two}\");\n    let _ = beta;\n}\n"
)
G1_MARKS = [
    {"kind": "mod", "line": 2, "count": 1},
    {"kind": "add", "line": 5, "count": 1},
    {"kind": "del", "line": 8, "count": 0},
]
WINDOW_CONFIG = dict(
    restore_layout=False,
    new_window_panes=1,
    history=False,
    animations=False,
    cursor_blink="off",
    theme="dark",
    # The window stories open files from a Files tree that follows the focused pane's folder; with grouping per
    # project (the default) it lists the project from its top instead.
    tab_groups="none",
)

results = {}
notes = {}


def check(number, passed, why=""):
    results[number] = bool(passed)
    name = NAMES[number]
    print(f"PASS {number} {name}" if passed else f"FAIL {number} {name}: {why}", flush=True)


def first_error(output):
    for line in output.splitlines():
        if line.startswith("error"):
            return line.strip()
    return output.strip().splitlines()[-1] if output.strip() else "no output"


def cargo_env():
    env = {**os.environ, "CARGO_TARGET_DIR": str(TARGET)}
    env.pop("BOLTTY_CONTROL_FAULT", None)
    return env


# ---------------------------------------------------------------- core


def core(corpora):
    """Runs the crate's tests; returns {check: (passed, why)}."""
    wanted = [n for n in CORE_TESTS if not ONLY or ONLY == n]
    if not wanted:
        return {}
    env = {**cargo_env(), "BOLTTY_EDITOR_CORPORA": str(corpora)}
    features = []
    if FAULT and FAULT != "gix-network":
        features = ["--features", "faults"]
        env["BOLTTY_CONTROL_FAULT"] = FAULT
    base = ["cargo", "test", "--release", "-p", "boltty-git", "--test", "git_gate", *features, "-j", "4"]
    built = subprocess.run(["flock", LOCK, *base, "--no-run"], cwd=REPO, env=env, capture_output=True, text=True)
    if built.returncode:
        why = f"boltty-git's tests do not build: {first_error(built.stderr)}"
        return {n: (False, why) for n in wanted}
    out = {}
    for number in wanted:
        failures = []
        for test in CORE_TESTS[number]:
            ran = subprocess.run(
                [*base, "-q", "--", "--exact", test, "--nocapture"], cwd=REPO, env=env, capture_output=True, text=True
            )
            output = ran.stdout + ran.stderr
            if ran.returncode == 0 and "test result: ok. 1 passed" in output:
                continue
            panic = re.search(r"panicked at [^\n]*\n(.*)", output)
            failures.append(f"{test}: {(panic.group(1).strip() if panic else first_error(output))[:400]}")
        out[number] = (not failures, f"core: {'; '.join(failures)}")
    return out


# ---------------------------------------------------------------- G6


# One line per crate: `name vX.Y.Z [feature,feature,...]`, then possibly a path or "(*)".
CRATE_LINE = re.compile(r"^(gix[\w-]*) v\S+ \[([^\]]*)\]", re.M)
NETWORK_WORDS = ("network", "http", "transport")


def g6():
    features = ["--features", "fault-gix-network"] if FAULT == "gix-network" else []
    tree = subprocess.run(
        ["flock", LOCK, "cargo", "tree", "-p", "boltty-git", "-e", "normal", "-f", "{p} [{f}]", "--prefix", "none",
         *features],
        cwd=REPO,
        env=cargo_env(),
        capture_output=True,
        text=True,
    )
    if tree.returncode:
        check("G6", False, f"cargo tree failed: {first_error(tree.stderr)}")
        return
    has_gix = re.search(r"^gix v", tree.stdout, re.M) is not None
    network = sorted({
        f"{m.group(1)}/{feature}"
        for m in CRATE_LINE.finditer(tree.stdout)
        for feature in m.group(2).split(",")
        if any(word in feature for word in NETWORK_WORDS)
    })
    check("G6", has_gix and not network, f"gix listed {has_gix}, network features {network}")


# ---------------------------------------------------------------- window


def window(corpora):
    """Runs the window's parts; returns {check: (passed, why)}."""
    wanted = [n for n in ("G1", "G2", "G4", "A8") if not ONLY or ONLY == n]
    if not wanted:
        return {}
    if not APP.is_file():
        return {n: (False, f"window: no boltty at {APP}") for n in wanted}
    import chrome_harness  # noqa: E402  (imports numpy and PIL; only the window part needs them)

    out = {}
    stories = []
    if "G1" in wanted or "G2" in wanted:
        stories.append(("marks", story_marks))
    if "G4" in wanted:
        stories.append(("status", story_status))
    if "A8" in wanted:
        stories.append(("config", story_config))
    for _, story in stories:
        work = Path(tempfile.mkdtemp(prefix="boltty-git-gate.", dir=TMP))
        chrome_harness.LOGICAL_W, chrome_harness.LOGICAL_H = 2000, 1000
        win = None
        try:
            win = chrome_harness.RealWindow(1, work, APP, WINDOW_CONFIG, FAULT, KEEP)
            out.update(story(win, corpora, work, wanted))
        except Exception as error:  # a crash fails the story's checks, never passes them
            for number in story_checks(story):
                if number in wanted and number not in out:
                    out[number] = (False, f"window: {type(error).__name__}: {error}")
        finally:
            if win is not None:
                win.close()
            if not KEEP:
                shutil.rmtree(work, ignore_errors=True)
    return out


def story_checks(story):
    return {story_marks: ("G1", "G2"), story_status: ("G4",), story_config: ("A8",)}[story]


def wait(test, seconds, step=0.1):
    deadline = time.monotonic() + seconds
    while True:
        value = test()
        if value or time.monotonic() >= deadline:
            return value
        time.sleep(step)


def landmark_line(win, name, index=0):
    found = None
    for line in win.records():
        if line.get("record") == "landmark" and line.get("name") == name and line.get("index") == index:
            found = line
    return found


def landmark_lines(win, name):
    latest = {}
    for line in win.records():
        if line.get("record") == "landmark" and line.get("name") == name:
            latest[line.get("index")] = line
    return latest


def control(win, label, kind=None):
    screen = win.screen("main-window") or {}
    return next(
        (c for c in screen.get("controls", []) if c["label"] == label and (kind is None or c["kind"] == kind)), None
    )


def copy_project(corpora, home):
    target = home / "proj"
    subprocess.run(["cp", "-a", str(corpora / "proj"), str(target)], check=True)
    return target


def into_src(win):
    win.type("cd proj/src")
    win.key("Return")


def open_in_tree(win, name):
    row = wait(lambda: control(win, name, "list-row"), 8)
    if row is None:
        raise RuntimeError(f"no Files row {name!r} within 8 s")
    win.away()
    x, y, w, h = row["box"]
    win.move(x + w // 2, y + h // 2)
    win.x("click", "1")
    if not wait(lambda: landmark_line(win, "editor-text"), 4):
        raise RuntimeError(f"{name} did not open in an editor within 4 s")


def gutter_git(win):
    line = landmark_line(win, "editor-gutter")
    return None if line is None else line.get("git")


def text_line(win, number):
    line = landmark_line(win, "editor-text") or {}
    lines = line.get("lines") or []
    first = line.get("first", 0)
    index = number - 1 - first
    return lines[index] if 0 <= index < len(lines) else None


def git_kinds(win):
    marks = (landmark_line(win, "editor-marks") or {}).get("marks") or []
    return sorted(m.get("kind") for m in marks if m.get("kind") in ("add", "mod", "del"))


def story_marks(win, corpora, work, wanted):
    home = win.work / "home/HIH"
    project = copy_project(corpora, home)
    main = project / "src/main.rs"
    main.write_text(MAIN_RS_EDITED)
    into_src(win)
    open_in_tree(win, "main.rs")
    out = {}
    marks = wait(lambda: gutter_git(win) == G1_MARKS and git_kinds(win) == ["add", "del", "mod"], 3)
    out["G1"] = (
        bool(marks),
        f"window: gutter git {gutter_git(win)}, want {G1_MARKS}; marks kinds {git_kinds(win)}, want add, del, mod",
    )
    if "G2" not in wanted:
        return out
    win.key("ctrl+Home", "Down", "ctrl+k", "ctrl+r")
    after = G1_MARKS[1:]
    reverted = wait(lambda: text_line(win, 2) == "    bta;" and gutter_git(win) == after, 2)
    wrong = []
    if not reverted:
        wrong.append(f"after Ctrl+K Ctrl+R: line 2 {text_line(win, 2)!r}, git {gutter_git(win)}; want '    bta;', {after}")
    win.key("ctrl+z")
    undone = wait(lambda: text_line(win, 2) == "    changed;" and gutter_git(win) == G1_MARKS, 2)
    if not undone:
        wrong.append(f"after Ctrl+Z: line 2 {text_line(win, 2)!r}, git {gutter_git(win)}; want '    changed;', {G1_MARKS}")
    if main.read_text() != MAIN_RS_EDITED:
        wrong.append("the file on disk changed")
    out["G2"] = (not wrong, "window: " + "; ".join(wrong))
    return out


def story_status(win, corpora, work, wanted):
    home = win.work / "home/HIH"
    project = copy_project(corpora, home)
    main = project / "src/main.rs"
    main.write_text(main.read_text().replace("bta", "btb"))
    (project / "src/extra.rs").write_text("pub fn extra() {}\n")
    with (project / ".gitignore").open("a") as stream:
        stream.write("*.log\n")
    (project / "src/scratch.log").write_text("log\n")
    (project / "src/target/deep").mkdir(parents=True)
    (project / "src/target/out.bin").write_text("out\n")
    (project / "src/target/deep/a.o").write_text("object\n")
    into_src(win)
    if not wait(lambda: control(win, "main.rs", "list-row"), 8):
        return {"G4": (False, "window: the Files tree did not show proj/src within 8 s")}
    want = {"main.rs": "M", "extra.rs": "U", "scratch.log": "ignored", "target": "ignored"}

    def shown():
        return {line.get("file"): line.get("status") for line in landmark_lines(win, "files-status").values()
                if line.get("box") != [0, 0, 0, 0]}

    if not wait(lambda: shown() == want, 4):
        return {"G4": (False, f"window: files-status {shown()}, want {want}")}
    for folder in ("target", "deep"):
        row = wait(lambda label=folder: control(win, label, "list-row"), 4)
        if row is None:
            return {"G4": (False, f"window: no Files row {folder!r} to open")}
        x, y, w, h = row["box"]
        win.move(x + w // 2, y + h // 2)
        win.x("click", "1")
        win.away()
    want |= {"deep": "ignored", "out.bin": "ignored", "a.o": "ignored"}
    ok = wait(lambda: shown() == want, 4)
    return {"G4": (bool(ok), f"window: inside the ignored folder, files-status {shown()}, want {want}")}


def story_config(win, corpora, work, wanted):
    home = win.work / "home/HIH"
    project = copy_project(corpora, home)
    marker = work / "ran"
    evil = work / "evil.sh"
    evil.write_text(f"#!/bin/sh\ntouch '{marker}'\ncat\n")
    evil.chmod(0o755)
    for hook in ("post-checkout", "pre-commit", "post-index-change"):
        path = work / hook
        path.write_text(f"#!/bin/sh\ntouch '{marker}'\n")
        path.chmod(0o755)
    with (project / ".git/config").open("a") as stream:
        stream.write(
            f"[core]\n\tfsmonitor = {evil}\n\tpager = {evil}\n\thooksPath = {work}\n"
            f"[diff]\n\texternal = {evil}\n"
            f"[diff \"x\"]\n\ttextconv = {evil}\n\tcommand = {evil}\n"
            f"[filter \"x\"]\n\tclean = {evil}\n\tsmudge = {evil}\n\tprocess = {evil}\n\trequired = true\n"
        )
    (project / ".gitattributes").write_text("* filter=x diff=x\n")
    (project / "src/main.rs").write_text(MAIN_RS_EDITED)
    into_src(win)
    open_in_tree(win, "main.rs")
    marks = wait(lambda: gutter_git(win) == G1_MARKS, 3)
    time.sleep(2)
    wrong = []
    if not marks:
        wrong.append(f"gutter git {gutter_git(win)}, want {G1_MARKS}")
    if marker.exists():
        wrong.append("a program the repository names ran (the marker exists)")
    return {"A8": (not wrong, "window: " + "; ".join(wrong))}


# ---------------------------------------------------------------- run


def run_all():
    if unknown := [ONLY] if ONLY and ONLY not in NAMES else []:
        print(f"no such check: {', '.join(unknown)}; the checks are {', '.join(NAMES)}", file=sys.stderr)
        return 2
    if FAULT and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    try:
        corpora = make_corpora.corpora()
    except (make_corpora.CorporaError, OSError, subprocess.CalledProcessError) as error:
        print(f"FAIL: corpora: {error}")
        return 1
    core_results = core(corpora)
    window_results = window(corpora)
    for number in NAMES:
        if ONLY and ONLY != number:
            continue
        if number == "G6":
            g6()
            continue
        parts = [r for r in (core_results.get(number), window_results.get(number)) if r is not None]
        passed = bool(parts) and all(ok for ok, _ in parts)
        check(number, passed, "; ".join(why for ok, why in parts if not ok) or "no part ran")
    wanted = [n for n in NAMES if not ONLY or n == ONLY]
    passed = all(results.get(n) for n in wanted)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


def run_faults():
    caught = True
    for fault, number in FAULTS.items():
        proc = subprocess.run(
            [sys.executable, str(Path(__file__).resolve()), "--fault", fault, *(["--app", str(APP)])],
            capture_output=True,
            text=True,
        )
        failed = sorted(line.split()[1] for line in proc.stdout.splitlines() if line.startswith("FAIL ") and len(line.split()) > 1 and line.split()[1] in NAMES)
        ok = failed == [number]
        caught &= ok
        print(f"{'caught' if ok else 'FAIL'}: fault {fault} failed {failed or 'nothing'}, expected [{number}]", flush=True)
    print("PASS" if caught else "FAIL")
    return 0 if caught else 1


if __name__ == "__main__":
    sys.exit(run_faults() if "--faults" in ARGS else run_all())
