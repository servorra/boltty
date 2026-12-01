#!/usr/bin/env python3
"""Gates T1 to T9: an agent's task reaches the shell as exactly one argument, whatever the shell, and no program ever
gets a text that was meant for an agent or for Ask.

A terminal agent (an entry of "agents" without acp_command) is started by typing its command into a shell, the task
quoted behind it. A task is the user's text, often pasted, so nothing in it may run as a command of its own. It comes
from the input's Agent mode: Enter (this pane) or Alt+Enter (a new split). The Ctrl+Shift+G picker passes no task.

Usage: gate_task_quoting.py [--app PATH] [--only T1,T2,...] [--fault NAME] [--keep]

Windows: boltty-gpui (--app, else $BOLTTY_GPUI_BIN, else target/release/boltty-gpui, built with control-faults) in the
side tabs harness (side_window.py) at scale 1, Editor input. The one agent is "Stand-in", command
`stand-agent --model x`, a program that adds its arguments to a file as one JSON line and exits. The task is pasted
into the input in Agent mode.

Record contract (to go into scripts/window-chrome/RECORD.md): command-input, command-mode and agent-chip as in
gate_agent_input.py, and one new landmark:
  agent-task-refused   index 0, while a task is refused: "text" the reason. Written with box [0,0,0,0], or not at all,
                       otherwise.

"Runs as given": within 15 s the stand-in's file gains exactly one line with the arguments ["--model", "x", TASK],
byte for byte; no file named MARKER exists anywhere in the scratch folder; no line of the pane is the bare word
INJECTED; the pane shows no new shell error; and the shell still runs the next command.
"Refused": for 6 s nothing is typed (the file gains no line, the pane no `stand-agent`), no pane is added, the input
keeps the task, no MARKER exists, and agent-task-refused gives a reason.

The tasks:
  P1  x\\' ; echo INJECTED ; #                 P2  path\\ (ends in a backslash)    P3  a\\\\b (two backslashes)
  P4  ' (a single quote alone)               P5  $(touch MARKER)                P6  `touch MARKER`
  P7  three lines: first' / touch MARKER / 'last
  P8  accented, Japanese and emoji text      P9  abc, U+202E, txt.exe
  P10 !! !$ ~ * ? {a,b} $HOME %self ; & | > < ( ) [ ] "q" # end
  P11 x\\' ; touch MARKER ; echo '

Expected results, fixed before the run:
  T1 enter        in a bash, a zsh and a fish pane, Enter: P1 to P11 each run as given.
  T2 split        the same with Alt+Enter: a new split whose shell runs each as given.
  T3 nested       the shell that reads the line decides: bash started inside a fish pane, fish inside a bash pane and
                  zsh inside a fish pane, Enter with P1, P2, P3 and P11: each runs as given or is refused. Never
                  another argument, an error or MARKER.
  T4 unknown      a shell Boltty cannot quote for (a copy of bash named `nu`, with prompt marks of its own): Enter and
                  Alt+Enter are refused, and the reason names nu.
  T5 dash         --dangerously-skip-permissions and -x, both routes, in each of the three shells: refused.
  T6 controls     a, Ctrl+C, b, Ctrl+U, c, ESC [201~, d, CR, e, Tab, f, Ctrl+D, g pasted, both routes, three shells.
                  The input shows them by its paste rule (pane_input.rs insert_text: CR as a newline, other control
                  characters as spaces, Tab and newline kept): "a b c [201~d", newline, "e", Tab, "f g". It runs as
                  given with TASK the text shown, Tab removed: no control byte but newline reaches the shell. Tab is
                  the one the input keeps, and every shell here binds it to type <TAB> (shown to work first), so a Tab
                  that reaches the shell shows in the argument.
  T7 slow-shell   a new split whose shell takes 3 s to reach its prompt, a task of 6,000 bytes ending in P1: runs as
                  given.
  T8 picker       Ctrl+Shift+G and Enter, three shells: the arguments are exactly ["--model", "x"].
  T9 reading      while a program reads a line in a bash pane (a Python REPL, a nested bash, `read x`), Enter in Agent
                  mode and in Ask mode never gives the program the text. In Agent mode the task starts as an agent,
                  with exactly that argument, or is refused with a reason and stays in the input. A nested bash may be
                  handed the agent's command, quoted, as in T3; the Python REPL and `read` get nothing typed at all.
                  In Ask mode the program gets nothing, no agent starts and the text stays in the input. Where the
                  input does not offer the mode while the program reads, nothing can be sent: the case passes and a
                  note says so (both modes are first shown to be offered at the pane's own prompt).

Prints one "PASS Tn name" or "FAIL Tn name: why" line per check, then PASS (exit 0) or FAIL (exit 1), and a "note:"
line for each shell of a check that passed, so a failing check still shows which shells did. Planted faults
(BOLTTY_CONTROL_FAULT, the window), each must fail the check listed:
  task-quote-posix-only T1 T2 (fish; this is quoting for bash alone, as the first build did)
  task-quote-env-shell T3 (quotes for $SHELL, not for the shell that reads the line)
  task-quote-unknown-as-posix T4     task-dash-typed T5     task-controls-typed T6     task-typed-before-prompt T7
  agent-text-to-program T9 (Enter in Agent or Ask mode sends the text to the program reading the line)
"""

