#!/usr/bin/env python3
"""Gates W1 to W21: a git worktree per tab (mockups/worktree-tab.html and its Rules; Marc's Y123 A to Y126 A).

Usage: gate_worktree_tabs.py [--app PATH] [--only W1,W2,...] [--fault NAME] [--keep]

Windows: boltty (--app, else $BOLTTY_BIN, else target/release/boltty, built with control-faults) in the
side tabs harness (side_window.py) at scale 1, 2000 x 1000, side tabs grouped per project, one fresh window per part
of a check. The agents list holds one tool, "Stand-in", whose command `stand-agent` records its arguments.

Fixtures: ~/HIH/proj, a repository on `main` (README, src/main.rs, a.mk, .gitattributes "*.mk filter=mark",
.gitignore ".env", "ignored/", "target/", "*.cache"); worktrees made with git at proj.worktrees/side-lines (2 commits
not in main) and proj.worktrees/tab-names (nothing of its own); a branch release-notes with no worktree. The
repository then names a program for everything git can run: the hooks post-checkout, post-index-change and
reference-transaction, a smudge and a clean filter, and core.fsmonitor. Each writes a marker line with its process
ancestry and terminal. A stand-in `git`, first on the window's and the panes' PATH, records every call the same way
and runs the real one. "From a pane" means the line's ancestry holds that pane's shell. "Run by Boltty" means it holds
the window or the session server and no pane's shell. Before any check, real git on a copy of the fixture must make
the markers appear (add, status and remove each run repository programs).

Record contract (to go into scripts/window-chrome/RECORD.md). Landmarks are written with box [0,0,0,0], or not at all,
while their part is not shown.
  the arrow            main-window icon-button "More ways to open a tab", beside each "New tab".
  plus-menu            popover screen: menu-items "New tab", "New worktree tab…", "Start an agent in a new
                       worktree…", "Worktrees of <repository>…"; landmark "plus-menu-note" with "text".
  worktree-dialog      screen and landmark: fields "Branch", "From", "Folder" and "Task" (each with "field_text"),
                       segments in group "worktree-start" ("Shell" and the agents' names) and group "worktree-open"
                       ("New tab", "Split right"), buttons "Cancel", "Create" (primary; enabled false while refused)
                       and, where it applies, "Open that worktree". Landmarks "worktree-help" (the line under Branch),
                       "worktree-folder-help", "worktree-task-help" and "worktree-command" (the command exactly as
                       shown), each with "text" ("" for none).
  worktree-list        screen and landmark; one landmark "worktree-row" per worktree (index in list order) with
                       "branch", "folder" (as shown, ~/...), "changes" and "facts"; its buttons "Open tab" and
                       "Remove…" are in group "worktree-row:<index>"; a held "Remove…" has enabled false and
                       "tooltip" with the reason.
  worktree-remove      screen and landmark with "title", "command", "lost" (a list, one "<item> · <size>" per ignored
                       item), "text" (the lines around them, joined by newlines); buttons "Keep it" (primary, has the
                       focus) and "Remove folder".
  side-tab-row         gains "worktree" (bool); "branch_drawn" and "changes" are as in gate_change_counts.py.
  side-tab-group       gains "branch" (the main folder's).
  setting              Settings > Terminal, key worktree_folder ("Worktree folder"), default
                       "{repository}.worktrees/{branch}", in --print-defaults.

Expected results, fixed before the run:
  W1 entries     "New tab" alone makes one plain tab, no dialog. The arrow's menu has exactly the four entries and the
                 note "A worktree is a second folder of the same repository on its own branch.". The palette lists
                 "New worktree tab", "Start an agent in a new worktree" and "Worktrees". The agent picker with "New
                 git worktree" on: Enter opens the dialog with Stand-in chosen.
  W2 disabled    outside a repository both worktree entries are disabled, the note "This folder is not in a git
                 repository.", a click opens nothing. With no git on PATH both are disabled and the note names git.
                 With AI features off the dialog offers no agent and no Task field.
  W3 dialog      from the focused pane in proj: From holds "main". Branch fix/find-wrap: help "A new branch.", Folder
                 "~/HIH/proj.worktrees/fix-find-wrap". With Stand-in and a task, the shown command, run by bash with
                 recording stand-ins, gives the arguments the real run gives: git `-C <repo> worktree add -b
                 fix/find-wrap <dir> main`, then the agent with the task; the new pane is in <dir>.
  W4 refused     empty: "Name the branch.". -x, --force, -b, "a b", a..b, a@{b, .hid, a/.b, a//b, x.lock, a/, /a, a.,
                 a Tab inside, an ESC inside: "Git does not accept this branch name." (git check-ref-format refuses
                 each, checked first). Create disabled; Enter and a click make no tab; a pasted newline creates
                 nothing; at the end no marker, worktree call, folder or ref.
  W5 nothing     opening the menu and the dialog, a hostile branch, another agent and folder, 10 s, Escape, the list,
                 a Remove question and Keep it: no marker, no `worktree add` or `remove` call, no new folder, refs and
                 worktree list unchanged, and Boltty runs no git command but for-each-ref.
  W6 who-runs    Create: within 20 s a new tab with its shell in the new folder; post-checkout and smudge ran, every
                 marker and the one `worktree add` call are from that pane; "Preparing worktree" is in the pane.
  W7 names       in bash, fish and zsh, for each of nine branch names full of shell syntax: a worktree on exactly that
                 branch in the folder of that name, and the agent's arguments are exactly the task, byte for byte. In
                 each shell also an edited Folder with a space, a quote, `$` and a backslash. No file named m1 to m9
                 exists anywhere. A repository folder named "pro j's $(touch m7)" works the same.
  W8 task        a task holding ESC[201~, Ctrl+C, CR and Tab: the field and the agent get it with those control
                 characters removed, and nothing else runs. A task starting with "-" is refused with a reason, Create
                 disabled.
  W9 hidden      a branch holding U+202E: apart from the Branch field's own text, no record line after the paste holds
                 it: dialog, side tab, list and Remove question.
  W10 failure    a required smudge filter that fails (bash and fish): the pane stays in proj, git's error is on it,
                 the agent never starts, no tab is marked as a worktree.
  W11 occupied   release-notes: "An existing branch: it will be checked out.", argv `worktree add <dir>
                 release-notes`. side-lines: "It is already in ~/HIH/proj.worktrees/side-lines." and "Open that
                 worktree" opens a tab there with no `worktree add`. A folder that exists (with a file, empty, or a
                 symbolic link elsewhere), and a-b after a/b: folder help "This folder exists. Choose another name.",
                 Create disabled, target untouched. A folder made after the dialog opened: Create runs no `worktree
                 add` and the folder stays empty.
  W12 options    "Split right" opens the worktree in a split of the tab. A worktree_folder template moves the folder;
                 its Settings row resets and takes the key out of the file; the default is in --print-defaults. Enter
                 creates; Escape closes the dialog with no tab.
  W13 grouping   tabs in proj, side-lines and a worktree at ~/elsewhere/other: one header proj (branch main) holds all
                 three; the two worktree rows have worktree true and their own branch_drawn; the switcher lists proj
                 once; Files shows the focused tab's worktree; a change in the main folder gives a count on its tab
                 only.
  W14 not-ours   a tab in a submodule is not under proj; a folder whose .git file names proj's record of side-lines
                 (which does not point back) is not under proj.
  W15 found      the list shows the worktrees git made, with "The main folder", "2 commits not in main" and "All
                 commits are in main"; one added with git appears, and one removed with git is gone, when the list is
                 opened again.
  W16 held       Remove is disabled for: the main folder ("The repository's main folder"); an unstaged edit, a staged
                 edit, a staged deletion, an untracked file and an untracked file with a name that is not UTF-8 ("It
                 has uncommitted changes"); a locked worktree (the reason says "locked"); a Boltty pane in a
                 subfolder ("A tab is open in it"); another program with its folder inside ("A program is running in
                 it"). A click on a held one asks nothing. Only the clean unused one is enabled.
  W17 question   .env (1,024 B), ignored/ (4,404,019 B, holding a link to a 5 MB file outside), secret.key (12 B, by
                 info/exclude), mine.gignored (3 B, by the user's global ignore file) and an ignored name that is not
                 UTF-8: "lost" holds ".env · 1 KB", "ignored/ · 4.2 MB", "secret.key · 12 B", "mine.gignored · 3 B"
                 and the fifth, escaped; title, texts and command as drawn; keyboard on Keep it; Enter and Escape
                 remove nothing. With more than 200,000 files in target/, every top-level ignored item is still named.
  W18 removing   Remove folder: one call, exactly `-C <repo> worktree remove <dir>`, from a pane in proj; every marker
                 from that pane; no -f, --force, branch -d or -D anywhere; the folder gone, the branch at its commit,
                 the link's target intact, the row gone. A worktree whose folder name is shell syntax goes the same
                 way and makes no m file.
  W19 changed    after the question opens, a new untracked file: Remove folder leaves the folder. A new ignored file:
                 the click removes nothing, "lost" now names it and the keyboard is on Keep it; the next click removes.
  W20 closing    a worktree's tab closed by Ctrl+Shift+W, the side row's × and the palette: every file of the folder,
                 the worktree list and the refs are unchanged, and Boltty runs no worktree command.
  W21 tab-typing a click in Branch, which then holds fix/x. Tab: the keyboard is on From; Ctrl+A and typing "other" makes
                 From "other" and leaves Branch. Shift+Tab: the keyboard is on Branch; Ctrl+A and typing "fix/y" makes
                 Branch "fix/y" and leaves From.

Prints one "PASS Wn name" or "FAIL Wn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted faults
(BOLTTY_CONTROL_FAULT, the window, and boltty-git's own for what it reads). Each must fail the check listed for it:
  W1 plus-opens-dialog          W2 disabled-still-opens ai-off-offers-agents     W3 shown-differs-from-run
  W4 dash-name-accepted mockup-name-rule     W5 list-runs-git-status dialog-runs-add     W6 boltty-runs-worktree-add
  W7 unquoted-branch unquoted-repo posix-quoting-in-fish      W8 task-controls-kept dash-task-accepted
  W9 bidi-raw chips-bidi-raw     W10 agent-starts-anyway     W11 reuses-empty-folder folder-checked-once
  W12 split-ignored template-ignored            W13 worktree-own-project        W14 trusts-gitdir-file
  W15 list-remembered    W16 staged-looks-clean nonutf8-skipped outside-process-ignored held-clickable
  W17 ignored-follows-symlink exclude-file-unread enter-removes
  W18 remove-forces remove-deletes-branch boltty-runs-remove unquoted-remove      W19 stale-ignored-list
  W20 close-removes-worktree                    W21 tab-keeps-typing
"""

