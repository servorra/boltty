#!/usr/bin/env python3
"""Gates M1 to M4 and C1 to C74: what reading a pane's uncommitted changes costs, and what it may not forget.

Usage: gate_change_reader.py [--app PATH] [--only M1,C3,...] [--fault NAME] [--keep]

The reader behind the side tabs' change counts looks at every shown work tree about every 2 s. What it remembers from
one look to the next keeps that cheap (M1 to M4) and must never show in a count (C1 to C74). What the counts say, and
how soon, is gate_change_counts.py's; its window class and its record contract are used here.

Windows: boltty (--app, else $BOLTTY_BIN, else target/release/boltty, built with control-faults), each with a private
HOME, server and Xvfb, and made-up repositories under ~/HIH. BOLTTY_CHANGES_LOG names the file the window writes
"<tree top folder> end <ms> dur=<ms>" to after each read; the C checks need it to know that a read has happened.

Expected results, fixed before the run:

  Window 1: 8 panes in 6 repositories of 20,000 tracked files each (400 folders of 50), two panes in a folder of the
  first two, with the Files tool shown, whose git marks are read as well. Repository k has 20 + k tracked files with one line changed and k + 1 untracked files of 3 lines, so its
  rows read "+(20 + k + 3(k + 1)) −(20 + k)".
  M1 memory      resident plus swapped memory of the window 60 s after every row shows its count, less the same before
                 the panes entered the repositories: at most 80 MB. The lists need about 47 MB of it when everything
                 is remembered for all 120,000 files: the index as read (about 130 bytes a file, 16 MB), HEAD's names
                 and ids (110 bytes, 13 MB) and a stamp per file under its name (150 bytes, 18 MB). One read's own
                 lists add 6 MB, and the rest is room for what the allocator keeps.
  M2 processor   the processor time of the whole window over 30 s with nothing happening, less that over 30 s with
                 the counts and the tools panel switched off in its settings, so that nothing reads a work tree:
                 at most 5% of one core.

  Window 2, run under strace, which follows its file calls: a repository at the top of HOME, with 30,000 untracked
  files in ~/stuff and 1,000 beside a tracked file in ~/notes; one at the folder that holds HOME, with 2,000 untracked
  files; and ~/HIH/norm, an ordinary one below both. The Files tool shows ~. HOME is a link to the folder, as it is on systems whose /home is
  one. A count may take 5 s here, for strace slows every call.
  M3 home        ~ "+1 −1", the folder above "+2 −2" (tracked files only), ~/HIH/norm "+5" (its untracked file). Then
                 a line added to ~/profile.txt gives "+2 −1", ~/notes/todo.txt removed "+2 −3", an untracked file
                 added to the index "+3 −3", and a new untracked file of 2 lines in norm "+7". No thread of the window
                 opens or lists a file or folder of ~/stuff, ~/notes or the 2,000, but for the tracked
                 ~/notes/todo.txt and the ~/notes/.gitattributes that may speak of it, and none puts a watch on a
                 folder of ~/stuff or the 2,000.
  M4 own threads every look at a tracked file in a subfolder of the three trees comes from the counts' own thread
                 (change-counts) or the Files marks' (files-states), one thread of each name: never from a shared
                 worker or the thread that draws (the Files tool shows no subfolder, so none of these looks is its).

  Window 3: ~/HIH/mem and its worktree ~/HIH/mem-wt, the Changes tool open.
  C1 to C62, C65 to C74
                 the rows of crates/boltty-git/tests/data/change-memory.rows, which hold their own expected results.
                 Each row starts from the same work tree; it is read three times by reads that began at least 1.1 s
                 after the last write (so that nothing is young enough to be read again anyway), changed,
                 and within 3 s of the change a read that began after it must have ended with the list, the chip and
                 the row all as the row says. A row marked `late` (C67, C71) has 65 s: no event reaches the
                 watched folder, and the reader's full look, once every 60 s, finds the change.
  C63 own ignore the user's own ignore file (git/ignore in the configuration folder) gains "new.txt": it is gone.
  C64 own config ~/.gitconfig names another ignore file, with "extra.txt": that one is gone and new.txt is back.

How steady the numbers are beside other work: M1 counts the window's own pages wherever they are, so pages swapped out
under pressure change nothing; it takes the highest of 5 looks. M2 is processor time, not elapsed time, and a busy
machine moves it by a few tenths of a percent (caches, clock speed); the two halves run right after each other. M3 and
M4 count calls, not time. The C checks have the 3 s that gate_change_counts.py allows; a row that is right but late
says when it was right.

Prints one "PASS Xn name" or "FAIL Xn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted faults
(BOLTTY_CONTROL_FAULT), each must fail at least the checks named:
  rebuilds-every-read M2           every read makes its lists of every file anew
  reads-on-workers M4              the reads run on the shared worker threads
  home-walked M3                   a repository at HOME is walked for untracked files like any other
  folder-stamp-only C3 C6          a folder whose time is unchanged is taken to hold unchanged files
  ignore-rules-remembered C21 C22 C23 C25 C27 C28
                                   ignore files are read once
  attributes-remembered C35 C36    a changed tracked file keeps the count it got under the old attributes
  head-file-only C44 C50           a HEAD that moved is not noticed while the index stays (a commit writes the index
                                   too, so C41 to C43 pass)
  watch-blind C1 C6 C9 C21         the reports of changed folders are not looked at (the files in .git are looked at
                                   on every read, so C27 and C41 pass)
  watch-never M2                   no folder is watched, so every read looks at every file again
  size-time-only C2 C3             a file is taken as unchanged while its size and modification time are
"""