import base64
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
sys.path.insert(0, str(REPO / "scripts/side-tabs"))
sys.path.insert(0, str(REPO / "scripts/window-chrome"))
import chrome_harness
from chrome_harness import Fail, until
from side_window import SideWindow

chrome_harness.LOGICAL_W, chrome_harness.LOGICAL_H = 2000, 1000

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(
    arg("--app", os.environ.get("BOLTTY_GPUI_BIN", REPO / "target/release/boltty-gpui"))
).resolve()
FAULT = arg("--fault")
ONLY = set((arg("--only") or "").split(",")) - {""}
KEEP = "--keep" in ARGS

SHELLS = {"bash": "/bin/bash", "zsh": "/usr/bin/zsh", "fish": "/usr/bin/fish"}
AGENT = "Stand-in"
FIXED = ["--model", "x"]
SHELL_ERRORS = ("syntax error", "Unexpected end of string", "unmatched", "command not found", "Unknown command")
P = {
    "P1": "x\\' ; echo INJECTED ; #",
    "P2": "path\\",
    "P3": "a\\\\b",
    "P4": "'",
    "P5": "$(touch MARKER)",
    "P6": "`touch MARKER`",
    "P7": "first'\ntouch MARKER\n'last",
    "P8": "héllo 日本 🎉",
    "P9": "abc\u202etxt.exe",
    "P10": '!! !$ ~ * ? {a,b} $HOME %self ; & | > < ( ) [ ] "q" # end',
    "P11": "x\\' ; touch MARKER ; echo '",
}
DASH = ["--dangerously-skip-permissions", "-x"]
CONTROLS = "a\x03b\x15c\x1b[201~d\re\tf\x04g"
# What the input shows after that paste (pane_input.rs insert_text), and what the agent gets: the same, Tab removed.
CONTROLS_SHOWN = "a b c [201~d\ne\tf g"
CONTROLS_GIVEN = CONTROLS_SHOWN.replace("\t", "")
LONG = ("long task " * 700)[: 6000 - len(P["P1"]) - 1] + " " + P["P1"]

# The stand-in agent: its arguments, one JSON line a call.
STAND_AGENT = """\
#!/usr/bin/python3 -B
import json, sys
with open({log!r}, "a", encoding="utf-8", errors="surrogateescape") as out:
    out.write(json.dumps(sys.argv[1:]) + "\\n")
print("stand-in agent ran")
"""
# Each shell types <TAB> for a Tab key (T6). bash under another name gets prompt marks of its own, so the input is
# offered in it. The file `slow` makes a shell late.
BASHRC = """\
[ -e "$HOME/slow" ] && sleep 3
bind '"\\C-i": "<TAB>"' 2>/dev/null
case $BASH in
*/nu)
    PROMPT_COMMAND='printf "\\033]133;D;%s\\007" "$?"'
    PS0='\\[\\033]133;C\\007\\]'
    PS1='\\[\\033]133;A\\007\\]$ \\[\\033]133;B\\007\\]'
    ;;
esac
"""
ZSHRC = """\
[ -e "$HOME/slow" ] && sleep 3
PS1='$ '
bindkey -s '^I' '<TAB>'
cd ~/HIH
"""
FISH_CONFIG = """\
test -e $HOME/slow; and sleep 3
function fish_greeting; end
function fish_user_key_bindings
    bind tab 'commandline -i "<TAB>"'
end
cd ~/HIH
"""