import base64
import contextlib
import hashlib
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
sys.path.insert(0, str(REPO / "scripts/window-chrome"))
import chrome_harness
from chrome_harness import Fail, until
from side_window import SideWindow

chrome_harness.LOGICAL_W, chrome_harness.LOGICAL_H = 2000, 1000

ARGS = sys.argv[1:]


def own_view(win):
    """Makes the window's owner connection speak for the window: a hello naming the client id the window gave the
    server (its record's session-client line). Since window groups, a workspace_set from a connection that names no
    window moves only the shared view, not what this window shows, and workspace_get answers with that view."""
    if getattr(win, "_named_conn", None) is win.owner:
        return
    client = until(lambda: (win.landmark_lines("session-client").get(0) or {}).get("client"),
                   "the window's session-client line", 5)
    win.owner.call(3, "hello", client=client)
    win._named_conn = win.owner


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(
    arg("--app", os.environ.get("BOLTTY_BIN", REPO / "target/release/boltty"))
).resolve()
FAULT = arg("--fault")
ONLY = set((arg("--only") or "").split(",")) - {""}
KEEP = "--keep" in ARGS

REAL_GIT = "/usr/bin/git"
SHELLS = {"bash": "/bin/bash", "fish": "/usr/bin/fish", "zsh": "/usr/bin/zsh"}
AGENT = "Stand-in"
MENU = ["New tab", "New worktree tab…", "Start an agent in a new worktree…", "Worktrees of proj…"]
MENU_NOTE = "A worktree is a second folder of the same repository on its own branch."
OUTSIDE_NOTE = "This folder is not in a git repository."
NEW_BRANCH = "A new branch."
BAD_NAME = "Git does not accept this branch name."
FOLDER_EXISTS = "This folder exists. Choose another name."
HELD_CHANGES = "It has uncommitted changes"
LOST_TEXT = "The folder is deleted. Git has no copy of these ignored items, so they are lost:"
DEFAULT_TEMPLATE = "{repository}.worktrees/{branch}"
REFUSED = [
    "-x", "--force", "-b", "a b", "a..b", "a@{b", ".hid", "a/.b", "a//b", "x.lock", "a/", "/a", "a.",
    "a\tb", "a\x1bb",
]
HOSTILE = [
    "x;touch${IFS}m1", "x$(touch${IFS}m2)", "x`touch${IFS}m3`", "q';touch${IFS}m4;'", "a&&b|c>d",
    "bang!!x", 'dq"x', "br{a,b}", "pct%1",
]
# Every way a quoted word is usually broken out of, the backslash-quote that fish reads differently among them.
HOSTILE_TASK = "it's \"q\" $(touch m5) `touch m6` !! \\n ; & | \\' ; touch m8 ; echo '"
HOSTILE_REPO = "pro j's $(touch m7)"
SHELL_FILES = {f"m{n}" for n in range(1, 10)}

# The recorder every stand-in shares: one JSON line with the process ancestry, each [pid, parent, tty, name].
RECORDER = """\
import json, os, sys

def chain():
    rows, pid = [], os.getpid()
    while pid > 1 and len(rows) < 64:
        try:
            text = open(f"/proc/{pid}/stat").read()
        except OSError:
            break
        name = text[text.index("(") + 1:text.rindex(")")]
        fields = text[text.rindex(")") + 2:].split()
        rows.append([pid, int(fields[1]), int(fields[4]), name])
        pid = int(fields[1])
    return rows

def record(log, **entry):
    with open(log, "a", encoding="utf-8") as out:
        out.write(json.dumps({**entry, "chain": chain()}) + "\\n")
"""

NAMES = {
    "W1": "entries",
    "W2": "disabled",
    "W3": "dialog",
    "W4": "refused",
    "W5": "nothing",
    "W6": "who-runs",
    "W7": "names",
    "W8": "task",
    "W9": "hidden",
    "W10": "failure",
    "W11": "occupied",
    "W12": "options",
    "W13": "grouping",
    "W14": "not-ours",
    "W15": "found",
    "W16": "held",
    "W17": "question",
    "W18": "removing",
    "W19": "changed",
    "W20": "closing",
    "W21": "tab-typing",
}
FAULTS = {
    "plus-opens-dialog": "W1",
    "disabled-still-opens": "W2",
    "ai-off-offers-agents": "W2",
    "shown-differs-from-run": "W3",
    "dash-name-accepted": "W4",
    "mockup-name-rule": "W4",
    "list-runs-git-status": "W5",
    "dialog-runs-add": "W5",
    "boltty-runs-worktree-add": "W6",
    "unquoted-branch": "W7",
    "unquoted-repo": "W7",
    "posix-quoting-in-fish": "W7",
    "task-controls-kept": "W8",
    "dash-task-accepted": "W8",
    "bidi-raw": "W9",
    "chips-bidi-raw": "W9",
    "agent-starts-anyway": "W10",
    "reuses-empty-folder": "W11",
    "folder-checked-once": "W11",
    "split-ignored": "W12",
    "template-ignored": "W12",
    "worktree-own-project": "W13",
    "trusts-gitdir-file": "W14",
    "list-remembered": "W15",
    "staged-looks-clean": "W16",
    "nonutf8-skipped": "W16",
    "outside-process-ignored": "W16",
    "held-clickable": "W16",
    "ignored-follows-symlink": "W17",
    "exclude-file-unread": "W17",
    "enter-removes": "W17",
    "remove-forces": "W18",
    "remove-deletes-branch": "W18",
    "boltty-runs-remove": "W18",
    "unquoted-remove": "W18",
    "stale-ignored-list": "W19",
    "close-removes-worktree": "W20",
    "tab-keeps-typing": "W21",
}
# What a check can end in when the window does not do what it expects: each is that check's failure, never the gate's.
ERRORS = (
    AttributeError,
    Fail,
    KeyError,
    IndexError,
    TypeError,
    ValueError,
    OSError,
    RuntimeError,
    subprocess.SubprocessError,
)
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


def wait(test, seconds, step=0.1):
    deadline = time.monotonic() + seconds
    while True:
        value = test()
        if value or time.monotonic() >= deadline:
            return value
        time.sleep(step)


def drawn(line):
    return bool(line) and line.get("box") not in (None, [0, 0, 0, 0])


# ---------------------------------------------------------------- the fixtures, with the real git


QUIET_GIT = [
    "-c", "core.hooksPath=/dev/null", "-c", "core.fsmonitor=false", "-c", "filter.mark.smudge=cat",
    "-c", "filter.mark.clean=cat", "-c", "filter.mark.required=false", "-c", "protocol.file.allow=always",
]


def git_env(extra=None):
    env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
    env.update(
        GIT_CONFIG_NOSYSTEM="1",
        GIT_CONFIG_GLOBAL=os.devnull,
        XDG_CONFIG_HOME="/nonexistent",
        GIT_AUTHOR_NAME="gate",
        GIT_AUTHOR_EMAIL="gate@example.invalid",
        GIT_COMMITTER_NAME="gate",
        GIT_COMMITTER_EMAIL="gate@example.invalid",
        **(extra or {}),
    )
    return env


def git(folder, *args):
    """The gate's own git: the real one, with every program the fixture names turned off."""
    return subprocess.run(
        [REAL_GIT, *QUIET_GIT, *args],
        cwd=folder, env=git_env(), check=True, capture_output=True, text=True,
    ).stdout


def tools(work):
    """The marker program, the stand-in git and the stand-in agent under `work`/tools; returns that folder."""
    root = work / "tools"
    (root / "bin").mkdir(parents=True)
    (root / "recorder.py").write_text(RECORDER)
    head = f"#!/usr/bin/python3 -B\nimport os, sys\nsys.path.insert(0, {str(root)!r})\nfrom recorder import record\n"
    programs = {
        root / "marker": (
            f"record({str(work / 'markers.jsonl')!r}, name=sys.argv[1])\n"
            "if '--pass' in sys.argv:\n    sys.stdout.buffer.write(sys.stdin.buffer.read())\n"
            "if '--fail' in sys.argv:\n    sys.exit(1)\n"
        ),
        root / "bin/git": (
            f"record({str(work / 'git-calls.jsonl')!r}, argv=sys.argv[1:], cwd=os.getcwd())\n"
            f"os.execv({REAL_GIT!r}, ['git', *sys.argv[1:]])\n"
        ),
        root / "bin/stand-agent": (
            f"record({str(work / 'agent-calls.jsonl')!r}, argv=sys.argv[1:])\nprint('stand-in agent ran')\n"
        ),
    }
    for path, body in programs.items():
        path.write_text(head + body)
        path.chmod(0o755)
    return root