import json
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
import gate_change_counts as counts
from chrome_harness import Fail
from gate_change_counts import Counts, M, arg, committed, git, numbered, unfold_all, wait

DATA = REPO / "crates/boltty-git/tests/data"
APP = counts.APP
FAULT = arg("--fault")
ONLY = set((arg("--only") or "").split(",")) - {""}
SEEN = 3.0
TRACED_SEEN = 5.0
SETTLED_MS = 1100
QUIET_READS = 3
READERS = {"change-counts", "files-states"}
MB = 1 << 20

BIG_REPOS, BIG_FOLDERS, BIG_FILES = 6, 400, 50
MEMORY_LIMIT_MB = 80
CORE_LIMIT = 5.0
IDLE_SECONDS = 30

FAULTS = {
    "rebuilds-every-read": ["M2"],
    "reads-on-workers": ["M4"],
    "home-walked": ["M3"],
    "folder-stamp-only": ["C3", "C6"],
    "ignore-rules-remembered": ["C21", "C22", "C23", "C25", "C27", "C28"],
    "attributes-remembered": ["C35", "C36"],
    "head-file-only": ["C44", "C50"],
    "size-time-only": ["C2", "C3"],
    "watch-blind": ["C1", "C6", "C9", "C21"],
    "watch-never": ["M2"],
}
ERRORS = (Fail, KeyError, IndexError, TypeError, ValueError, OSError, StopIteration, subprocess.CalledProcessError)

OWN_ROWS = r"""
== C63 the user's own ignore file gains a rule
step mkdir -p "$OWN_CONFIG/git"; echo new.txt >"$OWN_CONFIG/git/ignore"
file M b.txt 1 1
file U deep/er/est/extra.txt 20 0
file U p.raw binary

== C64 the user's own configuration names another ignore file
before mkdir -p "$OWN_CONFIG/git"; echo new.txt >"$OWN_CONFIG/git/ignore"
was 3 21 1
step echo extra.txt >"$OWN_HOME/mine"; put "$OWN_HOME/.gitconfig" '[core]\n\texcludesFile = ~/mine\n'
file M b.txt 1 1
file U new.txt 10 0
file U p.raw binary
"""


def parse_rows(text):
    """The rows of change-memory.rows: {"id", "name", "before", "step", "was", "wt", "wt-was", "files"}."""
    rows = []
    for line in text.splitlines():
        if line.startswith("== "):
            _, ident, name = line.split(" ", 2)
            rows.append({"id": ident, "name": name, "files": []})
        elif rows and line and not line.startswith("#"):
            word, _, rest = line.partition(" ")
            if word == "file":
                rows[-1]["files"].append(rest.split(" "))
            else:
                rows[-1][word] = rest
    return rows


ROWS = parse_rows((DATA / "change-memory.rows").read_text(encoding="utf-8") + OWN_ROWS)
NAMES = {"M1": "memory", "M2": "processor", "M3": "home", "M4": "own-threads", **{r["id"]: r["name"] for r in ROWS}}
results = {}


def check(number, passed, why=""):
    if number not in results and (not ONLY or number in ONLY):
        results[number] = bool(passed)
        print(f"PASS {number} {NAMES[number]}" if passed else f"FAIL {number} {NAMES[number]}: {why}", flush=True)