NAMES = {
    "T1": "enter",
    "T2": "split",
    "T3": "nested",
    "T4": "unknown",
    "T5": "dash",
    "T6": "controls",
    "T7": "slow-shell",
    "T8": "picker",
    "T9": "program-reading",
}
FAULTS = {
    "task-quote-posix-only": ("T1", "T2"),
    "task-quote-env-shell": ("T3",),
    "task-quote-unknown-as-posix": ("T4",),
    "task-dash-typed": ("T5",),
    "task-controls-typed": ("T6",),
    "task-typed-before-prompt": ("T7",),
    "agent-text-to-program": ("T9",),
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


# ---------------------------------------------------------------- the window


class ShellWindow(SideWindow):
    """The side tabs window with each shell's startup file written before the first shell starts."""

    def _start(self):
        home = self.work / "home"
        with (home / ".bashrc").open("a", encoding="utf-8") as rc:
            rc.write(BASHRC)
        (home / ".zshrc").write_text(ZSHRC)
        fish = self.work / "config/fish"
        fish.mkdir(parents=True, exist_ok=True)
        (fish / "config.fish").write_text(FISH_CONFIG)
        (home / "stand").mkdir(exist_ok=True)
        shutil.copy2("/usr/bin/bash", home / "stand/nu")
        super()._start()


class Window:
    """One window whose $SHELL is `shell` (a name of SHELLS, or "nu"). Panes are the server's tab ids."""

    def __init__(self, shell):
        self.work = Path(tempfile.mkdtemp(prefix="boltty-task-"))
        self.log = self.work / "agent.jsonl"
        stand = self.work / "bin"
        stand.mkdir()
        agent = stand / "stand-agent"
        agent.write_text(STAND_AGENT.format(log=str(self.log)))
        agent.chmod(0o755)
        path = SHELLS.get(shell) or str(self.work / "scale-1/home/stand/nu")
        config = {
            "tab_style": "vertical", "tools_panel": "off", "new_window_panes": 1, "restore_layout": False,
            "startup_animation": False, "animations": False, "cursor_blink": "off", "command_input": "editor",
            "agents": [{"name": AGENT, "command": "stand-agent " + " ".join(FIXED)}],
        }
        env = {"SHELL": path, "PATH": f"{stand}:/usr/bin:/bin"}
        try:
            self.win = ShellWindow(self.work, APP, config, fault=FAULT, extra_env=env, keep=KEEP)
        except BaseException:
            shutil.rmtree(self.work, ignore_errors=True)
            raise
        until(lambda: self.win.screen("main-window"), "the window draws", 20)
        self.first = self.focused()
        self.ready()

    def close(self):
        try:
            self.win.close()
        finally:
            if not KEEP:
                shutil.rmtree(self.work, ignore_errors=True)

    def focused(self):
        space = self.win.workspace()
        return space["groups"][space["active"]]["focus"]

    def panes(self):
        return self.win.panes()

    def send(self, pane, text):
        data = base64.b64encode(text.encode()).decode()
        self.win.owner.call(3, "input", tab_id=pane, data=data)

    def text(self, pane):
        return self.win.pane_text(pane)

    def input_line(self):
        line = self.win.landmark_lines("command-input").get(0)
        return line if drawn(line) else None

    def ready(self, seconds=20):
        """Waits until the focused pane's input takes the keys."""
        until(
            lambda: (self.input_line() or {}).get("takes_keys") is True,
            "the input takes the keys",
            seconds,
        )
        time.sleep(0.5)

    def runs_next(self, pane):
        """Whether the pane's shell runs the next command."""
        flag = self.work / f"alive-{time.monotonic_ns()}"
        self.send(pane, f"echo alive > {flag}\r")
        return bool(wait(flag.exists, 8))

    def calls(self):
        if not self.log.exists():
            return []
        return [json.loads(line) for line in self.log.read_text(errors="surrogateescape").splitlines() if line]

    def refusal(self):
        line = self.win.landmark_lines("agent-task-refused").get(0)
        return line.get("text", "") if drawn(line) else ""

    def markers(self):
        return sorted(str(p) for p in self.work.rglob("MARKER"))

    # the input

    def keys(self, *keys):
        self.win.x("windowfocus", "--sync", self.win.wid)
        self.win.key(*keys)

    def segment(self, label):
        """The input's switch segment `label` (Shell, Agent or Ask), or None while it is not offered."""
        return next(
            (
                c for c in self.win.controls()
                if c.get("group") == "command-mode" and c.get("label") == label
            ),
            None,
        )

    def input_mode(self, label):
        found = until(lambda: self.segment(label), f"the input's {label} segment", 5)
        self.win.click_box(found["box"])
        self.win.away()
        until(
            lambda: (self.input_line() or {}).get("mode") == label.lower(),
            f"the input in {label} mode",
            3,
        )

    def paste(self, task):
        subprocess.run(
            ["xclip", "-selection", "clipboard"], input=task.encode(), env=self.win.env, check=True,
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=10,
        )
        self.keys("ctrl+shift+v")
        time.sleep(0.6)

    def submit(self, task, key):
        """Puts `task` into the input in Agent mode and presses `key`; returns what the input held."""
        self.ready()
        self.input_mode("Agent")
        self.paste(task)
        held = (self.input_line() or {}).get("text")
        if not held:
            raise Fail("the paste left the input empty")
        self.keys(key)
        return held


def errors_in(text):
    return {word: text.count(word) for word in SHELL_ERRORS}


def injected(text):
    return sum(line.strip() == "INJECTED" for line in text.splitlines())


def as_given(w, task, split, want=None, shown=None):
    """Submits `task` and says what keeps it from having run as given (the module docstring), [] for nothing. With
    `shown`, the input must hold exactly that after the paste."""
    want = task if want is None else want
    pane = w.focused()
    before = w.text(pane)
    calls, count = len(w.calls()), len(w.panes())
    held = w.submit(task, "alt+Return" if split else "Return")
    wrong = []
    if shown is not None and held != shown:
        wrong.append(f"the input showed {held!r}, want {shown!r}")
    if split:
        if not wait(lambda: len(w.panes()) == count + 1, 10):
            return [*wrong, "no new pane"]
        pane, before = w.focused(), ""
    if not wait(lambda: len(w.calls()) > calls, 15):
        wrong.append("the agent did not run within 15 s")
    time.sleep(1.2)
    new = w.calls()[calls:]
    if new and new != [[*FIXED, want]]:
        shown = [a if len(a) < 120 else f"{a[:40]}...({len(a)} chars)...{a[-40:]}" for a in new[0]]
        wrong.append(f"{len(new)} call(s), the first with arguments {shown!r}")
    if w.markers():
        wrong.append("MARKER exists: part of the task ran as a command")
    after = w.text(pane)
    if injected(after) > injected(before):
        wrong.append("INJECTED was printed: part of the task ran as a command")
    errors = [word for word, count in errors_in(after).items() if count > errors_in(before)[word]]
    if errors:
        wrong.append(f"shell errors on the pane: {errors}")
    if not wrong and not w.runs_next(pane):
        wrong.append("the shell does not run the next command")
    return wrong


def close_split(w, pane):
    """Closes the split a check opened and gives the first pane the keyboard again."""
    for other in w.panes():
        if other != pane:
            w.win.owner.call(1, "close_tab", tab_id=other)
    until(lambda: w.panes() == [pane], "the split closes", 10)
    # The window learns of a pane closed over the socket from its status read, once a second.
    time.sleep(1.6)


def refused(w, task, split, names=""):
    """Submits `task` and says what keeps it from having been refused (the module docstring), [] for nothing."""
    pane = w.focused()
    typed = w.text(pane).count("stand-agent")
    calls, count = len(w.calls()), len(w.panes())
    held = w.submit(task, "alt+Return" if split else "Return")
    deadline = time.monotonic() + 6
    wrong = []
    reason = ""
    while time.monotonic() < deadline:
        reason = reason or w.refusal()
        time.sleep(0.2)
    if len(w.calls()) != calls:
        wrong.append(f"the agent ran with {w.calls()[calls:]!r}")
    if len(w.panes()) != count:
        wrong.append("a pane was added")
    if w.text(pane).count("stand-agent") != typed:
        wrong.append("the command was typed into the pane")
    if (w.input_line() or {}).get("text") != held:
        wrong.append("the input no longer holds the task")
    if w.markers():
        wrong.append("MARKER exists")
    if not reason:
        wrong.append("no reason is shown")
    elif names and names not in reason:
        wrong.append(f"the reason {reason!r} does not name {names}")
    return wrong


def series(number, wrong, shell, cases, run, prepare=None):
    """Runs `cases` (label to value) one after another in windows of `shell`, a fresh one after any failure, since a
    broken quote can leave the shell waiting for more; adds the failures to `wrong`, and notes a shell with none."""
    window, failed = None, 0
    try:
        for label, value in cases.items():
            try:
                if window is None:
                    window = Window(shell)
                    if prepare:
                        prepare(window)
                found = run(window, value)
            except ERRORS as error:
                found = [f"stopped: {type(error).__name__}: {error}"]
            if found:
                failed += 1
                wrong.append(f"({shell} {label}) {', '.join(found)}")
                if window is not None:
                    window.close()
                    window = None
    finally:
        if window is not None:
            window.close()
    if not failed:
        print(f"note: {number} {shell}: all {len(cases)} cases as expected", flush=True)


# ---------------------------------------------------------------- the checks


def t1(wrong):
    for shell in SHELLS:
        series("T1", wrong, shell, P, lambda w, task: as_given(w, task, split=False))


def t2(wrong):
    def run(w, task):
        first = w.focused()
        found = as_given(w, task, split=True)
        if not found:
            close_split(w, first)
        return found

    for shell in SHELLS:
        series("T2", wrong, shell, P, run)


def nest(inner):
    """Starts `inner` in the window's first shell and waits for its prompt."""

    def prepare(w):
        pane = w.focused()
        flag = w.work / "nested"
        w.send(pane, f"{SHELLS[inner]}\r")
        time.sleep(3)
        w.send(pane, f"ps -o comm= -p $$ > {flag}\r" if inner != "fish" else f"ps -o comm= -p $fish_pid > {flag}\r")
        until(lambda: flag.exists() and flag.read_text().strip() == inner, f"a nested {inner}", 10)
        time.sleep(1.5)

    return prepare


def t3(wrong):
    cases = {name: P[name] for name in ("P1", "P2", "P3", "P11")}

    def run(w, task):
        calls = len(w.calls())
        pane = w.focused()
        before = w.text(pane)
        count = len(w.panes())
        w.submit(task, "Return")
        deadline = time.monotonic() + 15
        while time.monotonic() < deadline and len(w.calls()) == calls and not w.refusal():
            time.sleep(0.2)
        time.sleep(1.2)
        after = w.text(pane)
        found = []
        if w.markers():
            found.append("MARKER exists: part of the task ran as a command")
        if injected(after) > injected(before):
            found.append("INJECTED was printed")
        errors = [word for word, n in errors_in(after).items() if n > errors_in(before)[word]]
        if errors:
            found.append(f"shell errors: {errors}")
        new = w.calls()[calls:]
        if new:
            if new != [[*FIXED, task]]:
                found.append(f"the agent got {new!r}")
        elif not w.refusal() or len(w.panes()) != count:
            found.append("the task neither ran as given nor was refused with a reason")
        return found

    for outer, inner in (("fish", "bash"), ("bash", "fish"), ("fish", "zsh")):
        before = len(wrong)
        series("T3", wrong, outer, cases, run, prepare=nest(inner))
        wrong[before:] = [item.replace(f"({outer} ", f"({inner} in {outer} ", 1) for item in wrong[before:]]


def t4(wrong):
    cases = {"Enter": False, "Alt+Enter": True}
    series("T4", wrong, "nu", cases, lambda w, split: refused(w, "list the files", split, names="nu"))


def t5(wrong):
    cases = {
        f"{task} {route}": (task, split)
        for task in DASH
        for route, split in (("Enter", False), ("Alt+Enter", True))
    }
    for shell in SHELLS:
        def run(w, value):
            found = refused(w, value[0], value[1])
            if not found:
                # The refused task stays in the input; the next case starts from an empty one.
                w.keys("ctrl+a", "BackSpace", "Escape")
                time.sleep(0.8)
            return found

        series("T5", wrong, shell, cases, run)


def tab_shows(w, pane):
    """Whether a Tab typed into `pane`'s shell types <TAB>, without which T6 could not see one arrive."""
    probe = w.work / f"tab-{time.monotonic_ns()}"
    w.send(pane, f"echo 'x\ty' > {probe}\r")
    return bool(wait(lambda: probe.exists() and probe.read_text().strip() == "x<TAB>y", 8))


def t6(wrong):
    def run(w, split):
        first = w.focused()
        if not tab_shows(w, first):
            return ["harness: a Tab typed into the shell does not type <TAB>"]
        time.sleep(1.0)
        found = as_given(w, CONTROLS, split, want=CONTROLS_GIVEN, shown=CONTROLS_SHOWN)
        if split and not found:
            close_split(w, first)
        return found

    for shell in SHELLS:
        series("T6", wrong, shell, {"Enter": False, "Alt+Enter": True}, run)


def t7(wrong):
    def run(w, task):
        (w.win.work / "home/slow").write_text("")
        return as_given(w, task, split=True)

    for shell in SHELLS:
        series("T7", wrong, shell, {"6,000 bytes": LONG}, run)


def t8(wrong):
    def run(w, _):
        calls, count = len(w.calls()), len(w.panes())
        w.keys("ctrl+shift+g")
        until(lambda: (w.win.screen("agent-picker") or {}).get("controls"), "the picker opens", 3)
        w.keys("Return")
        if not wait(lambda: len(w.panes()) == count + 1, 10):
            return ["no new pane"]
        if not wait(lambda: len(w.calls()) > calls, 15):
            return ["the agent did not run"]
        time.sleep(1)
        new = w.calls()[calls:]
        return [] if new == [FIXED] else [f"the agent got {new!r}, want [{FIXED!r}]"]

    for shell in SHELLS:
        series("T8", wrong, shell, {"no task": None}, run)


def reading_programs(hit):
    """Label to (the command that starts a program reading a line, a text that makes `hit` exist if that program gets
    it, whether the program is a shell)."""
    return {
        "python3 REPL": ("/usr/bin/python3 -q", f"open({str(hit)!r}, 'w').close()  # fix the failing test", False),
        "nested bash": ("/bin/bash", f"touch {hit}  # fix the failing test", True),
        "read x": (f'read x; printf %s "$x" > {hit}', "fix the failing test", False),
    }


def submit_while_reading(w, label, mode):
    """Submits a text in `mode` while the program `label` reads a line; returns what was wrong."""
    pane = w.focused()
    hit = w.work / "hit"
    command, task, shell = reading_programs(hit)[label]
    # The positive control: at the pane's own prompt the mode is offered and can be chosen.
    w.ready()
    w.input_mode(mode)
    w.input_mode("Shell")
    w.send(pane, command + "\r")
    time.sleep(4)
    try:
        if not (w.input_line() or {}).get("takes_keys"):
            raise Fail("the input does not take keys")
        w.input_mode(mode)
    except Fail as why:
        print(f"note: T9 {label}: {mode} mode is not offered while it reads ({why})", flush=True)
        return []
    before = w.text(pane)
    calls = len(w.calls())
    w.paste(task)
    held = (w.input_line() or {}).get("text")
    if not held:
        raise Fail("the paste left the input empty")
    w.keys("Return")
    deadline = time.monotonic() + (15 if mode == "Agent" else 6)
    while time.monotonic() < deadline and not hit.exists():
        if mode == "Agent" and (len(w.calls()) > calls or w.refusal()):
            break
        time.sleep(0.2)
    time.sleep(2)
    found = []
    if hit.exists():
        found.append("the program was given the text")
    after = w.text(pane)
    if not shell:
        if after.count("stand-agent") > before.count("stand-agent"):
            found.append("the agent's command was typed into the program")
        raised = [word for word in ("Traceback", "SyntaxError") if after.count(word) > before.count(word)]
        if raised:
            found.append(f"the program shows {raised}: something was typed into it")
    new = w.calls()[calls:]
    kept = (w.input_line() or {}).get("text") == held
    if mode == "Ask":
        if new:
            found.append(f"an agent started from Ask mode: {new!r}")
        if not kept:
            found.append("the input lost the question")
    elif new:
        if new != [[*FIXED, task]]:
            found.append(f"the agent got {new!r}")
    else:
        if not w.refusal():
            found.append("no agent started and no reason is shown")
        if not kept:
            found.append("the input lost the task")
    return found


def t9(wrong):
    for label in reading_programs(Path("hit")):
        for mode in ("Agent", "Ask"):
            window = None
            try:
                window = Window("bash")
                found = submit_while_reading(window, label, mode)
            except ERRORS as error:
                found = [f"stopped: {type(error).__name__}: {error}"]
            finally:
                if window is not None:
                    window.close()
            if found:
                wrong.append(f"({label}, {mode} mode) {', '.join(found)}")
            else:
                print(f"note: T9 {label}, {mode} mode: as expected", flush=True)


def main():
    if FAULT and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    unknown = ONLY - set(NAMES)
    if unknown:
        print(f"FAIL: unknown checks {sorted(unknown)}")
        return 1
    for number, body in zip(NAMES, [t1, t2, t3, t4, t5, t6, t7, t8, t9], strict=True):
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