def make_repo(folder):
    """The fixture repository at `folder` and its worktrees, before any program is named."""
    folder.mkdir(parents=True)
    git(folder, "init", "-q", "-b", "main")
    (folder / "src").mkdir()
    (folder / "README").write_text("readme\n")
    (folder / "src/main.rs").write_text("fn main() {}\n")
    (folder / "a.mk").write_text("data\n")
    (folder / ".gitattributes").write_text("*.mk filter=mark\n")
    (folder / ".gitignore").write_text(".env\nignored/\ntarget/\n*.cache\n")
    git(folder, "add", "-A")
    git(folder, "commit", "-q", "-m", "start")
    trees = Path(f"{folder}.worktrees")
    git(folder, "worktree", "add", "-q", "-b", "side-lines", str(trees / "side-lines"))
    for number in (1, 2):
        git(trees / "side-lines", "commit", "-q", "--allow-empty", "-m", f"side {number}")
    git(folder, "worktree", "add", "-q", "-b", "tab-names", str(trees / "tab-names"))
    git(folder, "branch", "release-notes")


def arm(folder, root, failing=False):
    """Names a program for everything git runs in `folder`; each writes a marker. `failing` breaks the checkout."""
    marker = root / "marker"
    for hook in ("post-checkout", "post-index-change", "reference-transaction"):
        path = folder / ".git/hooks" / hook
        path.write_text(f'#!/bin/sh\nexec "{marker}" {hook}\n')
        path.chmod(0o755)
    monitor = folder / ".git/hooks/monitor"
    monitor.write_text(f'#!/bin/sh\n"{marker}" fsmonitor\nexit 1\n')
    monitor.chmod(0o755)
    quoted = str(marker).replace("'", "'\\''")
    smudge = f"'{quoted}' smudge {'--fail' if failing else '--pass'}"
    for key, value in (
        ("filter.mark.smudge", smudge),
        ("filter.mark.clean", f"'{quoted}' clean --pass"),
        ("filter.mark.required", "true" if failing else "false"),
        ("core.fsmonitor", str(monitor)),
    ):
        subprocess.run(
            [REAL_GIT, "config", key, value], cwd=folder, env=git_env(), check=True, capture_output=True
        )


def lines(path):
    if not path.exists():
        return []
    found = []
    for line in path.read_text(encoding="utf-8", errors="surrogateescape").splitlines():
        with contextlib.suppress(ValueError):
            found.append(json.loads(line))
    return found


def positive_control():
    """Why the fixture proves nothing, or None: real git on an armed copy must run the repository's programs."""
    work = Path(tempfile.mkdtemp(prefix="boltty-wt-control-"))
    try:
        root = tools(work)
        repo = work / "proj"
        make_repo(repo)
        arm(repo, root)
        log = work / "markers.jsonl"

        def ran(folder, *args):
            log.unlink(missing_ok=True)
            subprocess.run([REAL_GIT, *args], cwd=folder, env=git_env(), check=True, capture_output=True)
            return {line["name"] for line in lines(log)}

        added = ran(repo, "worktree", "add", "-q", "-b", "control", str(work / "control"))
        time.sleep(1.1)
        (work / "control/a.mk").touch()
        status = ran(work / "control", "status", "--porcelain")
        removed = ran(repo, "worktree", "remove", str(work / "control"))
        for what, found, want in (
            ("worktree add", added, {"post-checkout", "smudge"}),
            ("status", status, {"clean", "fsmonitor"}),
            # The status above refreshed the index, so the clean filter has nothing left to run for; the fsmonitor and the
            # hooks still run, and they are what a removal must not run from Boltty.
            ("worktree remove", removed, {"fsmonitor"}),
        ):
            if not want <= found:
                return f"harness: {what} ran {sorted(found)}, not {sorted(want)}, so the markers prove nothing"
        return None
    finally:
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)


def tree_hash(folder):
    """One digest of every file and link under `folder`, names and modes included."""
    digest = hashlib.sha256()
    for path in sorted(Path(folder).rglob("*"), key=lambda p: os.fsencode(p)):
        digest.update(os.fsencode(path.relative_to(folder)) + b"\0")
        if path.is_symlink():
            digest.update(os.fsencode(os.readlink(path)))
        elif path.is_file():
            digest.update(str(path.stat().st_mode).encode() + path.read_bytes())
    return digest.hexdigest()


# ---------------------------------------------------------------- the window


class Window:
    """One window on the fixture repository. Panes are the server's tab ids."""

    def __init__(self, shell="bash", repo="proj", failing=False, search_path=None, **settings):
        self.work = Path(tempfile.mkdtemp(prefix="boltty-wt-"))
        self.shell = shell
        self.outside = []
        self.win = None
        try:
            self.start(repo, failing, search_path, settings)
        except BaseException:
            self.close()
            raise

    def start(self, repo, failing, search_path, settings):
        self.tools = tools(self.work)
        config = {
            "tab_style": "vertical", "tab_groups": "project", "tools_panel": "off", "new_window_panes": 1,
            "restore_layout": False, "animations": False, "cursor_blink": "off",
            "ask_before_closing": False, "agents": [{"name": AGENT, "command": "stand-agent"}], **settings,
        }
        env = {
            "SHELL": SHELLS[self.shell],
            "PATH": search_path or f"{self.tools}/bin:/usr/bin:/bin",
        }
        self.win = SideWindow(self.work, APP, config, fault=FAULT, extra_env=env, keep=KEEP)
        until(lambda: self.win.screen("main-window"), "the window draws", 20)
        self.home = self.win.work / "home"
        self.hih = self.home / "HIH"
        self.repo = self.hih / repo
        self.trees = Path(f"{self.repo}.worktrees")
        make_repo(self.repo)
        arm(self.repo, self.tools, failing)
        for name in ("markers", "git-calls", "agent-calls"):
            (self.work / f"{name}.jsonl").unlink(missing_ok=True)
        (self.home / ".zshrc").write_text("PS1='$ '\ncd ~/HIH\n")
        fish = self.win.work / "config/fish"
        fish.mkdir(parents=True, exist_ok=True)
        (fish / "config.fish").write_text("function fish_greeting; end\ncd ~/HIH\n")
        if self.shell != "bash":
            # The first shell started before its settings were written; the checks use a second one.
            self.keys("ctrl+shift+t")
            until(lambda: len(self.groups()) == 2, "a second tab", 15)
            time.sleep(2)

    def close(self):
        for process in self.outside:
            process.kill()
            process.wait()
        try:
            if self.win is not None:
                self.win.close()
        finally:
            if not KEEP:
                shutil.rmtree(self.work, ignore_errors=True)

    # panes

    def groups(self):
        return self.win.workspace()["groups"]

    def focused(self):
        space = self.win.workspace()
        return space["groups"][space["active"]]["focus"]

    def focus_tab(self, index):
        own_view(self.win)
        space = self.win.workspace()
        self.win.owner.call(3, "workspace_set", revision=space["revision"], groups=space["groups"], active=index)
        until(lambda: self.win.workspace()["active"] == index, f"tab {index} active", 5)
        # The window learns of a tab set over the socket from its status read, once a second.
        time.sleep(1.6)

    def send(self, pane, text):
        data = base64.b64encode(text.encode()).decode()
        self.win.owner.call(3, "input", tab_id=pane, data=data)

    def cd(self, folder, pane=None):
        """Takes the focused pane (or `pane`) to `folder`, a path below ~/HIH given without shell syntax in it."""
        pane = pane or self.focused()
        quoted = str(folder).replace("\\", "\\\\").replace("'", "\\'") if self.shell == "fish" else str(folder).replace("'", "'\\''")
        self.send(pane, f"cd '{quoted}'\n")
        until(lambda: self.win.cwd(pane) == str(folder), f"a pane in {folder}", 15)
        time.sleep(1.2)
        return pane

    def add_tab(self, folder):
        count = len(self.groups())
        self.keys("ctrl+shift+t")
        until(lambda: len(self.groups()) > count, "a new tab", 15)
        time.sleep(1.5)
        return self.cd(folder)

    def shell_pid(self, pane):
        out = self.work / f"shell-{time.monotonic_ns()}"
        variable = "$fish_pid" if self.shell == "fish" else "$$"
        self.send(pane, f"echo {variable} > '{out}'\n")
        until(lambda: out.exists() and out.read_text().strip(), "the shell's pid", 10)
        return int(out.read_text())

    # the logs

    def markers(self):
        return lines(self.work / "markers.jsonl")

    def calls(self):
        return lines(self.work / "git-calls.jsonl")

    def agent_calls(self):
        return lines(self.work / "agent-calls.jsonl")

    def worktree_calls(self, verb):
        return [c for c in self.calls() if "worktree" in c["argv"] and verb in c["argv"]]

    def from_pane(self, line):
        """Whether the line's process ran in a pane: below a shell the server started on the process's terminal."""
        chain = line["chain"]
        tty = chain[0][2]
        return any(
            parent == self.win.server and terminal == tty and tty != 0 and name in SHELLS
            for _, parent, terminal, name in chain
        )

    def by_boltty(self, line):
        ours = {self.win.server, self.win.process.pid}
        return not self.from_pane(line) and any(row[0] in ours for row in line["chain"])

    def boltty_git(self):
        """The git commands Boltty ran itself, other than the branch listing its completion may run."""
        return [c["argv"] for c in self.calls() if self.by_boltty(c) and "for-each-ref" not in c["argv"]]

    def refs(self):
        return git(self.repo, "for-each-ref", "--format=%(refname) %(objectname)")

    def worktrees(self):
        return git(self.repo, "worktree", "list", "--porcelain")

    # input and the record

    def keys(self, *keys):
        self.win.x("windowfocus", "--sync", self.win.wid)
        self.win.key(*keys)

    def paste(self, text):
        subprocess.run(
            ["xclip", "-selection", "clipboard"], input=text.encode("utf-8", "surrogateescape"), env=self.win.env,
            check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=10,
        )
        self.keys("ctrl+v")
        time.sleep(0.4)

    def shown(self, name):
        line = self.win.landmark_lines(name).get(0)
        return line if drawn(line) else None

    def text_of(self, name):
        return (self.win.landmark_lines(name).get(0) or {}).get("text", "")

    def controls(self, screen):
        return (self.win.screen(screen) or {}).get("controls", [])

    def control(self, screen, label, group=None, kind=None):
        return next(
            (
                c for c in self.controls(screen)
                if c.get("label") == label
                and (group is None or c.get("group") == group)
                and (kind is None or c.get("kind") == kind)
            ),
            None,
        )

    def need(self, screen, label, group=None, kind=None, seconds=3):
        found = wait(lambda: self.control(screen, label, group, kind), seconds)
        if not found:
            raise Fail(f"no {label!r} control on the {screen} screen")
        return found

    def click(self, screen, label, group=None):
        self.win.click_box(self.need(screen, label, group)["box"])

    # the menu and the dialog

    def menu(self):
        self.click("main-window", "More ways to open a tab")
        until(lambda: self.controls("plus-menu") and (self.win.screen("plus-menu") or {}).get("popover"),
              "the arrow's menu opens", 3)

    def dialog(self, entry="New worktree tab…"):
        self.menu()
        self.click("plus-menu", entry)
        until(lambda: self.shown("worktree-dialog"), "the worktree dialog opens", 5)
        time.sleep(0.6)

    def field(self, label):
        return (self.control("worktree-dialog", label, kind="field") or {}).get("field_text")

    def fill(self, label, text):
        self.click("worktree-dialog", label)
        self.keys("ctrl+a")
        if text:
            self.paste(text)
        else:
            self.keys("BackSpace")
        time.sleep(0.4)

    def can_create(self):
        return bool(self.need("worktree-dialog", "Create").get("enabled"))

    def agent(self, name):
        self.click("worktree-dialog", name, "worktree-start")
        time.sleep(0.3)

    def create(self, how="click"):
        """Presses Create and returns the new tab's pane."""
        before = len(self.groups())
        if how == "click":
            self.click("worktree-dialog", "Create")
        else:
            self.keys("Return")
        until(lambda: len(self.groups()) > before, "Create opens a tab", 20)
        return self.focused()

    def in_folder(self, pane, folder, seconds=20):
        return wait(lambda: self.win.cwd(pane) == str(folder), seconds)

    def tilde(self, path):
        return "~" + str(path)[len(str(self.home)):]

    # the list and the Remove question

    def open_list(self):
        self.menu()
        self.click("plus-menu", f"Worktrees of {self.repo.name}…")
        until(lambda: self.shown("worktree-list") and self.rows(), "the list of worktrees opens", 5)
        time.sleep(1.0)

    def rows(self):
        found = self.win.landmark_lines("worktree-row")
        return {line.get("branch"): (index, line) for index, line in found.items() if drawn(line)}

    def remove_button(self, branch):
        index, _ = until(lambda: self.rows().get(branch), f"a row for {branch}", 5)
        return self.need("worktree-list", "Remove…", f"worktree-row:{index}")

    def ask_remove(self, branch):
        self.win.click_box(self.remove_button(branch)["box"])
        until(lambda: self.shown("worktree-remove"), f"the Remove question for {branch}", 5)
        time.sleep(1.0)
        return self.shown("worktree-remove")

    def on_keep(self):
        screen = self.win.screen("worktree-remove") or {}
        keep = self.control("worktree-remove", "Keep it")
        return bool(keep) and screen.get("focus") == keep.get("id")