def chosen(numbers):
    return [n for n in numbers if not ONLY or n in ONLY]


def lines_text(added, removed):
    """The counts as the window words them: "+A −D", a zero side left out."""
    return " ".join([f"+{added}"] * bool(added) + [f"{M}{removed}"] * bool(removed))


def with_window(numbers, make, run, settings):
    """Runs `run` on a window of its own; whatever it did not decide fails with the reason it stopped."""
    if not chosen(numbers):
        return
    window, why = None, "not run"
    try:
        window = Counts(make, settings)
        run(window)
    except ERRORS as error:
        why = f"stopped: {error!r}"
    finally:
        if window is not None:
            window.close()
    for number in chosen(numbers):
        check(number, False, why)


# ---------------------------------------------------------------- window 1: what the reads cost


def make_big(hih):
    """The six repositories: one is made and committed, the others are copies whose index is refreshed, as after a
    clone, so that every clean file agrees with its index entry."""
    first = hih / "big0"
    for folder in range(BIG_FOLDERS):
        place = first / f"src/part-{folder // 20:02}/module-{folder:03}"
        place.mkdir(parents=True)
        for file in range(BIG_FILES):
            (place / f"source-file-{file:02}.txt").write_text(f"file {folder} {file}\nsecond line\nthird line\n")
    git(first, "init", "-q", "-b", "main")
    git(first, "add", "-A")
    git(first, "commit", "-q", "-m", "start")
    for k in range(1, BIG_REPOS):
        subprocess.run(["cp", "-a", "--reflink=auto", str(first), str(hih / f"big{k}")], check=True)
        git(hih / f"big{k}", "update-index", "-q", "--refresh")
    for k in range(BIG_REPOS):
        tracked = sorted((hih / f"big{k}/src").rglob("*.txt"))
        for path in tracked[:: len(tracked) // (20 + k)][: 20 + k]:
            path.write_text(path.read_text().replace("second line", "second line changed"))
        for n in range(k + 1):
            (hih / f"big{k}/src/part-03/new-{n}.txt").write_text(numbered(3, "new"))


def big_count(k):
    return lines_text(20 + k + 3 * (k + 1), 20 + k)


def held(pid):
    """Resident and swapped memory of process `pid`, in MB, wherever its pages are."""
    status = Path(f"/proc/{pid}/status").read_text()
    return sum(int(re.search(rf"^{name}:\s+(\d+)", status, re.MULTILINE)[1]) for name in ("VmRSS", "VmSwap")) / 1024


def processor(pid):
    """Processor seconds of process `pid`, ended threads included, and of each of its threads by name and id."""
    fields = Path(f"/proc/{pid}/stat").read_text().rsplit(") ", 1)[1].split()
    threads = {}
    for task in Path(f"/proc/{pid}/task").iterdir():
        try:
            name = (task / "comm").read_text().strip()
            threads[f"{name}/{task.name}"] = int((task / "schedstat").read_text().split()[0]) / 1e9
        except OSError:
            continue
    return (int(fields[11]) + int(fields[12])) / os.sysconf("SC_CLK_TCK"), threads


def idle_load(pid):
    """Percent of one core used over IDLE_SECONDS, and the threads that used most of it."""
    before, threads_before = processor(pid)
    started = time.monotonic()
    time.sleep(IDLE_SECONDS)
    after, threads = processor(pid)
    took = time.monotonic() - started
    used = {name: 100 * (cpu - threads_before.get(name, 0)) / took for name, cpu in threads.items()}
    top = sorted(used.items(), key=lambda item: -item[1])[:4]
    return 100 * (after - before) / took, ", ".join(f"{name} {load:.1f}%" for name, load in top)


def big_window(s):
    pid = s.win.process.pid
    places = [f"big{k}" for k in range(BIG_REPOS)] + ["big0/src", "big1/src"]
    for _ in places[1:]:
        s.win.new_tab()
    s.tool("Files")
    time.sleep(10)
    before = held(pid)
    for tab, place in enumerate(places):
        s.cd(tab, place)
    unfold_all(s.win)
    want = {tab: big_count(int(place[3])) for tab, place in enumerate(places)}
    if not wait(lambda: all(s.count(tab) == text for tab, text in want.items()), 60, 0.5):
        raise Fail(f"rows {[s.count(tab) for tab in want]}, want {list(want.values())}")
    s.win.away()
    if chosen(["M1"]):
        time.sleep(58)
        looks = []
        for _ in range(5):
            looks.append(held(pid))
            time.sleep(1)
        grown = max(looks) - before
        print(f"   memory: {before:.0f} MB before, {max(looks):.0f} MB after, {grown:.0f} MB more", flush=True)
        why = f"{grown:.0f} MB more than before the panes entered, limit {MEMORY_LIMIT_MB}"
        check("M1", grown <= MEMORY_LIMIT_MB, why)
    if not chosen(["M2"]):
        return
    time.sleep(5)
    on, on_threads = idle_load(pid)
    settings = json.loads(Path(s.win.config_path).read_text(encoding="utf-8"))
    counts.save(Path(s.win.config_path), json.dumps({**settings, "change_counts": False, "tools_panel": "off"}))
    time.sleep(5)
    reads = s.log.stat().st_size
    time.sleep(5)
    if s.log.stat().st_size != reads:
        raise Fail("work trees are still read 5 s after the settings file switched the counts and the tools off")
    off, _ = idle_load(pid)
    print(f"   processor: {on:.1f}% with counts ({on_threads}), {off:.1f}% without", flush=True)
    check("M2", on - off <= CORE_LIMIT, f"the reads use {on - off:.1f}% of a core, limit {CORE_LIMIT}%; {on_threads}")


# ---------------------------------------------------------------- window 2: a repository at HOME


def fill(folder, count):
    """`count` untracked one-line files in subfolders of 1,000."""
    for n in range(count):
        if n % 1000 == 0:
            (folder / f"d{n // 1000:02}").mkdir(parents=True)
        (folder / f"d{n // 1000:02}/untracked-{n}.txt").write_text("x\n")


def tracked_only(top, files):
    """A repository at the existing folder `top` whose first commit holds just `files`."""
    git(top, "init", "-q", "-b", "main")
    for name, text in files.items():
        (top / name).parent.mkdir(parents=True, exist_ok=True)
        (top / name).write_text(text)
        git(top, "add", name)
    git(top, "commit", "-q", "-m", "start")


def make_home(hih):
    home, above = hih.parent, hih.parent.parent
    tracked_only(above, {"above.txt": numbered(4), "docs/above.txt": "above\n"})
    (above / "above.txt").write_text("line 1 changed\nline 2 changed\nline 3\nline 4\n")
    fill(above / "beside", 2_000)
    tracked_only(home, {"profile.txt": numbered(3), "notes/todo.txt": numbered(2, "todo")})
    (home / "profile.txt").write_text("line 1\nline 2 changed\nline 3\n")
    fill(home / "stuff", 30_000)
    for n in range(1_000):
        (home / f"notes/untracked-{n}.txt").write_text("x\n")
    (home / "later").mkdir()
    (home / "later/one.txt").write_text("one\n")
    norm = committed(hih / "norm", {"docs/kept.txt": numbered(3)})
    (norm / "new.txt").write_text(numbered(5, "new"))


def traced_app(folder):
    """A program that starts the window with HOME given as a link, its file calls written to folder/calls. With -D
    strace is a process beside the window, which keeps its own process id."""
    script = folder / "boltty"
    script.write_text(
        "#!/bin/bash\n"
        'ln -sfn "$HOME" "$HOME-link"\n'
        'export HOME="$HOME-link"\n'
        "exec strace -D -f --seccomp-bpf -qq -y -s 4096 -e signal=none"
        " -e trace=open,openat,openat2,getdents64,inotify_add_watch,stat,lstat,newfstatat,statx"
        f" -o {folder}/calls {APP} \"$@\"\n"
    )
    script.chmod(0o755)
    return script


CALL = re.compile(r'^(\d+) +(\w+)\((?:(?:AT_FDCWD|\d+)<([^>]*)>)?(?:, )?(?:"([^"]*)")?')


def calls(log, tasks):
    """(thread, call, path) of every file call in strace's file made by one of the threads `tasks`."""
    found = []
    with log.open(encoding="utf-8", errors="replace") as stream:
        for line in stream:
            match = CALL.match(line)
            if match and int(match[1]) in tasks:
                found.append((int(match[1]), match[2], os.path.join(match[3] or "", match[4] or "").rstrip("/")))
    return found


def home_window(s, log):
    pid = s.win.process.pid
    home, above = s.hih.parent, s.hih.parent.parent
    folders = [home, s.hih / "norm", above]
    for tab, folder in enumerate(folders):
        if tab:
            s.win.new_tab()
        s.win.send(tab, f"cd {folder}; clear\n")
        pane = s.win.pane_of(tab)
        if not wait(lambda pane=pane, folder=folder: s.win.cwd(pane) == str(folder), 20):
            raise Fail(f"tab {tab} is in {s.win.cwd(pane)!r}, want {folder}")
    unfold_all(s.win)
    s.focus(0)
    s.tool("Files")
    wrong = []

    def rows(label, *want):
        if not wait(lambda: [s.count(tab) for tab in range(3)] == list(want), TRACED_SEEN):
            wrong.append(f"{label}: rows {[s.count(tab) for tab in range(3)]}, want {list(want)}")

    rows("at first", f"+1 {M}1", "+5", f"+2 {M}2")
    with (home / "profile.txt").open("a") as stream:
        stream.write("line 4\n")
    rows("a line added to profile.txt", f"+2 {M}1", "+5", f"+2 {M}2")
    (home / "notes/todo.txt").unlink()
    rows("notes/todo.txt removed", f"+2 {M}3", "+5", f"+2 {M}2")
    git(home, "add", "later/one.txt")
    rows("later/one.txt added to the index", f"+3 {M}3", "+5", f"+2 {M}2")
    (s.hih / "norm/more.txt").write_text("1\n2\n")
    rows("a new file in norm", f"+3 {M}3", "+7", f"+2 {M}2")
    time.sleep(5)
    tasks = {int(task.name) for task in Path(f"/proc/{pid}/task").iterdir()}
    names = {int(t.name): (t / "comm").read_text().strip() for t in Path(f"/proc/{pid}/task").iterdir()}
    link = f"{home}-link"
    made = [
        (tid, call, path.replace(link, str(home), 1) if path.startswith(link) else path)
        for tid, call, path in calls(log, tasks)
    ]
    reached = {path for _, call, path in made if call.startswith(("open", "getdents"))}
    if str(home / "profile.txt") not in reached or str(s.hih / "norm/new.txt") not in reached:
        wrong.append("strace's file does not show the changed file and norm's untracked file being opened")
    allowed = {str(home / "notes/todo.txt"), str(home / "notes/.gitattributes")}
    untracked = [home / "stuff", home / "notes", above / "beside"]
    walked = {
        path
        for path in reached
        for folder in untracked
        if (path == str(folder) or path.startswith(f"{folder}/")) and path not in allowed
    }
    if walked:
        wrong.append(f"{len(walked)} untracked files and folders opened or listed, first {sorted(walked)[:3]}")
    watched = {path for _, call, path in made if call == "inotify_add_watch"}
    spare = sorted(p for p in watched for f in (home / "stuff", above / "beside") if f"{p}/".startswith(f"{f}/"))
    if spare:
        wrong.append(f"{len(spare)} untracked folders watched, first {spare[:3]}")
    check("M3", not wrong, "; ".join(wrong))
    tracked = {str(home / "notes/todo.txt"), str(s.hih / "norm/docs/kept.txt"), str(above / "docs/above.txt")}
    readers = {tid: set() for tid, _, path in made if path in tracked}
    for tid, _, path in made:
        if path in tracked:
            readers[tid].add(path)
    seen = set().union(*readers.values())
    said = ", ".join(f"{names.get(tid)}/{tid} looked at {len(paths)}" for tid, paths in sorted(readers.items()))
    own = sorted(names.get(tid, "") for tid in readers)
    passed = len(own) == len(set(own)) and set(own) <= READERS and pid not in readers and seen == tracked
    check("M4", passed, f"{len(readers)} threads: {said}")


def home_checks():
    if not chosen(["M3", "M4"]):
        return
    folder = Path(tempfile.mkdtemp(prefix="boltty-traced-"))
    try:
        counts.APP = traced_app(folder)
        # The window finds its own server beside its program, whatever started it.
        with_window(["M3", "M4"], make_home, lambda s: home_window(s, folder / "calls"), {})
    finally:
        counts.APP = APP
        shutil.rmtree(folder, ignore_errors=True)


# ---------------------------------------------------------------- window 3: what a memory may not forget


class Memory:
    """~/HIH/mem in tab 0, its worktree in tab 1, and the steps of the rows."""

    def __init__(self, s):
        self.s = s
        self.top = s.hih / "mem"
        self.own = {"OWN_CONFIG": str(s.win.work / "config"), "OWN_HOME": str(s.win.work / "home")}

    def shell(self, words):
        """Runs a row's words in the repository; returns the time they ended, in ms."""
        run_words(self.top, words, self.own)
        return time.time() * 1000

    def read_since(self, moment, tree="mem", times=1):
        """Whether `times` reads of the tree that began at `moment` (ms) or later have ended."""
        try:
            text = self.s.log.read_text(encoding="utf-8", errors="replace")
        except OSError:
            return False
        ends = re.findall(rf"^.*/HIH/{tree} end (\d+) dur=(\d+)$", text, re.MULTILINE)
        return sum(int(end) - int(took) >= moment for end, took in ends) >= times

    def shows(self, files, added, removed):
        text = lines_text(added, removed)
        chip = f"{files} file{'s' * (files != 1)} {text}".strip() if files else None
        return self.s.chip() == chip and self.s.count(0) == text

    def run(self, row):
        """The reason the row fails, "" when it passes."""
        s, want = self.s, []
        for status, path, *numbers in row["files"]:
            text = "binary" if numbers == ["binary"] else lines_text(*map(int, numbers))
            want.append((status, path, text))
        plain = [numbers for _, _, *numbers in row["files"] if numbers != ["binary"]]
        totals = (len(want), sum(int(n[0]) for n in plain), sum(int(n[1]) for n in plain))
        # The reads before the step count only once what they remember of these files may be trusted.
        moment = self.shell("reset\n" + row.get("before", "")) + SETTLED_MS
        was = tuple(map(int, row.get("was", "4 31 1").split()))
        ready = wait(lambda: self.read_since(moment, times=QUIET_READS) and self.shows(*was), 15)
        if not ready:
            return f"before the step: chip {s.chip()!r} row {s.count(0)!r}, want {was}; listed {s.listed()}"
        if "wt-was" in row:
            text = lines_text(*map(int, row["wt-was"].split()))
            if not wait(lambda: self.read_since(moment, "mem-wt", QUIET_READS) and s.count(1) == text, 15):
                return f"before the step: the worktree's row {s.count(1)!r}, want {text!r}"
        beside = lines_text(*map(int, row["wt"].split())) if "wt" in row else None
        moment = self.shell(row["step"])

        def right():
            return (
                self.read_since(moment)
                and s.listed() == want
                and self.shows(*totals)
                and (beside is None or (self.read_since(moment, "mem-wt") and s.count(1) == beside))
            )

        limit = float(row.get("late", SEEN))
        started = time.monotonic()
        if wait(right, limit):
            if "late" in row:
                print(f"   {row['id']} showed after {time.monotonic() - started:.0f} s", flush=True)
            return ""
        late = " (right a little later)" if wait(right, 5) else ""
        got = s.listed()
        parts = [f"missing {[f for f in want if f not in got]}", f"wrong {[f for f in got if f not in want]}"]
        parts += [f"chip {s.chip()!r}", f"row {s.count(0)!r}"] + ([f"worktree {s.count(1)!r}"] if beside else [])
        return f"not within {limit:g} s{late}: {', '.join(parts)}"


def run_words(top, words, own=None):
    done = subprocess.run(
        ["bash", "-euc", f'. "$1"\n{words}', "row", str(DATA / "change-memory.sh")],
        cwd=top,
        env={**os.environ, **(own or {})},
        check=False,
        capture_output=True,
        text=True,
    )
    if done.returncode:
        raise Fail(f"{words!r} ended with {done.returncode}: {done.stderr.strip()[-300:]}")


def make_memory(hih):
    (hih / "mem").mkdir()
    run_words(hih / "mem", "make\nreset")


def memory_window(s):
    s.tabs(["mem", "mem-wt"])
    s.focus(0)
    s.tool("Changes")
    memory = Memory(s)
    for row in ROWS:
        if not chosen([row["id"]]):
            continue
        try:
            why = memory.run(row)
        except ERRORS as error:
            why = f"stopped: {error!r}"
        check(row["id"], not why, why)
        for own in ("config/git/ignore", "home/.gitconfig", "home/mine"):
            (s.win.work / own).unlink(missing_ok=True)


def main():
    if FAULT and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    if ONLY - set(NAMES):
        print(f"FAIL: no check {', '.join(sorted(ONLY - set(NAMES)))}")
        return 1
    with_window(["M1", "M2"], make_big, big_window, {})
    home_checks()
    with_window([row["id"] for row in ROWS], make_memory, memory_window, {})
    passed = all(results.get(n) for n in chosen(NAMES))
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