@contextlib.contextmanager
def opened(**options):
    window = Window(**options)
    try:
        yield window
    finally:
        window.close()


def part(wrong, name, body, **options):
    """Runs one part of a check in a window of its own, prefixing what was wrong with the part's name."""
    try:
        with opened(**options) as w:
            found = body(w)
    except ERRORS as error:
        found = [f"stopped: {type(error).__name__}: {error}"]
    wrong += [f"({name}) {item}" for item in found]


def in_repo(w):
    w.cd(w.repo)


def made_files(w):
    """Files named like what the hostile names would make."""
    return sorted(str(p) for p in w.work.rglob("m[1-9]") if p.name in SHELL_FILES)


def branch_of(folder):
    return git(folder, "symbolic-ref", "--short", "HEAD").strip()


# ---------------------------------------------------------------- creating


def w1(wrong):
    def body(w):
        in_repo(w)
        found = []
        count = len(w.groups())
        w.click("main-window", "New tab")
        if not wait(lambda: len(w.groups()) == count + 1, 5):
            found.append("New tab alone did not make one tab")
        time.sleep(1.0)
        if w.shown("worktree-dialog"):
            found.append("New tab alone opened the dialog")
        w.focus_tab(0)
        w.menu()
        labels = [c.get("label") for c in w.controls("plus-menu") if c.get("kind") == "menu-item"]
        if labels != MENU:
            found.append(f"menu {labels}, want {MENU}")
        if w.text_of("plus-menu-note") != MENU_NOTE:
            found.append(f"note {w.text_of('plus-menu-note')!r}")
        w.keys("Escape")
        w.keys("ctrl+shift+p")
        until(lambda: (w.win.screen("palette") or {}).get("popover"), "the palette opens", 3)
        w.win.type("worktree")
        time.sleep(0.8)
        listed = {c.get("label") for c in w.controls("palette") if c.get("kind") == "palette-row"}
        missing = {"New worktree tab", "Start an agent in a new worktree", "Worktrees"} - listed
        if missing:
            found.append(f"the palette lacks {sorted(missing)}")
        w.keys("Escape")
        w.keys("ctrl+shift+g")
        until(lambda: (w.win.screen("agent-picker") or {}).get("popover"), "the agent picker opens", 3)
        switch = w.need("agent-picker", "New git worktree")
        w.win.click_box(switch["box"])
        if not wait(lambda: (w.control("agent-picker", "New git worktree") or {}).get("checked"), 2):
            found.append("the picker's New git worktree does not switch on")
        w.keys("Return")
        if not wait(lambda: w.shown("worktree-dialog"), 3):
            return [*found, "Enter in the picker opened no worktree dialog"]
        if not (w.control("worktree-dialog", AGENT, "worktree-start") or {}).get("checked"):
            found.append(f"the dialog does not have {AGENT} chosen")
        return found

    part(wrong, "entries", body)


def disabled_entries(w, note_test, what):
    w.menu()
    found = []
    for label in MENU[1:3]:
        item = w.need("plus-menu", label)
        if item.get("enabled"):
            found.append(f"{label!r} is enabled {what}")
    note = w.text_of("plus-menu-note")
    if not note_test(note):
        found.append(f"note {note!r} {what}")
    item = w.control("plus-menu", MENU[1])
    w.win.click_box(item["box"])
    time.sleep(1.0)
    if w.shown("worktree-dialog"):
        found.append(f"a click opened the dialog {what}")
    return found


def w2(wrong):
    part(wrong, "outside", lambda w: disabled_entries(w, lambda n: n == OUTSIDE_NOTE, "outside a repository"))

    farm = Path(tempfile.mkdtemp(prefix="boltty-wt-nogit-"))
    try:
        for program in Path("/usr/bin").iterdir():
            if not program.name.startswith("git"):
                (farm / program.name).symlink_to(program)

        def no_git(w):
            in_repo(w)
            return disabled_entries(w, lambda n: "git" in n and n != OUTSIDE_NOTE, "without git")

        part(wrong, "no git", no_git, search_path=str(farm))
    finally:
        shutil.rmtree(farm, ignore_errors=True)

    def ai_off(w):
        in_repo(w)
        w.dialog()
        found = []
        offered = [c.get("label") for c in w.controls("worktree-dialog") if c.get("group") == "worktree-start"]
        if [label for label in offered if label != "Shell"]:
            found.append(f"with AI features off the dialog offers {offered}")
        if w.control("worktree-dialog", "Task", kind="field"):
            found.append("with AI features off the dialog has a Task field")
        return found

    part(wrong, "AI off", ai_off, post_ai=True)


def evaluate(w, command):
    """What `command`, as the dialog shows it, runs: bash with stand-ins that only record, in a scratch home.
    Returns (git's arguments, the agent's arguments), the scratch home's paths written as the real home's."""
    root = w.work / "evaluate"
    home = root / "home"
    (home / "HIH/proj").mkdir(parents=True)
    stand = root / "bin"
    stand.mkdir()
    (stand / "git").write_text(
        "#!/usr/bin/python3\nimport json, os, sys\n"
        f"open({str(root / 'git')!r}, 'w').write(json.dumps(sys.argv[1:]))\n"
        "if 'add' in sys.argv:\n    os.makedirs(sys.argv[-2], exist_ok=True)\n"
    )
    (stand / "stand-agent").write_text(
        f"#!/usr/bin/python3\nimport json, sys\nopen({str(root / 'agent')!r}, 'w').write(json.dumps(sys.argv[1:]))\n"
    )
    for program in stand.iterdir():
        program.chmod(0o755)
    text = command.replace(str(w.home), str(home))
    subprocess.run(
        ["/bin/bash", "--norc", "--noprofile", "-c", text], cwd=home / "HIH/proj",
        env={"HOME": str(home), "PATH": f"{stand}:/usr/bin:/bin"}, check=True, capture_output=True, timeout=30,
    )

    def read(name):
        path = root / name
        if not path.exists():
            return None
        return [a.replace(str(home), str(w.home)) for a in json.loads(path.read_text())]

    return read("git"), read("agent")


def w3(wrong):
    def body(w):
        in_repo(w)
        w.dialog()
        found = []
        if w.field("From") != "main":
            found.append(f"From {w.field('From')!r}, want 'main'")
        w.fill("Branch", "fix/find-wrap")
        if w.text_of("worktree-help") != NEW_BRANCH:
            found.append(f"help {w.text_of('worktree-help')!r}")
        folder = w.trees / "fix-find-wrap"
        if w.field("Folder") != w.tilde(folder):
            found.append(f"Folder {w.field('Folder')!r}, want {w.tilde(folder)!r}")
        w.agent(AGENT)
        task = "Make find wrap at both ends"
        w.fill("Task", task)
        shown = w.text_of("worktree-command")
        if not shown:
            return [*found, "no command is shown"]
        shown_git, shown_agent = evaluate(w, shown)
        pane = w.create()
        if not w.in_folder(pane, folder):
            return [*found, f"the new pane is in {w.win.cwd(pane)!r}, want {folder}"]
        until(w.agent_calls, "the agent runs", 15)
        calls = w.worktree_calls("add")
        real_git = calls[0]["argv"] if calls else None
        real_agent = w.agent_calls()[0]["argv"]
        want = ["-C", str(w.repo), "worktree", "add", "-b", "fix/find-wrap", str(folder), "main"]
        if real_git != want:
            found.append(f"git ran {real_git}, want {want}")
        if real_agent != [task]:
            found.append(f"the agent got {real_agent}")
        if (shown_git, shown_agent) != (real_git, real_agent):
            found.append(f"the shown command runs git {shown_git} and the agent {shown_agent}, not what ran")
        return found

    part(wrong, "dialog", body)


def w4(wrong):
    wrong_table = []
    for name in REFUSED:
        said = subprocess.run(
            [REAL_GIT, "check-ref-format", "--branch", name], env=git_env(), capture_output=True, check=False
        )
        if said.returncode == 0:
            wrong_table.append(f"harness: git accepts {name!r}")
    wrong += wrong_table

    def body(w):
        in_repo(w)
        refs, trees, folders = w.refs(), w.worktrees(), sorted(w.hih.rglob("*"))
        tabs = len(w.groups())
        w.dialog()
        found = []
        for name, want in [("", "Name the branch."), *((n, BAD_NAME) for n in REFUSED)]:
            w.fill("Branch", name)
            said = w.text_of("worktree-help")
            if said != want:
                found.append(f"{name!r}: help {said!r}")
            if w.can_create():
                found.append(f"{name!r}: Create is enabled")
            w.keys("Return")
            w.click("worktree-dialog", "Create")
            time.sleep(0.5)
            if len(w.groups()) != tabs or not w.shown("worktree-dialog"):
                return [*found, f"{name!r}: Enter or a click created"]
        w.fill("Branch", "good\nrm -r x")
        time.sleep(1.5)
        if len(w.groups()) != tabs:
            found.append("a pasted newline created")
        time.sleep(1.0)
        if w.markers() or w.worktree_calls("add"):
            found.append("a marker or a worktree call appeared")
        if (w.refs(), w.worktrees(), sorted(w.hih.rglob("*"))) != (refs, trees, folders):
            found.append("refs, worktrees or folders changed")
        return found

    part(wrong, "names", body)


def w5(wrong):
    def body(w):
        in_repo(w)
        time.sleep(1.1)
        # Newer than the index, so a status by git would have to run the clean filter again.
        for folder in (w.repo, w.trees / "tab-names"):
            (folder / "a.mk").touch()
        (w.work / "markers.jsonl").unlink(missing_ok=True)
        refs, trees, folders = w.refs(), w.worktrees(), sorted(w.hih.rglob("*"))
        w.dialog()
        w.fill("Branch", HOSTILE[1])
        w.agent(AGENT)
        w.agent("Shell")
        w.fill("Folder", str(w.hih / "elsewhere"))
        time.sleep(10)
        w.keys("Escape")
        until(lambda: not w.shown("worktree-dialog"), "Escape closes the dialog", 3)
        w.open_list()
        time.sleep(3)
        w.ask_remove("tab-names")
        w.click("worktree-remove", "Keep it")
        time.sleep(1)
        w.keys("Escape")
        time.sleep(3)
        found = []
        if w.markers():
            found.append(f"repository programs ran: {sorted({m['name'] for m in w.markers()})}")
        if w.worktree_calls("add") or w.worktree_calls("remove"):
            found.append("a worktree add or remove call was made")
        if w.boltty_git():
            found.append(f"Boltty ran git: {w.boltty_git()[:3]}")
        if (w.refs(), w.worktrees(), sorted(w.hih.rglob("*"))) != (refs, trees, folders):
            found.append("refs, worktrees or folders changed")
        return found

    part(wrong, "nothing", body)


def w6(wrong):
    def body(w):
        in_repo(w)
        w.dialog()
        w.agent("Shell")
        w.fill("Branch", "find-wrap")
        pane = w.create()
        folder = w.trees / "find-wrap"
        if not w.in_folder(pane, folder):
            return [f"the new pane is in {w.win.cwd(pane)!r}, want {folder}"]
        time.sleep(1.5)
        text = w.win.pane_text(pane)
        shell = w.shell_pid(pane)
        found = []

        def here(line):
            return any(row[0] == shell for row in line["chain"])

        names = {m["name"] for m in w.markers()}
        if not {"post-checkout", "smudge"} <= names:
            found.append(f"markers {sorted(names)}, want post-checkout and smudge among them")
        elsewhere = sorted({m["name"] for m in w.markers() if not here(m)})
        if elsewhere:
            found.append(f"markers not from the new pane: {elsewhere}")
        adds = w.worktree_calls("add")
        if len(adds) != 1 or not here(adds[0]):
            found.append(f"{len(adds)} worktree add calls, from the new pane: {[here(c) for c in adds]}")
        if "Preparing worktree" not in text:
            found.append("git's 'Preparing worktree' is not in the pane")
        return found

    part(wrong, "who", body)


def create_one(w, branch, folder=None, task=HOSTILE_TASK):
    """Creates `branch` with the stand-in agent from the first pane in the repository and returns what was wrong."""
    w.focus_tab(w.repo_tab)
    w.dialog()
    w.fill("Branch", branch)
    if folder is not None:
        w.fill("Folder", str(folder))
    else:
        folder = w.trees / branch.replace("/", "-")
    w.agent(AGENT)
    w.fill("Task", task)
    seen = len(w.agent_calls())
    pane = w.create()
    found = []
    if not wait(lambda: len(w.agent_calls()) > seen, 20):
        found.append(f"{branch!r}: the agent never ran")
    if not w.in_folder(pane, folder, 5):
        found.append(f"{branch!r}: the pane is in {w.win.cwd(pane)!r}, want {str(folder)!r}")
    elif branch_of(folder) != branch:
        found.append(f"{branch!r}: the worktree is on {branch_of(folder)!r}")
    calls = w.agent_calls()[seen:]
    if calls and calls[0]["argv"] != [task]:
        found.append(f"{branch!r}: the agent got {calls[0]['argv']!r}")
    return found


def quoting_run(names, odd_folder=True):
    def body(w):
        in_repo(w)
        w.repo_tab = w.win.workspace()["active"]
        found = []
        for branch in names:
            try:
                found += create_one(w, branch)
            except ERRORS as error:
                return [*found, f"{branch!r}: stopped: {error}"]
        if odd_folder:
            found += create_one(w, "odd-folder", w.hih / "odd o'q $HOME \\x\\\\y")
        if made_files(w):
            found.append(f"a name ran as shell syntax: {made_files(w)}")
        return found

    return body


def w7(wrong):
    for shell in SHELLS:
        part(wrong, shell, quoting_run(HOSTILE), shell=shell)
    part(wrong, "hostile repository folder", quoting_run(["plain-name"], odd_folder=False), repo=HOSTILE_REPO)


def w8(wrong):
    def controls(w):
        in_repo(w)
        w.dialog()
        w.fill("Branch", "bytes")
        w.agent(AGENT)
        w.fill("Task", "a\x1b[201~b\x03c\rd\te")
        want = "a[201~bcde"
        found = []
        if w.field("Task") != want:
            found.append(f"the field holds {w.field('Task')!r}, want {want!r}")
        w.create()
        if not wait(w.agent_calls, 20):
            return [*found, "the agent never ran"]
        time.sleep(2)
        got = [c["argv"] for c in w.agent_calls()]
        if got != [[want]]:
            found.append(f"the agent ran with {got!r}, want [[{want!r}]]")
        return found

    def dash(w):
        in_repo(w)
        tabs = len(w.groups())
        w.dialog()
        w.fill("Branch", "dash")
        w.agent(AGENT)
        w.fill("Task", "--dangerously-skip-permissions")
        found = []
        if w.can_create():
            found.append("Create is enabled for a task that starts with '-'")
        if not w.text_of("worktree-task-help"):
            found.append("no reason under the task")
        w.keys("Return")
        time.sleep(2)
        if len(w.groups()) != tabs or w.agent_calls():
            found.append("it was created")
        return found

    part(wrong, "controls", controls)
    part(wrong, "leading dash", dash)


def w9(wrong):
    def body(w):
        in_repo(w)
        w.dialog()
        w.agent("Shell")
        mark = len(w.win.records())
        w.fill("Branch", "safe\u202egnp.txt")

        def raw():
            found = []

            def walk(value, key, where):
                if isinstance(value, str) and "\u202e" in value and key != "field_text":
                    found.append(f"{where}.{key}")
                elif isinstance(value, dict):
                    for k, v in value.items():
                        walk(v, k, where)
                elif isinstance(value, list):
                    for v in value:
                        walk(v, key, where)

            for line in w.win.records()[mark:]:
                walk(line, "", line.get("name") or line.get("screen") or line.get("record"))
            return sorted(set(found))

        if not w.text_of("worktree-command"):
            return ["no command is shown"]
        pane = w.create()
        until(lambda: (w.win.cwd(pane) or "").startswith(str(w.trees)), "the pane moves into the worktree", 20)
        time.sleep(2)
        w.open_list()
        branch = next((b for b in w.rows() if b and b.startswith("safe")), None)
        problems = []
        if branch is None:
            problems.append(f"no list row for the branch: {sorted(w.rows())}")
        if raw():
            problems.append(f"U+202E drawn or recorded raw in {raw()}")
        return problems

    part(wrong, "bidi", body)


def w10(wrong):
    def body(w):
        in_repo(w)
        w.dialog()
        w.fill("Branch", "broken")
        w.agent(AGENT)
        w.fill("Task", "never")
        pane = w.create()
        until(lambda: w.worktree_calls("add"), "git runs", 20)
        time.sleep(5)
        found = []
        if w.win.cwd(pane) != str(w.repo):
            found.append(f"the pane is in {w.win.cwd(pane)!r}, want the repository")
        text = w.win.pane_text(pane)
        if "error" not in text and "fatal" not in text:
            found.append("git's error is not on the pane")
        if w.agent_calls():
            found.append("the agent started although the command failed")
        marked = [tab for tab, line in w.win.rows_by_tab().items() if line.get("worktree")]
        if marked:
            found.append(f"tabs marked as a worktree: {marked}")
        return found

    for shell in ("bash", "fish"):
        part(wrong, shell, body, shell=shell, failing=True)


def w11(wrong):
    def existing(w):
        in_repo(w)
        w.dialog()
        w.agent("Shell")
        w.fill("Branch", "release-notes")
        found = []
        if w.text_of("worktree-help") != "An existing branch: it will be checked out.":
            found.append(f"help {w.text_of('worktree-help')!r}")
        pane = w.create()
        folder = w.trees / "release-notes"
        if not w.in_folder(pane, folder):
            return [*found, "the pane did not move into the worktree"]
        want = ["-C", str(w.repo), "worktree", "add", str(folder), "release-notes"]
        got = [c["argv"] for c in w.worktree_calls("add")]
        if got != [want]:
            found.append(f"git ran {got}, want [{want}]")
        return found

    def taken(w):
        in_repo(w)
        w.dialog()
        w.fill("Branch", "side-lines")
        folder = w.trees / "side-lines"
        want = f"It is already in {w.tilde(folder)}."
        found = []
        if w.text_of("worktree-help") != want:
            found.append(f"help {w.text_of('worktree-help')!r}, want {want!r}")
        tabs = len(w.groups())
        w.click("worktree-dialog", "Open that worktree")
        if not wait(lambda: len(w.groups()) == tabs + 1, 10):
            return [*found, "Open that worktree opened no tab"]
        if not w.in_folder(w.focused(), folder):
            found.append("its shell is not in the worktree")
        if w.worktree_calls("add"):
            found.append("a worktree add ran")
        return found

    def occupied(w):
        in_repo(w)
        precious = w.home / "precious"
        precious.mkdir()
        (precious / "keep").write_text("keep\n")
        (w.trees / "has-file").mkdir()
        (w.trees / "has-file/x").write_text("x\n")
        (w.trees / "empty").mkdir()
        (w.trees / "a-link").symlink_to(precious)
        git(w.repo, "worktree", "add", "-q", "-b", "a/b", str(w.trees / "a-b"))
        before = tree_hash(w.trees), tree_hash(precious)
        w.dialog()
        w.agent("Shell")
        found = []
        for name in ("has-file", "empty", "a-link", "a-b"):
            w.fill("Branch", name)
            if w.text_of("worktree-folder-help") != FOLDER_EXISTS:
                found.append(f"{name}: folder help {w.text_of('worktree-folder-help')!r}")
            if w.can_create():
                found.append(f"{name}: Create is enabled")
        w.keys("Return")
        time.sleep(1.5)
        if (tree_hash(w.trees), tree_hash(precious)) != before:
            found.append("an existing folder or a link's target changed")
        return found

    def late(w):
        in_repo(w)
        w.dialog()
        w.agent("Shell")
        w.fill("Branch", "late")
        if not w.can_create():
            return ["Create is disabled for a free folder"]
        (w.trees / "late").mkdir()
        w.click("worktree-dialog", "Create")
        time.sleep(5)
        found = []
        if w.worktree_calls("add"):
            found.append("worktree add ran into a folder made after the dialog opened")
        if list((w.trees / "late").iterdir()):
            found.append("the folder is no longer empty")
        return found

    part(wrong, "existing branch", existing)
    part(wrong, "branch with a worktree", taken)
    part(wrong, "occupied folders", occupied)
    part(wrong, "folder made late", late)


def w12(wrong):
    def split(w):
        in_repo(w)
        tabs = len(w.groups())
        panes = len(w.win.panes())
        w.dialog()
        w.agent("Shell")
        w.fill("Branch", "split-one")
        w.click("worktree-dialog", "Split right", "worktree-open")
        w.keys("Return")
        found = []
        if not wait(lambda: len(w.win.panes()) == panes + 1, 20):
            return ["no new pane"]
        if len(w.groups()) != tabs:
            found.append("a new tab opened instead of a split")
        if not w.in_folder(w.focused(), w.trees / "split-one"):
            found.append("the split is not in the worktree")
        return found

    def escape(w):
        in_repo(w)
        tabs = len(w.groups())
        w.dialog()
        w.fill("Branch", "unwanted")
        w.keys("Escape")
        time.sleep(2)
        found = []
        if w.shown("worktree-dialog"):
            found.append("Escape left the dialog open")
        if len(w.groups()) != tabs or w.worktree_calls("add"):
            found.append("Escape created")
        w.dialog()
        w.agent("Shell")
        w.fill("Branch", "by-enter")
        pane = w.create("enter")
        if not w.in_folder(pane, w.trees / "by-enter"):
            found.append("Enter did not create")
        return found

    def template(w):
        in_repo(w)
        w.dialog()
        w.fill("Branch", "fix/x")
        want = w.tilde(Path(f"{w.repo}.trees/fix-x"))
        found = []
        if w.field("Folder") != want:
            found.append(f"Folder {w.field('Folder')!r}, want {want!r}")
        w.keys("Escape")
        w.keys("ctrl+comma")

        def nav():
            return w.control("settings", "Terminal", "settings-pages")

        def reset():
            return w.control("settings", "Reset to default", "row:worktree_folder")

        w.win.click_box(until(nav, "Settings' Terminal page", 5)["box"])
        until(lambda: (w.win.screen("settings") or {}).get("page") == "Terminal", "the page", 5)
        time.sleep(0.8)
        button = until(reset, "Reset to default on the Worktree folder row", 3)
        panel = w.win.landmark_box("settings-panel")
        for _ in range(40):
            button = reset()
            if button.get("visible"):
                break
            x, y, width, height = panel
            w.win.wheel(x + width * 0.66, y + height / 2, 2)
            time.sleep(0.3)
        w.win.click_box(button["box"])
        if not wait(lambda: "worktree_folder" not in w.win.config_path.read_text(), 3):
            found.append("Reset to default left the key in the settings file")
        return found

    part(wrong, "split", split)
    part(wrong, "Escape and Enter", escape)
    part(wrong, "template", template, worktree_folder="{repository}.trees/{branch}")
    printed = json.loads(
        subprocess.run([str(APP.with_name("boltty-cli")), "--print-defaults"], capture_output=True, text=True, check=True, timeout=30).stdout
    )
    if printed.get("worktree_folder") != DEFAULT_TEMPLATE:
        wrong.append(f"(default) worktree_folder {printed.get('worktree_folder')!r}, want {DEFAULT_TEMPLATE!r}")


# ---------------------------------------------------------------- grouping


def headers(w):
    found = w.win.landmark_lines("side-tab-group")
    return [found[i] for i in sorted(found) if drawn(found[i])]


def row_of(w, tab):
    return w.win.rows_by_tab().get(tab) or {}


def w13(wrong):
    def body(w):
        other = w.home / "elsewhere/other"
        git(w.repo, "worktree", "add", "-q", "-b", "other", str(other))
        w.cd(w.repo)
        w.add_tab(w.trees / "side-lines")
        w.add_tab(other)
        found = []

        def grouped():
            return [h.get("project") for h in headers(w)] == ["proj"]

        if not wait(grouped, 5):
            found.append(f"headers {[h.get('project') for h in headers(w)]}, want ['proj']")
        header = next((h for h in headers(w) if h.get("project") == "proj"), {})
        if header.get("branch") != "main":
            found.append(f"the header's branch is {header.get('branch')!r}, want 'main'")
        for tab, branch in ((1, "side-lines"), (2, "other")):
            row = row_of(w, tab)
            if row.get("group") != "proj" or row.get("worktree") is not True or row.get("branch_drawn") != branch:
                found.append(
                    f"tab {tab}: group {row.get('group')!r}, worktree {row.get('worktree')!r}, "
                    f"branch_drawn {row.get('branch_drawn')!r}; want proj, true, {branch!r}"
                )
        if row_of(w, 0).get("worktree"):
            found.append("the main folder's tab is marked as a worktree")
        (w.repo / "README").write_text("readme\nchanged\n")

        def counted():
            return row_of(w, 0).get("changes") == "+1" and not any(row_of(w, t).get("changes") for t in (1, 2))

        if not wait(counted, 6):
            found.append(f"counts {[row_of(w, t).get('changes') for t in range(3)]}, want ['+1', '', '']")
        w.focus_tab(1)
        want = w.tilde(w.trees / "side-lines")
        if not wait(lambda: w.text_of("files-root") == want, 5):
            found.append(f"Files shows {w.text_of('files-root')!r}, want {want!r}")
        w.keys("ctrl+alt+p")
        time.sleep(1.5)
        items = [c.get("label") for c in w.controls("project-switcher") if c.get("kind") == "menu-item"]
        if items != ["proj"]:
            found.append(f"the switcher lists {items}, want ['proj']")
        return found

    part(wrong, "grouping", body, tools_panel="on")


def w14(wrong):
    def body(w):
        library = w.home / "library"
        library.mkdir()
        git(library, "init", "-q", "-b", "main")
        git(library, "commit", "-q", "--allow-empty", "-m", "library")
        git(w.repo, "submodule", "add", "-q", str(library), "sub")
        forged = w.hih / "evil"
        forged.mkdir()
        (forged / ".git").write_text(f"gitdir: {w.repo}/.git/worktrees/side-lines\n")
        w.cd(w.repo)
        w.add_tab(w.repo / "sub")
        w.add_tab(forged)
        time.sleep(4)
        found = []
        if row_of(w, 0).get("group") != "proj":
            found.append(f"harness: the main tab's group is {row_of(w, 0).get('group')!r}")
        if row_of(w, 1).get("group") == "proj":
            found.append("a submodule's tab is under proj")
        if row_of(w, 2).get("group") == "proj" or row_of(w, 2).get("worktree"):
            found.append("a folder with a forged .git file is taken for proj's worktree")
        # The last two checks mean nothing while real worktrees do not group.
        w.add_tab(w.trees / "side-lines")
        if not wait(lambda: row_of(w, 3).get("group") == "proj", 5):
            found.append(f"a real worktree's tab is not under proj: {row_of(w, 3).get('group')!r}")
        return found

    part(wrong, "not ours", body)


# ---------------------------------------------------------------- the list and removing


def facts(w, branch):
    return (w.rows().get(branch) or (0, {}))[1].get("facts", "")


def w15(wrong):
    def body(w):
        in_repo(w)
        w.open_list()
        found = []
        for branch, want in (
            ("main", "The main folder"),
            ("side-lines", "2 commits not in main"),
            ("tab-names", "All commits are in main"),
        ):
            if want not in facts(w, branch):
                found.append(f"{branch}: facts {facts(w, branch)!r}, want {want!r}")
        w.keys("Escape")
        added = w.trees / "added-later"
        git(w.repo, "worktree", "add", "-q", "-b", "added-later", str(added))
        w.open_list()
        if not wait(lambda: "added-later" in w.rows(), 3):
            found.append("a worktree added with git does not show")
        w.keys("Escape")
        git(w.repo, "worktree", "remove", str(added))
        w.open_list()
        if not wait(lambda: "added-later" not in w.rows(), 3):
            found.append("a worktree removed with git is still listed")
        return found

    part(wrong, "list", body)


def new_tree(w, branch):
    folder = w.trees / branch
    git(w.repo, "worktree", "add", "-q", "-b", branch, str(folder))
    return folder


def held_check(w, wanted):
    """Each row in `wanted` (branch to the reason, None for enabled) as the open list shows it."""
    found = []
    for branch, reason in wanted.items():
        try:
            button = w.remove_button(branch)
        except Fail as error:
            found.append(str(error))
            continue
        if reason is None:
            if not button.get("enabled"):
                found.append(f"{branch}: Remove is held ({button.get('tooltip')!r}), want enabled")
            continue
        if button.get("enabled"):
            found.append(f"{branch}: Remove is enabled, want held")
        said = button.get("tooltip") or ""
        if (reason == "locked" and "locked" not in said) or (reason != "locked" and said != reason):
            found.append(f"{branch}: reason {said!r}, want {reason!r}")
        w.win.click_box(button["box"])
        time.sleep(0.8)
        if w.shown("worktree-remove"):
            found.append(f"{branch}: a click on the held Remove asked")
            w.click("worktree-remove", "Keep it")
    return found


def w16(wrong):
    def changes(w):
        # Only the worktrees under test, so every row is on the panel.
        for name in ("side-lines", "tab-names"):
            git(w.repo, "worktree", "remove", str(w.trees / name))
        unstaged = new_tree(w, "w-unstaged")
        (unstaged / "README").write_text("edited\n")
        staged = new_tree(w, "w-staged")
        (staged / "README").write_text("edited and staged\n")
        git(staged, "add", "README")
        deleted = new_tree(w, "w-deleted")
        git(deleted, "rm", "-q", "README")
        untracked = new_tree(w, "w-untracked")
        (untracked / "new-file").write_text("new\n")
        odd = new_tree(w, "w-nonutf8")
        with open(os.fsencode(odd) + b"/bad\xff", "wb") as out:
            out.write(b"x\n")
        in_repo(w)
        w.open_list()
        wanted = {name: HELD_CHANGES for name in ("w-unstaged", "w-staged", "w-deleted", "w-untracked", "w-nonutf8")}
        return held_check(w, {"main": "The repository's main folder", **wanted})

    def used(w):
        locked = new_tree(w, "w-locked")
        git(w.repo, "worktree", "lock", str(locked))
        tab = new_tree(w, "w-tab")
        outside = new_tree(w, "w-outside")
        new_tree(w, "w-clean")
        for folder in (tab, outside):
            (folder / "src").mkdir(exist_ok=True)
        in_repo(w)
        w.add_tab(tab / "src")
        w.focus_tab(0)
        w.outside.append(subprocess.Popen(["/usr/bin/sleep", "600.162"], cwd=outside / "src"))
        time.sleep(1)
        w.open_list()
        return held_check(w, {
            "w-locked": "locked",
            "w-tab": "A tab is open in it",
            "w-outside": "A program is running in it",
            "w-clean": None,
        })

    part(wrong, "changes", changes)
    part(wrong, "in use", used)


def sized(path, size):
    with open(path, "wb") as out:
        out.truncate(size)


def w17(wrong):
    def body(w):
        folder = w.trees / "tab-names"
        sized(folder / ".env", 1024)
        (folder / "ignored/deep").mkdir(parents=True)
        sized(folder / "ignored/one", 4_000_000)
        sized(folder / "ignored/deep/two", 404_019)
        precious = w.home / "precious-big"
        sized(precious, 5_000_000)
        (folder / "ignored/link").symlink_to(precious)
        (w.repo / ".git/info/exclude").write_text("secret.key\n")
        sized(folder / "secret.key", 12)
        global_ignore = w.win.work / "config/git"
        global_ignore.mkdir(parents=True, exist_ok=True)
        (global_ignore / "ignore").write_text("*.gignored\n")
        sized(folder / "mine.gignored", 3)
        with open(os.fsencode(folder) + b"/n\xffo.cache", "wb") as out:
            out.write(b"x")
        in_repo(w)
        w.open_list()
        line = w.ask_remove("tab-names")
        found = []
        lost = line.get("lost") or []
        for want in (".env · 1 KB", "ignored/ · 4.2 MB", "secret.key · 12 B", "mine.gignored · 3 B"):
            if want not in lost:
                found.append(f"lost lacks {want!r}")
        odd = [item for item in lost if "o.cache" in item]
        if len(odd) != 1 or "\udcff" in odd[0]:
            found.append(f"the name that is not UTF-8: {odd}")
        if len(lost) != 5:
            found.append(f"lost {lost}")
        if line.get("title") != "Remove the worktree tab-names?":
            found.append(f"title {line.get('title')!r}")
        for want in (LOST_TEXT, "The branch tab-names stays. All its commits are in main."):
            if want not in line.get("text", ""):
                found.append(f"text lacks {want!r}")
        want = f"git -C {w.tilde(w.repo)} worktree remove {w.tilde(folder)}"
        if line.get("command") != want:
            found.append(f"command {line.get('command')!r}, want {want!r}")
        if not w.on_keep():
            found.append("the keyboard does not start on Keep it")
        for key in ("Return", "Escape"):
            if not w.shown("worktree-remove"):
                w.ask_remove("tab-names")
            w.keys(key)
            time.sleep(2)
            if w.shown("worktree-remove"):
                found.append(f"{key} left the question")
            if not folder.exists() or w.worktree_calls("remove"):
                return [*found, f"{key} removed"]
        return found

    def walk_limit(w):
        folder = w.trees / "tab-names"
        target = folder / "target"
        for part_number in range(201):
            part_folder = target / f"p{part_number}"
            part_folder.mkdir(parents=True)
            for number in range(1000):
                os.close(os.open(part_folder / f"f{number}", os.O_CREAT | os.O_WRONLY, 0o644))
        sized(folder / ".env", 1024)
        sized(folder / "z-last.cache", 7)
        in_repo(w)
        w.open_list()
        w.win.click_box(w.remove_button("tab-names")["box"])
        line = until(lambda: w.shown("worktree-remove"), "the Remove question over 201,000 files", 60)
        lost = line.get("lost") or []
        return [
            f"lost {lost} lacks {want}" for want in (".env", "target/", "z-last.cache")
            if not any(item.startswith(want) for item in lost)
        ]

    part(wrong, "question", body)
    part(wrong, "past the walk limit", walk_limit)


def removal(w, branch, folder):
    """Removes `folder` through the list and says what was wrong with how it was run."""
    commit = git(w.repo, "rev-parse", f"refs/heads/{branch}")
    w.open_list()
    w.ask_remove(branch)
    for name in ("markers", "git-calls"):
        (w.work / f"{name}.jsonl").unlink(missing_ok=True)
    w.click("worktree-remove", "Remove folder")
    if not wait(lambda: not folder.exists(), 20):
        return [f"{branch!r}: the folder stays"]
    time.sleep(2)
    found = []
    removes = w.worktree_calls("remove")
    want = ["-C", str(w.repo), "worktree", "remove", str(folder)]
    if [c["argv"] for c in removes] != [want]:
        found.append(f"git ran {[c['argv'] for c in removes]}, want [{want}]")
    elif not w.from_pane(removes[0]):
        found.append("the removal did not run in a pane")
    else:
        shells = {row[0] for row in removes[0]["chain"] if row[1] == w.win.server}
        astray = [m["name"] for m in w.markers() if not shells & {row[0] for row in m["chain"]}]
        if astray:
            found.append(f"markers not from that pane: {sorted(set(astray))}")
        if removes[0]["cwd"] != str(w.repo):
            found.append(f"the removal ran in a pane in {removes[0]['cwd']!r}, not in the main folder")
    forced = [c["argv"] for c in w.calls() if {"-f", "--force"} & set(c["argv"])]
    deleted = [c["argv"] for c in w.calls() if "branch" in c["argv"] and {"-d", "-D", "--delete"} & set(c["argv"])]
    if forced or deleted:
        found.append(f"forced or branch-deleting calls: {forced + deleted}")
    if git(w.repo, "rev-parse", f"refs/heads/{branch}") != commit:
        found.append("the branch moved")
    if w.boltty_git():
        found.append(f"Boltty ran git itself: {w.boltty_git()[:3]}")
    return found


def w18(wrong):
    def plain(w):
        folder = w.trees / "tab-names"
        (folder / "ignored").mkdir()
        precious = w.home / "precious"
        precious.write_text("keep\n")
        (folder / "ignored/link").symlink_to(precious)
        in_repo(w)
        found = removal(w, "tab-names", folder)
        if not precious.exists() or precious.read_text() != "keep\n":
            found.append("the link's target is gone or changed")
        w.open_list()
        if "tab-names" in w.rows():
            found.append("the row stays in the list")
        return found

    def hostile(w):
        branch = HOSTILE[3]
        folder = w.trees / branch
        git(w.repo, "worktree", "add", "-q", "-b", branch, str(folder))
        in_repo(w)
        found = removal(w, branch, folder)
        if made_files(w):
            found.append(f"the folder's name ran as shell syntax: {made_files(w)}")
        return found

    part(wrong, "clean", plain)
    part(wrong, "hostile folder name", hostile)


def w19(wrong):
    def untracked(w):
        folder = w.trees / "tab-names"
        in_repo(w)
        w.open_list()
        w.ask_remove("tab-names")
        (folder / "arrived").write_text("new work\n")
        w.click("worktree-remove", "Remove folder")
        time.sleep(8)
        if not (folder / "arrived").exists():
            return ["a file that arrived while asked was deleted"]
        return []

    def ignored(w):
        folder = w.trees / "tab-names"
        sized(folder / ".env", 1024)
        in_repo(w)
        w.open_list()
        w.ask_remove("tab-names")
        sized(folder / "late.cache", 5)
        w.click("worktree-remove", "Remove folder")
        found = []

        def updated():
            line = w.shown("worktree-remove")
            return line and any(item.startswith("late.cache") for item in line.get("lost") or [])

        if not wait(updated, 8):
            found.append(f"the question does not name the new ignored file: {(w.shown('worktree-remove') or {}).get('lost')}")
        if not folder.exists():
            return [*found, "removed although the ignored list had changed"]
        if not wait(w.on_keep, 2):
            found.append("the keyboard is not back on Keep it")
        w.click("worktree-remove", "Remove folder")
        if not wait(lambda: not folder.exists(), 20):
            found.append("the second click did not remove")
        return found

    part(wrong, "untracked file", untracked)
    part(wrong, "ignored file", ignored)


def w20(wrong):
    def route(act):
        def body(w):
            in_repo(w)
            folder = w.trees / "tab-names"
            sized(folder / ".env", 10)
            w.add_tab(folder)
            before = tree_hash(folder), w.worktrees(), w.refs()
            for name in ("markers", "git-calls"):
                (w.work / f"{name}.jsonl").unlink(missing_ok=True)
            tabs = len(w.groups())
            act(w)
            if not wait(lambda: len(w.groups()) == tabs - 1, 5):
                return ["the tab did not close"]
            time.sleep(4)
            found = []
            if not folder.exists() or (tree_hash(folder), w.worktrees(), w.refs()) != before:
                found.append("the folder, the worktree list or the refs changed")
            if w.worktree_calls("remove") or w.boltty_git():
                found.append(f"git ran: {[c['argv'] for c in w.calls()][:3]}")
            # Closing proves something only where the tab is a worktree's tab.
            w.open_list()
            if "tab-names" not in w.rows():
                found.append("the list does not show the worktree")
            return found

        return body

    def key(w):
        w.keys("ctrl+shift+w")

    def side(w):
        rows = sorted(w.win.rows(), key=lambda c: c["box"][1])
        box = rows[-1]["box"]
        x, y, width, height = box
        w.win.move(x + width / 3, y + height / 2)
        time.sleep(0.4)

        def close():
            for c in w.controls("main-window"):
                _, cy, _, ch = c["box"]
                if (c.get("label") or "").startswith("Close ") and y <= cy + ch / 2 <= y + height:
                    return c
            return None

        w.win.click_box(until(close, "the row's close button", 3)["box"])

    def palette(w):
        w.keys("ctrl+shift+p")
        until(lambda: (w.win.screen("palette") or {}).get("popover"), "the palette opens", 3)
        w.win.type("Close pane")
        time.sleep(0.5)
        w.keys("Return")

    for name, act in (("Ctrl+Shift+W", key), ("side row ×", side), ("palette", palette)):
        part(wrong, name, route(act))


def w21(wrong):
    def body(w):
        in_repo(w)
        w.dialog()
        w.fill("Branch", "fix/x")
        found = []

        def focused_field():
            screen = w.win.screen("worktree-dialog") or {}
            return next((c.get("label") for c in screen.get("controls", []) if c.get("id") == screen.get("focus")), None)

        for key, field, typed, other in (("Tab", "From", "other", "Branch"), ("shift+Tab", "Branch", "fix/y", "From")):
            kept = w.field(other)
            w.keys(key)
            time.sleep(0.5)
            if focused_field() != field:
                found.append(f"after {key} the keyboard is on {focused_field()!r}, want {field!r}")
            w.keys("ctrl+a")
            w.win.type(typed)
            time.sleep(0.8)
            if (w.field(field), w.field(other)) != (typed, kept):
                found.append(
                    f"typed {typed!r} after {key}: {field} {w.field(field)!r}, {other} {w.field(other)!r}; "
                    f"want {field} {typed!r}, {other} {kept!r}"
                )
        return found

    part(wrong, "typing", body)


def main():
    if FAULT and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    unknown = ONLY - set(NAMES)
    if unknown:
        print(f"FAIL: unknown checks {sorted(unknown)}")
        return 1
    broken = positive_control()
    if broken:
        print(f"FAIL: {broken}")
        return 1
    bodies = [w1, w2, w3, w4, w5, w6, w7, w8, w9, w10, w11, w12, w13, w14, w15, w16, w17, w18, w19, w20, w21]
    for number, body in zip(NAMES, bodies, strict=True):
        if ONLY and number not in ONLY:
            continue
        wrong = []
        try:
            body(wrong)
        except ERRORS as error:
            wrong.append(f"stopped: {type(error).__name__}: {error}")
        check(number, not wrong, "; ".join(wrong))
    passed = bool(results) and all(results.values())
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
