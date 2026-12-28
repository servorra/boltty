#!/usr/bin/env python3
"""Gate for the CPU use of the session server and the window (docs: the CPU design, items 1 to 7 and the double
masking of command output): what each idle pane asks the server, what one readiness check reads, how masking scales,
and the server's CPU under a fixed load.

Usage: gate_cpu.py [--app PATH] [--only CHECK[,CHECK...]] [--fault NAME] [--keep]

The binary is boltty (--app, else $BOLTTY_BIN, else target/release/boltty, built with the
control-faults feature), copied first into a folder of its own under the gates' temp folder so a build of target/
during the run cannot change what is tested. The gate takes the window-gate lock, <tmp>/boltty-gate.lock
(BOLTTY_GATE_LOCK, else in BOLTTY_GATE_TMP or TMPDIR), unless BOLTTY_GATE_LOCK_HELD=1 says the caller holds it. Run it
through a short TMPDIR: the windows' sockets are made in its work folders.

Three parts:

  Headless: a private session server (`--server --socket`, no window), its own HOME and XDG folders, bash as the
  shell. The owner and an agent connection talk to it directly.

  Load: the load the design was measured on. One private Xvfb, two windows side by side on one private socket, 40
  panes in all (20 a window, one pane per tab, Ctrl+Shift+T), every pane attached to a session of a private tmux
  server (`tmux -S <work>/t -f /dev/null`). K panes are busy: one prints without pause, the other K - 1 repaint the
  whole screen 30 times a second; the rest sit at a bash prompt inside tmux. Each window writes BOLTTY_REQUEST_LOG
  (one operation name per request) and its BOLTTY_CONTROL_RECORD. After a 10 s warm-up the gate measures
  for 30 s: the requests in each log, and utime + stime of the server and each window from /proc (ticks of 1/100 s;
  "ticks/s" below, 100 = one core busy). K = 0 three times, then K = 8 three times.

  Quiet machine (A0): before each load run the 1-minute load average must be under 6 (20 cores here); the gate waits
  up to 10 min for it, else the CPU checks of that load FAIL "machine not quiet". The loads before and after each run
  are printed. Other projects share the machine, so CPU is counted per process in ticks, not as a share of the machine.

Reference answers C1C were recorded on v2.0.0-dev.37 (f1be99e) on 2026-11-30, twice, the same both times.

Expected results, fixed before the build (the CPU design, approved as the gate list on 2026-11-30):

Item 1, no walk of all of /proc for a readiness check
  C1a read-cost      headless, one tab whose program is a tmux client (never reading the pty itself), quiet 3 s. The
                     server's read syscalls (syscr in /proc/<server>/io) over 200 back-to-back agent `input_state`
                     calls, less the server's own reads in the same time without calls, are at most 40 per call; the
                     same for 200 `events` calls (timeout 0). Today each call reads about two files of every process
                     on the machine (thousands).
  C1b read-scale     the same with 1500 more processes on the machine (sleep 600, started by the gate): at most 40 per
                     call, and at most 2 more per call than in C1a.
  C1c answers        input_state (v4) 3 s after each program starts, fields state, waiting, evidence and line_read,
                     equal C1C: bash --norc -i, fish --no-config -i, python3 input(), a tmux client, getpass.
  C1d cache          a tab running bash --norc -i: 3 s after it starts, `python3 -c 'input()'` typed (owner input op);
                     within 1.2 s of the input, input_state's line_read.program is "python3".
Item 2, no polling for an agent in panes without one
  C2a agent-requests load K=0, the 30 s: in each window's log, agent_transcript 0 and events at most 3 per pane (a long
                     wait renewed at most once in 10 s): 60 for 20 panes.
  C2b agent-seen     after the K=0 measurement, an agent (fake_acp_agent.py, scenario slow, name "pi") is started with
                     the owner op agent_start in the shown tab of the window that owns the workspace (the two windows
                     share one; the one that wrote it last): within 1.0 s of the reply, that window's record has
                     landmark agent-strip index 0 drawn (a box other than [0,0,0,0]); before agent_start it is not.
Item 3, a shell's exit through the change wait
  C3a exit-requests  load K=0, the 30 s: finished_shells 0 in each window's log, and window_changes at most 1.2 per pane
                     per second: 720 for 20 panes.
  C3b exit-seen      after C2b, the tmux session of one hidden idle pane of window 1 is killed, so the program in that
                     pane exits: within 0.5 s the tab is gone from the owner's list_tabs.
Item 4, workspace changes pushed to the window (W7, 0.3 s, stays in gate_pane_changes.py)
  W9 switch-drawn    after C3b, one hidden idle tab of the first window that shows its own tab is made busy (its tmux
                     session prints a line every 20 ms). 10 times (k = 0 to 9): that window's first tab is made active
                     (owner workspace_set on a connection named as that window's client, so it moves the window's own
                     view; one that names no client moves only the shared view since 2.1), 1.0 + 0.1 k s later the
                     busy tab is; a "snapshot" line follows in that window's log within 0.2 s, every time. The waits
                     cover every phase of a once-a-second tick.
  W10 hidden-stops   4 times: the busy tab shown for 1.0, 1.25, 1.5, 1.75 s, then the first tab made active: from 0.2 s
                     to 2.0 s after the reply, at most 1 "snapshot" line for the busy tab in that window's log each time
                     (its hidden refresh, every 2 s); the log's lines name the tab, and other tabs' lines do not count.
  W11 quiet-drawn    one window on its own Xvfb and server, its one pane at a bash prompt (no tmux, so the window's
                     change wait for it is a long one). `echo 4711` typed (owner input): a "snapshot" line for the
                     pane follows in the window's log within 0.5 s (else the run stops, the check cannot tell). The
                     pane then left quiet 15 s, `echo 4712` typed: a "snapshot" line follows within 0.5 s. A window
                     whose change wait for the pane outlives its client's reply deadline loses the link and FAILs.
Item 5, a lighter status tick
  C5a status-requests  load K=0, the 30 s: status, terminal_info, input_state, permission_get and agent_look together
                     at most 3 a second in each window's log: 90.
  C5b tick-gaps      after the K=0 measurement, window 0's log watched for 22 s every 20 ms: its "status" lines (the
                     tick's one request; lines within 0.3 s of the previous belong to the same tick); the gaps
                     between the starts of 20 ticks in a row are at most 1.3 s. A build without the status op has no
                     ticks to time and FAILs.
Item 6, per-pane wake-ups: W8 in gate_pane_changes.py.
Item 7, mask only what changed, and command output masked once
  M1 key-masked      headless, a 24 x 80 tab prints "-----BEGIN PRIVATE KEY-----" and 40 body lines (base64, each
                     holding the marker BODY), so the BEGIN line is above the screen: neither the owner snapshot's
                     cells nor the agent screen's lines hold BODY. The same after 50 more body lines, and again after
                     a resize to 30 x 100. Then "-----END PRIVATE KEY-----" and the lines after-end-1 to after-end-3:
                     each of the three shows in both reads.
  M2 snapshot-flat   headless, two tabs that printed 1,000 and 10,000 plain lines (10,000 is the scrollback's limit):
                     the server's CPU per owner snapshot call (3 s of back-to-back calls each, less the server's idle
                     CPU in the same time) is at most 1.5 times the 1,000-line tab's cost plus 0.5 ms.
  M3 mask-once       headless, a server started with BOLTTY_MASK_COUNT=<file> (one line per Masker::push:
                     "<tab_id> <bytes> <site>"), no window and no reads of the tab while it runs: one command prints
                     262,144 bytes (4096 lines of 63 'a' and a newline). The bytes of that tab's lines whose site
                     starts with "output", once the command has finished, are at least 262,144 and at most
                     262,144 x 1.02 + 4,096. No counter file, or no output line for the tab, is a FAIL.
Acceptance
  A1 idle-requests   load K=0, the 30 s: every request together at most 2 per pane per second in each window: 1200.
  A2 idle-cpu        load K=0: the server's ticks/s, the median of the 3 runs, at most 60 (the design's target, 30,
                     is printed). dev.37: 437 to 492.
  A3 busy-cpu        load K=8: the server's ticks/s, the median of the 3 runs, at most 400 (the design's target, 300,
                     is printed). dev.37: 807 to 900. The windows' ticks/s are printed, not checked.

Planted faults (BOLTTY_CONTROL_FAULT, set for the session server and the windows), each must fail exactly its checks:
  proc-walk C1a C1b A2         stale-input-cache C1d        agent-poll C2a A1      no-agent-started-event C2b
  exit-poll C3a                exit-no-signal C3b           workspace-poll W9 W10  status-per-pane C5a
  mask-screen-only M1          mask-whole-scrollback M2     mask-twice M3
(agent-poll and exit-poll also add requests A1 counts; the list names the checks each must fail.)

Prints one "PASS name" or "FAIL name: why" line per check, "measured" lines with the raw numbers, then PASS (exit 0)
or FAIL (exit 1).
"""

from __future__ import annotations

import base64
import itertools
import json
import os
import shutil
import signal
import socket
import statistics
import subprocess
import sys
import tempfile
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(REPO / "scripts"))
from boltty_config_xml import mark_logo_shown
from boltty_gate_app import (
    pin_binaries,
    render_env,
    start_xvfb,
    stop_processes,
    window_servers,
)

ARGS = sys.argv[1:]


def arg(name: str, default: str | None = None) -> str | None:
    """The value after `name` on the command line, or `default`."""
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(
    arg("--app")
    or os.environ.get("BOLTTY_BIN")
    or str(REPO / "target/release/boltty")
).resolve()
FAULT = arg("--fault")
KEEP = "--keep" in ARGS
TMP = os.environ.get("BOLTTY_GATE_TMP") or os.environ.get("TMPDIR") or "/tmp"
GATE_LOCK = os.environ.get("BOLTTY_GATE_LOCK") or f"{TMP}/boltty-gate.lock"
PYTHON = "/usr/bin/python3"
TMUX = shutil.which("tmux") or "/usr/bin/tmux"
FISH = shutil.which("fish") or "/usr/bin/fish"
FAKE_AGENT = REPO / "scripts/agent-view/fake_acp_agent.py"
SLOW_SCENARIO = REPO / "scripts/agent-view/scenarios/slow.json"
TICK = os.sysconf("SC_CLK_TCK")

NAMES = {
    "C1a": "read-cost",
    "C1b": "read-scale",
    "C1c": "answers",
    "C1d": "cache",
    "C2a": "agent-requests",
    "C2b": "agent-seen",
    "C3a": "exit-requests",
    "C3b": "exit-seen",
    "W9": "switch-drawn",
    "W10": "hidden-stops",
    "W11": "quiet-drawn",
    "C5a": "status-requests",
    "C5b": "tick-gaps",
    "M1": "key-masked",
    "M2": "snapshot-flat",
    "M3": "mask-once",
    "A1": "idle-requests",
    "A2": "idle-cpu",
    "A3": "busy-cpu",
}
FAULTS = {
    "proc-walk": ("C1a", "C1b", "A2"),
    "stale-input-cache": ("C1d",),
    "agent-poll": ("C2a", "A1"),
    "no-agent-started-event": ("C2b",),
    "exit-poll": ("C3a",),
    "exit-no-signal": ("C3b",),
    "workspace-poll": ("W9", "W10"),
    "status-per-pane": ("C5a",),
    "mask-screen-only": ("M1",),
    "mask-whole-scrollback": ("M2",),
    "mask-twice": ("M3",),
}

# ---------------------------------------------------------------- fixed values

READ_CALLS = 200
READS_PER_CALL_MAX = 40
EXTRA_PROCESSES = 1500
READS_SCALE_MAX = 2
C1C = {
    "bash": {
        "state": "waiting",
        "waiting": True,
        "evidence": "pty_read",
        "line_read": {
            "program": "bash",
            "script": False,
            "canonical": False,
            "echo": False,
        },
    },
    "fish": {
        "state": "waiting",
        "waiting": True,
        "evidence": "prompt",
        "line_read": None,
    },
    "python-input": {
        "state": "waiting",
        "waiting": True,
        "evidence": "pty_read",
        "line_read": {
            "program": "python3",
            "script": True,
            "canonical": True,
            "echo": True,
        },
    },
    "tmux-client": {
        "state": "running",
        "waiting": False,
        "evidence": "none",
        "line_read": None,
    },
    "getpass": {
        "state": "waiting",
        "waiting": True,
        "evidence": "pty_read",
        "line_read": {
            "program": "python3",
            "script": True,
            "canonical": True,
            "echo": False,
        },
    },
}
ANSWER_FIELDS = ("state", "waiting", "evidence", "line_read")
CACHE_SECONDS = 1.2

PANES, WINDOWS, BUSY = 40, 2, 8
PER_WINDOW = PANES // WINDOWS
WARM_SECONDS, MEASURE_SECONDS = 10.0, 30.0
RUNS = 3
QUIET_LOAD, QUIET_WAIT = 6.0, 600.0
EVENTS_PER_PANE_10S = 1
WINDOW_CHANGES_PER_PANE_S = 1.2
STATUS_KINDS = (
    "status",
    "terminal_info",
    "input_state",
    "permission_get",
    "agent_look",
)
STATUS_PER_S = 3
ALL_PER_PANE_S = 2
AGENT_SEEN_SECONDS = 1.0
EXIT_SEEN_SECONDS = 0.5
SWITCHES, SWITCH_DRAWN_SECONDS = 10, 0.2
HIDDEN_FROM, HIDDEN_TO, HIDDEN_MAX = 0.2, 2.0, 1
HIDDEN_AFTER = (1.0, 1.25, 1.5, 1.75)
QUIET_SECONDS, QUIET_DRAWN_SECONDS = 15.0, 0.5
TICK_WATCH_SECONDS, TICK_BURST_GAP, TICK_GAP_MAX, TICK_GAPS = 22.0, 0.3, 1.3, 20
IDLE_CPU_MAX, IDLE_CPU_TARGET = 60.0, 30.0
BUSY_CPU_MAX, BUSY_CPU_TARGET = 400.0, 300.0

BODY = "QUJDREVGR0hJSktMTU5PUFFSU1RVVldYWVo"
BODY_FIRST, BODY_MORE = 40, 50
SNAPSHOT_SMALL, SNAPSHOT_LARGE = 1_000, 10_000
SNAPSHOT_SECONDS, SNAPSHOT_RATIO, SNAPSHOT_SLACK_MS = 3.0, 1.5, 0.5
MASK_BYTES = 262_144
MASK_MAX = int(MASK_BYTES * 1.02) + 4096

results: dict[str, bool] = {}


class Fail(Exception):
    """A step the checks depend on did not happen."""


def chosen() -> list[str]:
    """The checks this run makes (--only), in NAMES order."""
    only = arg("--only")
    return [n for n in NAMES if not only or n in only.split(",")]


def wanted(*numbers: str) -> bool:
    return any(n in chosen() for n in numbers)


def check(number: str, passed: bool, why: str = "") -> None:
    """Records and prints one check's result; a check is reported once."""
    if number in results or number not in chosen():
        return
    results[number] = bool(passed)
    print(
        f"PASS {number} {NAMES[number]}"
        if passed
        else f"FAIL {number} {NAMES[number]}: {why}",
        flush=True,
    )


def fail_all(numbers: tuple[str, ...] | list[str], why: str) -> None:
    for number in numbers:
        check(number, False, why)


def measured(text: str) -> None:
    print(f"measured: {text}", flush=True)


def until(
    test: Callable[[], Any], label: str, seconds: float, step: float = 0.05
) -> Any:
    """`test()`'s first true value within `seconds`; raises Fail naming `label` otherwise."""
    end = time.monotonic() + seconds
    while True:
        value = test()
        if value:
            return value
        if time.monotonic() >= end:
            raise Fail(f"{label} (not within {seconds:g} s)")
        time.sleep(step)


def within(test: Callable[[], Any], seconds: float, step: float = 0.01) -> float | None:
    """Seconds until `test()` is true, polling every `step`; None when it is not within `seconds`."""
    start = time.monotonic()
    while True:
        if test():
            return time.monotonic() - start
        if time.monotonic() - start >= seconds:
            return None
        time.sleep(step)


# ---------------------------------------------------------------- /proc


def ticks(pid: int) -> int:
    """utime + stime of the whole process, in clock ticks."""
    stat = Path(f"/proc/{pid}/stat").read_text(encoding="ascii")
    fields = stat[stat.rindex(")") + 2 :].split()
    return int(fields[11]) + int(fields[12])


def read_syscalls(pid: int) -> int:
    """The process's read syscalls so far (syscr in /proc/<pid>/io)."""
    for line in Path(f"/proc/{pid}/io").read_text(encoding="ascii").splitlines():
        if line.startswith("syscr:"):
            return int(line.split()[1])
    raise Fail(f"no syscr in /proc/{pid}/io")


# ---------------------------------------------------------------- connections


class Conn:
    """One socket connection to a session server; `call` returns the result or raises Fail with the error."""

    def __init__(self, path: Path) -> None:
        self.stream = socket.socket(socket.AF_UNIX)
        self.stream.settimeout(30)
        self.stream.connect(str(path))
        self.reader = self.stream.makefile("rb")
        self.seq = 0

    def call(self, version: int, op: str, **arguments: Any) -> Any:
        self.seq += 1
        message = dict(v=version, id=str(self.seq), op=op, **arguments)
        self.stream.sendall((json.dumps(message) + "\n").encode())
        line = self.reader.readline(64 << 20)
        if not line:
            raise Fail(f"{op}: the server closed the connection")
        reply = json.loads(line)
        if reply.get("ok") is not True:
            raise Fail(f"{op}: {reply.get('error')}")
        return reply["result"]

    def close(self) -> None:
        try:
            self.reader.close()
            self.stream.close()
        except OSError:
            pass


def b64(text: str) -> str:
    return base64.b64encode(text.encode()).decode()


def snapshot_text(owner: Conn, tab: str) -> list[str]:
    """The owner snapshot of `tab` as text rows."""
    snap = owner.call(3, "snapshot", tab_id=tab)["snapshot"]
    cols, cells = snap["cols"], snap["cells"]
    return [
        "".join(c.get("ch", " ") or " " for c in cells[i : i + cols])
        for i in range(0, len(cells), cols)
    ]


def screen_text(agent: Conn, tab: str) -> list[str]:
    """The agent screen read of `tab`."""
    return list(agent.call(4, "screen", tab_id=tab)["lines"])


# ---------------------------------------------------------------- the headless server


def private_folder(path: Path) -> Path:
    path.mkdir(parents=True, exist_ok=True)
    path.chmod(0o700)
    return path


class Headless:
    """A private session server with no window."""

    def __init__(self, app: Path, extra_env: dict[str, str] | None = None) -> None:
        self.work = Path(tempfile.mkdtemp(prefix="boltty-cpu-h-", dir=TMP))
        self.sock = self.work / "s"
        self.home = private_folder(self.work / "home")
        for name in ("config/boltty", "data", "state", "cache", "run"):
            private_folder(self.work / name)
        (self.work / "config/boltty/config.xml").write_text(
            '<?xml version="1.0"?>\n<boltty version="1">\n  <post_ai>false</post_ai>\n</boltty>\n',
            encoding="utf-8",
        )
        mark_logo_shown(str(self.work / "state"))
        env = {
            "HOME": str(self.home),
            "PATH": "/usr/bin:/bin",
            "SHELL": "/bin/bash",
            "LANG": "C.UTF-8",
            "TZ": "UTC",
            "XDG_RUNTIME_DIR": str(self.work / "run"),
            "XDG_CONFIG_HOME": str(self.work / "config"),
            "XDG_DATA_HOME": str(self.work / "data"),
            "XDG_STATE_HOME": str(self.work / "state"),
            "XDG_CACHE_HOME": str(self.work / "cache"),
            "TMUX_TMPDIR": str(self.work),
            **(extra_env or {}),
        }
        if FAULT:
            env["BOLTTY_CONTROL_FAULT"] = FAULT
        self.env = env
        self.errors = (self.work / "server.err").open("wb")
        self.process = subprocess.Popen(
            [str(Path(app).with_name("boltty-server")), "--server", "--socket", str(self.sock)],
            env=env,
            cwd=self.home,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=self.errors,
            start_new_session=True,
        )
        token = Path(str(self.sock) + ".owner")
        until(
            lambda: (
                self.process.poll() is not None
                or (self.sock.exists() and token.exists())
            ),
            "server socket",
            20,
        )
        if self.process.poll() is not None:
            raise Fail(f"the server exited {self.process.returncode}")
        self.owner = Conn(self.sock)
        self.owner.call(3, "auth", token=token.read_text().strip())
        self.pid = int(self.owner.call(3, "hello")["server_pid"])
        self.agent = Conn(self.sock)

    def tab(self, argv: list[str], rows: int = 24, cols: int = 80) -> str:
        tab = self.owner.call(1, "open_tab", rows=rows, cols=cols, allow_agent=True)[
            "tab_id"
        ]
        self.owner.call(1, "run", tab_id=tab, argv=argv, cwd=str(self.home))
        return tab

    def tmux_client(self) -> str:
        sock = self.work / "t"
        return self.tab(
            [
                TMUX,
                "-S",
                str(sock),
                "-f",
                "/dev/null",
                "new-session",
                "/bin/bash",
                "--norc",
                "-i",
            ]
        )

    def input_state(self, tab: str) -> dict[str, Any]:
        return self.agent.call(4, "input_state", tab_id=tab)

    def close(self) -> None:
        for conn in (getattr(self, "owner", None), getattr(self, "agent", None)):
            if conn:
                conn.close()
        subprocess.run(
            [TMUX, "-S", str(self.work / "t"), "kill-server"],
            check=False,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        try:
            os.killpg(self.process.pid, signal.SIGTERM)
            self.process.wait(timeout=5)
        except ProcessLookupError:
            pass
        except subprocess.TimeoutExpired:
            os.killpg(self.process.pid, signal.SIGKILL)
            self.process.wait()
        self.errors.close()
        sweep(self.work)
        if not KEEP:
            shutil.rmtree(self.work, ignore_errors=True)


def sweep(folder: Path) -> None:
    """Kills any process left whose command line or working folder is inside `folder`."""
    mark = os.fsencode(str(folder))
    for attempt in range(2):
        left = []
        for entry in Path("/proc").iterdir():
            if not entry.name.isdigit() or int(entry.name) == os.getpid():
                continue
            try:
                hit = mark in (entry / "cmdline").read_bytes() or os.fsencode(
                    os.readlink(entry / "cwd")
                ).startswith(mark)
            except OSError:
                continue
            if hit:
                left.append(int(entry.name))
        if not left:
            return
        for pid in left:
            try:
                os.kill(pid, signal.SIGTERM if attempt == 0 else signal.SIGKILL)
            except ProcessLookupError:
                pass
        time.sleep(1)


def reads_per_call(h: Headless, call: Callable[[], Any]) -> float:
    """The server's read syscalls per call of `call`, less its own reads over the same time without calls."""
    r0, t0 = read_syscalls(h.pid), time.monotonic()
    for _ in range(READ_CALLS):
        call()
    spent, r1 = time.monotonic() - t0, read_syscalls(h.pid)
    b0 = read_syscalls(h.pid)
    time.sleep(spent)
    idle = read_syscalls(h.pid) - b0
    return (r1 - r0 - idle) / READ_CALLS


def headless_reads(app: Path) -> None:
    """C1a and C1b."""
    h = Headless(app)
    sleepers: list[subprocess.Popen[bytes]] = []
    try:
        tab = h.tmux_client()
        time.sleep(3.0)
        calls = {
            "input_state": lambda: h.agent.call(4, "input_state", tab_id=tab),
            "events": lambda: h.agent.call(
                4, "events", tab_id=tab, after=0, limit=16, timeout_ms=0
            ),
        }
        base = {name: reads_per_call(h, call) for name, call in calls.items()}
        for _ in range(EXTRA_PROCESSES):
            sleepers.append(
                subprocess.Popen(
                    ["sleep", "600"],
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL,
                )
            )
        time.sleep(1.0)
        more = {name: reads_per_call(h, call) for name, call in calls.items()}
        machine = sum(entry.name.isdigit() for entry in Path("/proc").iterdir())
        measured(
            f"read syscalls per call {json.dumps({k: round(v, 1) for k, v in base.items()})}; with "
            f"{EXTRA_PROCESSES} more processes ({machine} on the machine) "
            f"{json.dumps({k: round(v, 1) for k, v in more.items()})}"
        )
        check(
            "C1a",
            all(v <= READS_PER_CALL_MAX for v in base.values()),
            f"reads per call {base}, want each <= {READS_PER_CALL_MAX}",
        )
        check(
            "C1b",
            all(
                more[k] <= READS_PER_CALL_MAX and more[k] - base[k] <= READS_SCALE_MAX
                for k in more
            ),
            f"reads per call {more} with {EXTRA_PROCESSES} more processes, against {base}; want each <= "
            f"{READS_PER_CALL_MAX} and at most {READS_SCALE_MAX} more",
        )
    finally:
        for sleeper in sleepers:
            sleeper.kill()
        for sleeper in sleepers:
            sleeper.wait()
        h.close()


def headless_answers(app: Path) -> None:
    """C1c and C1d."""
    h = Headless(app)
    try:
        cases: dict[str, list[str] | None] = {
            "bash": ["/bin/bash", "--norc", "--noprofile", "-i"],
            "fish": [FISH, "--no-config", "-i"],
            "python-input": [PYTHON, "-c", "input('name: ')"],
            "tmux-client": None,
            "getpass": [PYTHON, "-c", "import getpass; getpass.getpass('pw: ')"],
        }
        if wanted("C1c"):
            wrong = []
            for name, argv in cases.items():
                tab = h.tmux_client() if argv is None else h.tab(argv)
                time.sleep(3.0)
                state = h.input_state(tab)
                got = {k: state.get(k) for k in ANSWER_FIELDS}
                if got != C1C[name]:
                    wrong.append(f"{name}: {got}, want {C1C[name]}")
            check("C1c", not wrong, "; ".join(wrong))
        if wanted("C1d"):
            tab = h.tab(["/bin/bash", "--norc", "--noprofile", "-i"])
            time.sleep(3.0)
            before = (h.input_state(tab).get("line_read") or {}).get("program")
            h.owner.call(3, "input", tab_id=tab, data=b64("python3 -c 'input()'\r"))
            seen = within(
                lambda: (
                    (h.input_state(tab).get("line_read") or {}).get("program")
                    == "python3"
                ),
                CACHE_SECONDS,
                step=0.02,
            )
            measured(
                f"input_state program before {before!r}; python3 seen after {seen} s"
            )
            check(
                "C1d",
                seen is not None,
                f"line_read.program {(h.input_state(tab).get('line_read') or {}).get('program')!r} "
                f"{CACHE_SECONDS:g} s after typing python3, want 'python3'",
            )
    finally:
        h.close()


KEY_SCRIPT = (
    """
import sys, time, pathlib
work = pathlib.Path(sys.argv[1])
def body(start, count):
    for i in range(start, start + count):
        print("%s%04d" % ("{body}", i), flush=True)
def wait(name):
    while not (work / name).exists():
        time.sleep(0.05)
print("-----BEGIN PRIVATE KEY-----", flush=True)
body(0, {first})
(work / "printed1").touch()
wait("go2")
body({first}, {more})
(work / "printed2").touch()
wait("go3")
print("-----END PRIVATE KEY-----", flush=True)
for i in range(1, 4):
    print("after-end-%d" % i, flush=True)
(work / "printed3").touch()
time.sleep(600)
""".replace("{body}", BODY)
    .replace("{first}", str(BODY_FIRST))
    .replace("{more}", str(BODY_MORE))
)


def headless_masking(app: Path) -> None:
    """M1 and M2."""
    h = Headless(app)
    try:
        if wanted("M1"):
            script = h.work / "key.py"
            script.write_text(KEY_SCRIPT, encoding="utf-8")
            tab = h.tab([PYTHON, str(script), str(h.work)])
            wrong = []

            def leaks(stage: str) -> None:
                time.sleep(0.5)
                for label, lines in (
                    ("owner snapshot", snapshot_text(h.owner, tab)),
                    ("agent screen", screen_text(h.agent, tab)),
                ):
                    shown = [line.strip() for line in lines if BODY in line]
                    if shown:
                        wrong.append(
                            f"{stage}: the {label} shows {len(shown)} key lines, e.g. {shown[0]!r}"
                        )

            until(lambda: (h.work / "printed1").exists(), "the key's first lines", 10)
            leaks("BEGIN above the screen")
            (h.work / "go2").touch()
            until(lambda: (h.work / "printed2").exists(), "more key lines", 10)
            leaks("after 50 more lines")
            h.owner.call(3, "resize", tab_id=tab, rows=30, cols=100)
            leaks("after a resize to 30 x 100")
            (h.work / "go3").touch()
            until(lambda: (h.work / "printed3").exists(), "the END line", 10)
            time.sleep(0.5)
            for label, lines in (
                ("owner snapshot", snapshot_text(h.owner, tab)),
                ("agent screen", screen_text(h.agent, tab)),
            ):
                text = "\n".join(lines)
                missing = [
                    f"after-end-{i}"
                    for i in range(1, 4)
                    if f"after-end-{i}" not in text
                ]
                if missing:
                    wrong.append(f"after END the {label} lacks {missing}")
            check("M1", not wrong, "; ".join(wrong))
        if wanted("M2"):
            costs = {}
            for lines in (SNAPSHOT_SMALL, SNAPSHOT_LARGE):
                done = h.work / f"printed-{lines}"
                tab = h.tab(
                    [
                        PYTHON,
                        "-c",
                        (
                            f"import pathlib,time\nfor i in range({lines}): print('plain line %06d' % i)\n"
                            f"pathlib.Path({str(done)!r}).touch()\ntime.sleep(600)"
                        ),
                    ]
                )
                until(done.exists, f"{lines} lines printed", 60)
                time.sleep(1.0)
                costs[lines] = snapshot_cost(h, tab)
            measured(
                f"server CPU per owner snapshot: {SNAPSHOT_SMALL} lines {costs[SNAPSHOT_SMALL]:.2f} ms, "
                f"{SNAPSHOT_LARGE} lines {costs[SNAPSHOT_LARGE]:.2f} ms"
            )
            limit = SNAPSHOT_RATIO * costs[SNAPSHOT_SMALL] + SNAPSHOT_SLACK_MS
            check(
                "M2",
                costs[SNAPSHOT_LARGE] <= limit,
                f"{costs[SNAPSHOT_LARGE]:.2f} ms per snapshot with {SNAPSHOT_LARGE} lines, want <= {limit:.2f} "
                f"({SNAPSHOT_RATIO:g} x {costs[SNAPSHOT_SMALL]:.2f} + {SNAPSHOT_SLACK_MS:g})",
            )
    finally:
        h.close()


def snapshot_cost(h: Headless, tab: str) -> float:
    """Milliseconds of server CPU per owner snapshot of `tab`, less the server's idle CPU over the same time."""
    c0, t0, calls = ticks(h.pid), time.monotonic(), 0
    while time.monotonic() - t0 < SNAPSHOT_SECONDS:
        h.owner.call(3, "snapshot", tab_id=tab)
        calls += 1
    spent, c1 = time.monotonic() - t0, ticks(h.pid)
    i0 = ticks(h.pid)
    time.sleep(spent)
    idle = ticks(h.pid) - i0
    return max(c1 - c0 - idle, 0) * 1000.0 / TICK / calls


def headless_mask_count(app: Path) -> None:
    """M3."""
    counter = Path(tempfile.mkdtemp(prefix="boltty-cpu-m-", dir=TMP)) / "mask.count"
    h = Headless(app, {"BOLTTY_MASK_COUNT": str(counter)})
    try:
        done = h.work / "printed"
        tab = h.tab(
            [
                PYTHON,
                "-c",
                (
                    f"import sys,pathlib,time\nsys.stdout.write(('a'*63+chr(10))*4096)\n"
                    f"sys.stdout.flush()\npathlib.Path({str(done)!r}).touch()"
                ),
            ]
        )
        until(done.exists, "the output printed", 30)
        time.sleep(2.0)  # the command's end and the masker's last flush
        if not counter.exists():
            check("M3", False, "no mask counter (BOLTTY_MASK_COUNT wrote no file)")
            return
        total, sites = 0, {}
        for line in counter.read_text(encoding="utf-8", errors="replace").splitlines():
            parts = line.split()
            if len(parts) == 3 and parts[0] == tab and parts[2].startswith("output"):
                total += int(parts[1])
                sites[parts[2]] = sites.get(parts[2], 0) + int(parts[1])
        measured(f"masker bytes for {MASK_BYTES} printed: {total} by site {sites}")
        if not sites:
            check("M3", False, f"no output line for tab {tab} in the mask counter")
        else:
            check(
                "M3",
                MASK_BYTES <= total <= MASK_MAX,
                f"{total} bytes through the masker for {MASK_BYTES} printed ({sites}), want {MASK_BYTES}..{MASK_MAX}",
            )
    finally:
        h.close()
        shutil.rmtree(counter.parent, ignore_errors=True)


# ---------------------------------------------------------------- the load

WINDOW_CONFIG = """<?xml version="1.0"?>
<boltty version="1">
  <new_window_panes>1</new_window_panes>
  <restore_layout>false</restore_layout>
  <tab_style>vertical</tab_style>
  <tab_groups>none</tab_groups>
  <tools_panel>off</tools_panel>
  <cursor_blink>off</cursor_blink>
  <animations>false</animations>
  <post_ai>false</post_ai>
</boltty>
"""
BUSY_SCRIPT = """
import sys, time
if sys.argv[1] == "flood":
    line = "x" * 79 + "\\n"
    while True:
        sys.stdout.write(line * 64)
else:
    rate, frame = float(sys.argv[2]), 0
    while True:
        frame += 1
        sys.stdout.write("\\x1b[H" + "".join("%04d %s\\n" % (frame, chr(65 + (frame + r) % 26) * 150) for r in range(44)))
        sys.stdout.flush()
        time.sleep(1.0 / rate)
"""


class Load:
    """The two windows, their session server and the tmux server of one load run."""

    def __init__(self, app: Path, busy: int) -> None:
        self.work = Path(tempfile.mkdtemp(prefix="cpu-", dir=TMP))
        self.sock = self.work / "s"
        self.tmux_sock = self.work / "t"
        self.procs: list[subprocess.Popen[bytes]] = []
        self.windows: list[tuple[subprocess.Popen[bytes], str]] = []
        self.first_panes: list[str] = []
        self.busy_count = busy
        self.server: int | None = None
        for name in ("home/rig", "config", "data", "state", "cache", "run"):
            private_folder(self.work / name)
        private_folder(self.work)
        (self.work / "home/.bashrc").write_text(
            "PS1='$ '\ncd ~/rig\n", encoding="utf-8"
        )
        (self.work / "busy.py").write_text(BUSY_SCRIPT, encoding="utf-8")
        self.config = self.work / "config.xml"
        self.config.write_text(WINDOW_CONFIG, encoding="utf-8")
        self.app = app

    def start(self) -> None:
        width, height = 1600, 1000
        self.display(width * WINDOWS, height + 100)
        for index in range(WINDOWS):
            self.open_window(index, width, height)
        self.connect()
        self.layout: list[list[str]] = []
        for (_, wid), first in zip(self.windows, self.first_panes):
            mine = [first]
            while len(mine) < PER_WINDOW:
                self.focus(wid)
                self.x("key", "ctrl+shift+t")
                known = (
                    {p for w in self.layout for p in w}
                    | set(self.first_panes)
                    | set(mine)
                )
                new = until(
                    lambda known=known: [p for p in self.pane_ids() if p not in known],
                    "a new tab",
                    20,
                )
                mine.append(new[0])
            self.layout.append(mine)
        for pane in (p for w in self.layout for p in w):
            until(
                lambda pane=pane: self.cwd(pane).endswith("/rig"), "a shell starts", 30
            )
        self.start_tmux()

    def connect(self) -> None:
        """The owner connection, once the first window has started the server."""
        self.views: dict[int, Conn] = {}
        self.owner = Conn(self.sock)
        self.owner.call(
            3, "auth", token=Path(str(self.sock) + ".owner").read_text().strip()
        )
        self.server = int(self.owner.call(3, "hello")["server_pid"])

    def display(self, width: int, height: int) -> None:
        """Starts the private Xvfb and sets the environment every window of the run gets."""
        xvfb, display = start_xvfb(f"{width}x{height}x24")
        self.procs.append(xvfb)
        env = {
            k: v
            for k, v in os.environ.items()
            if not k.startswith(
                (
                    "XDG_",
                    "BOLTTY",
                    "WAYLAND",
                    "DBUS",
                    "GNOME",
                    "GSETTINGS",
                    "VTE",
                    "DISPLAY",
                    "GIT_",
                    "TMUX",
                )
            )
        }
        mark_logo_shown(str(self.work / "state"))
        env.update(
            HOME=str(self.work / "home"),
            XDG_CONFIG_HOME=str(self.work / "config"),
            XDG_DATA_HOME=str(self.work / "data"),
            XDG_STATE_HOME=str(self.work / "state"),
            XDG_CACHE_HOME=str(self.work / "cache"),
            XDG_RUNTIME_DIR=str(self.work / "run"),
            TMUX_TMPDIR=str(self.work),
            SHELL="/bin/bash",
            TZ="UTC",
            GSETTINGS_BACKEND="memory",
            GPUI_X11_SCALE_FACTOR="1",
            LP_NUM_THREADS=os.environ.get("LP_NUM_THREADS", "8"),
            PATH="/usr/bin:/bin",
            DISPLAY=display,
        )
        if FAULT:
            env["BOLTTY_CONTROL_FAULT"] = FAULT
        render_env(env)
        self.env = env

    def open_window(self, index: int, width: int, height: int) -> None:
        err = (self.work / f"window{index}.err").open("wb")
        own_tab = ["--exec", "exec bash"] if index else []
        env = dict(self.env, BOLTTY_REQUEST_LOG=str(self.log(index)))
        env["BOLTTY_CONTROL_RECORD"] = str(self.work / f"record{index}.jsonl")
        window = subprocess.Popen(
            [
                str(self.app),
                "--socket",
                str(self.sock),
                "--config",
                str(self.config),
                "--size",
                f"{width}x{height}",
                *own_tab,
            ],
            env=env,
            cwd=str(self.work / "home"),
            stdout=subprocess.DEVNULL,
            stderr=err,
        )
        self.procs.append(window)

        def ready() -> bool:
            if window.poll() is not None:
                raise Fail(
                    f"window {index} exited: {(self.work / f'window{index}.err').read_text(errors='replace')[-300:]}"
                )
            return self.sock.exists()

        until(ready, "window socket", 40)
        wid = str(
            until(
                lambda: subprocess.run(
                    ["xdotool", "search", "--pid", str(window.pid)],
                    env=self.env,
                    check=False,
                    capture_output=True,
                    text=True,
                ).stdout.split(),
                "window id",
                40,
            )[0]
        )
        self.x("windowsize", "--sync", wid, str(width), str(height))
        self.x("windowmove", "--sync", wid, str(index * width), "0")
        self.windows.append((window, wid))
        fresh = until(
            lambda: [p for p in self.pane_ids() if p not in self.first_panes],
            "the window's first pane",
            20,
        )
        self.first_panes.append(fresh[0])
        time.sleep(2)

    def start_tmux(self) -> None:
        panes = [p for w in self.layout for p in w]
        visible = [w[-1] for w in self.layout]
        hidden = [p for p in panes if p not in visible]
        busy = visible[: self.busy_count]
        left = self.busy_count - len(busy)
        if left > 0:
            step = len(hidden) / left
            busy += [hidden[int(i * step)] for i in range(left)]
        self.busy = busy
        self.tmux(
            "-f", "/dev/null", "start-server", ";", "set", "-g", "exit-empty", "off"
        )
        self.session = {}
        for number, pane in enumerate(panes):
            cmd: list[str] = []
            if pane in busy:
                kind = "flood" if busy.index(pane) == len(busy) - 1 else "redraw 30"
                cmd = [f"python3 {self.work / 'busy.py'} {kind}"]
            self.tmux(
                "new-session",
                "-d",
                "-s",
                f"p{number}",
                "-x",
                "160",
                "-y",
                "45",
                "-c",
                str(self.work / "home/rig"),
                *cmd,
            )
            self.session[pane] = f"p{number}"
        for pane in panes:
            text = f"exec {TMUX} -S {self.tmux_sock} attach -t {self.session[pane]}\r"
            self.owner.call(3, "input", tab_id=pane, data=b64(text))
        until(
            lambda: self.tmux_clients() >= len(panes), "every pane attaches to tmux", 60
        )

    # helpers

    def log(self, index: int) -> Path:
        return self.work / f"requests{index}.log"

    def x(self, *args: str) -> None:
        subprocess.run(
            ["xdotool", *args], env=self.env, check=True, stdout=subprocess.DEVNULL
        )

    def focus(self, wid: str) -> None:
        for attempt in range(5):
            try:
                self.x("windowfocus", "--sync", wid)
                return
            except subprocess.CalledProcessError:
                if attempt == 4:
                    raise Fail(f"cannot focus window {wid}") from None
                time.sleep(0.5 * 2**attempt)

    def tmux(self, *args: str) -> str:
        return subprocess.run(
            [TMUX, "-S", str(self.tmux_sock), *args],
            env=self.env,
            check=True,
            capture_output=True,
            text=True,
        ).stdout

    def tmux_clients(self) -> int:
        return len(self.tmux("list-clients", "-F", "#{client_tty}").split())

    def pane_ids(self) -> list[str]:
        if not self.sock.exists():
            return []
        conn = getattr(self, "owner", None)
        if conn is None:
            conn = Conn(self.sock)
            conn.call(
                3, "auth", token=Path(str(self.sock) + ".owner").read_text().strip()
            )
        return [str(t.get("tab_id")) for t in conn.call(1, "list_tabs")["tabs"]]

    def cwd(self, pane: str) -> str:
        try:
            return str(self.owner.call(3, "terminal_cwd", tab_id=pane).get("cwd") or "")
        except Fail:
            return ""

    def log_entries(
        self, index: int, start: int = 0
    ) -> tuple[list[tuple[str, str | None]], int]:
        """The window's request log from byte `start` on, as (operation, tab id or None) per line, and the byte it
        ends at. A line is the operation's name, then the tab id after a space when the request names a tab."""
        try:
            data = self.log(index).read_bytes()
        except OSError:
            return [], start
        entries = []
        for line in data[start:].decode("utf-8", errors="replace").splitlines():
            words = line.split()
            if words:
                entries.append((words[0], words[1] if len(words) > 1 else None))
        return entries, len(data)

    def log_lines(self, index: int, start: int = 0) -> tuple[list[str], int]:
        """The operations in the window's request log from byte `start` on, and the byte it ends at."""
        entries, end = self.log_entries(index, start)
        return [op for op, _ in entries], end

    def view(self, window: int) -> Conn:
        """An owner connection to window `window`'s own view. Since 2.1 a window names itself as a client of the
        server and keeps its own current tab; a workspace_set from a connection that names no client moves only the
        view such connections share, never a window's. The window's client id is its record's `session-client` line.
        A server without views per client gives no id: the shared owner connection is that window's view then."""
        if window in self.views:
            return self.views[window]
        client = until(
            lambda: (self.landmark("session-client", 0, window) or {}).get("client") is not None
            and (self.landmark("session-client", 0, window) or {}),
            f"window {window}'s session-client record line",
            10,
        ).get("client")
        conn = self.owner
        if client:
            conn = Conn(self.sock)
            conn.call(3, "auth", token=Path(str(self.sock) + ".owner").read_text().strip())
            conn.call(3, "hello", client=client)
        self.views[window] = conn
        return conn

    def shown(self) -> int:
        """The first window whose own view shows one of its own tabs; W9, W10 and C2b switch and watch that
        window."""
        for index, panes in enumerate(self.layout):
            space = self.view(index).call(3, "workspace_get")
            focused = {group.get("focus") for group in space["groups"]}
            if set(panes) & focused:
                return index
        raise Fail("no window shows one of its own tabs")

    def landmark(self, name: str, index: int, window: int) -> dict[str, Any] | None:
        """Window `window`'s latest record line for landmark `name` at `index`."""
        found = None
        try:
            text = (self.work / f"record{window}.jsonl").read_text(
                encoding="utf-8", errors="replace"
            )
        except OSError:
            return None
        for line in text.splitlines():
            try:
                record = json.loads(line)
            except ValueError:
                continue
            if (
                record.get("record") == "landmark"
                and record.get("name") == name
                and record.get("index") == index
            ):
                found = record
        return found

    def activate(self, pane: str, window: int) -> None:
        """Makes the tab holding `pane` the current tab of window `window`'s own view."""
        conn = self.view(window)
        space = conn.call(3, "workspace_get")
        # A view's groups also say how many other clients show each (`clients`), which a set does not take back.
        groups = [{k: v for k, v in group.items() if k != "clients"} for group in space["groups"]]
        for group_index, group in enumerate(groups):
            if f'"{pane}"' in json.dumps(group):
                conn.call(
                    3,
                    "workspace_set",
                    revision=space["revision"],
                    groups=groups,
                    active=group_index,
                )
                return
        raise Fail(f"pane {pane} is in no workspace group")

    # measuring

    def measure(self) -> dict[str, Any]:
        """CPU ticks of the server and the windows and each window's requests over MEASURE_SECONDS after the warm-up."""
        assert self.server is not None
        time.sleep(WARM_SECONDS)
        pids = {
            "server": self.server,
            **{f"window{i}": w.pid for i, (w, _) in enumerate(self.windows)},
        }
        marks = [self.log_lines(i)[1] for i in range(WINDOWS)]
        before = {k: ticks(p) for k, p in pids.items()}
        load0, t0 = os.getloadavg()[0], time.monotonic()
        time.sleep(MEASURE_SECONDS)
        after = {k: ticks(p) for k, p in pids.items()}
        seconds, load1 = time.monotonic() - t0, os.getloadavg()[0]
        requests = []
        for i in range(WINDOWS):
            counts: dict[str, int] = {}
            for op in self.log_lines(i, marks[i])[0]:
                counts[op] = counts.get(op, 0) + 1
            requests.append(counts)
        rates = {k: (after[k] - before[k]) / seconds * 100.0 / TICK for k in pids}
        return {
            "rates": rates,
            "requests": requests,
            "seconds": seconds,
            "load": (round(load0, 2), round(load1, 2)),
        }

    def close(self) -> None:
        subprocess.run(
            [TMUX, "-S", str(self.tmux_sock), "kill-server"],
            check=False,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        if self.server:
            stop_processes([self.server])
        for process in reversed(self.procs):
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait()
        stop_processes(window_servers(self.sock))
        sweep(self.work)
        if not KEEP:
            shutil.rmtree(self.work, ignore_errors=True)


def quiet() -> bool:
    """Waits up to QUIET_WAIT for a 1-minute load average under QUIET_LOAD; whether it came."""
    return (
        within(lambda: os.getloadavg()[0] < QUIET_LOAD, QUIET_WAIT, step=5.0)
        is not None
    )


def idle_counts(run: dict[str, Any]) -> None:
    """C2a, C3a, C5a and A1 from the first K=0 run's request logs."""
    s = run["seconds"]
    scale = s / 10.0
    wrong: dict[str, list[str]] = {"C2a": [], "C3a": [], "C5a": [], "A1": []}
    for index, counts in enumerate(run["requests"]):
        events_max = EVENTS_PER_PANE_10S * PER_WINDOW * scale
        if counts.get("agent_transcript", 0) or counts.get("events", 0) > events_max:
            wrong["C2a"].append(
                f"window {index}: agent_transcript {counts.get('agent_transcript', 0)} (want 0), "
                f"events {counts.get('events', 0)} (want <= {events_max:.0f})"
            )
        changes_max = WINDOW_CHANGES_PER_PANE_S * PER_WINDOW * s
        if (
            counts.get("finished_shells", 0)
            or counts.get("window_changes", 0) > changes_max
        ):
            wrong["C3a"].append(
                f"window {index}: finished_shells {counts.get('finished_shells', 0)} (want 0), "
                f"window_changes {counts.get('window_changes', 0)} (want <= {changes_max:.0f})"
            )
        status = sum(counts.get(k, 0) for k in STATUS_KINDS)
        if status > STATUS_PER_S * s:
            wrong["C5a"].append(
                f"window {index}: {status} status requests, want <= {STATUS_PER_S * s:.0f}"
            )
        total = sum(counts.values())
        if total > ALL_PER_PANE_S * PER_WINDOW * s:
            wrong["A1"].append(
                f"window {index}: {total} requests, want <= {ALL_PER_PANE_S * PER_WINDOW * s:.0f}"
            )
    for number, lines in wrong.items():
        check(number, not lines, f"in {s:.1f} s: " + "; ".join(lines))


def tick_gaps(load: Load) -> None:
    """C5b: the gaps between window 0's status ticks (its "status" requests, the tick's one request)."""
    mark, starts, last = load.log_lines(0)[1], [], None
    end = time.monotonic() + TICK_WATCH_SECONDS
    while time.monotonic() < end:
        lines, mark = load.log_lines(0, mark)
        now = time.monotonic()
        if "status" in lines:
            if last is None or now - last > TICK_BURST_GAP:
                starts.append(now)
            last = now
        time.sleep(0.02)
    gaps = [b - a for a, b in itertools.pairwise(starts)][:TICK_GAPS]
    measured(
        f"status ticks {len(starts)} in {TICK_WATCH_SECONDS:g} s, largest gap "
        f"{max(gaps) if gaps else None}"
    )
    check(
        "C5b",
        len(gaps) >= TICK_GAPS and max(gaps) <= TICK_GAP_MAX,
        f"{len(gaps)} gaps (want {TICK_GAPS}), largest {max(gaps) if gaps else None} s (want <= {TICK_GAP_MAX:g})",
    )


def agent_seen(load: Load) -> None:
    """C2b."""
    window = load.shown()
    space = load.view(window).call(3, "workspace_get")
    pane = space["groups"][space["active"]]["focus"]

    def strip_drawn() -> bool:
        box = (load.landmark("agent-strip", 0, window) or {}).get("box")
        return bool(box) and box != [0, 0, 0, 0]

    if strip_drawn():
        raise Fail(f"window {window} shows an agent strip before any agent started")
    log = load.work / "fake.log"
    argv = [
        PYTHON,
        str(FAKE_AGENT),
        "--scenario",
        str(SLOW_SCENARIO),
        "--log",
        str(log),
    ]
    load.owner.call(
        4, "agent_start", tab_id=pane, argv=argv, cwd=str(load.work / "home"), name="pi"
    )
    seen = within(strip_drawn, AGENT_SEEN_SECONDS + 4)
    measured(f"agent strip seen after {seen} s")
    check(
        "C2b",
        seen is not None and seen <= AGENT_SEEN_SECONDS,
        f"window {window} agent-strip {load.landmark('agent-strip', 0, window)!r} {seen} s after agent_start, want it drawn "
        f"within {AGENT_SEEN_SECONDS:g} s",
    )


def exit_seen(load: Load) -> None:
    """C3b."""
    # The second tab of window 1: never the first tab or the shown one, which W9 and W10 switch between.
    pane = next(p for p in load.layout[1][1:-1] if p not in load.busy)
    load.tmux("kill-session", "-t", load.session[pane])
    seen = within(lambda: pane not in load.pane_ids(), EXIT_SEEN_SECONDS + 3)
    measured(f"exited pane gone from list_tabs after {seen} s")
    check(
        "C3b",
        seen is not None and seen <= EXIT_SEEN_SECONDS,
        f"the exited pane left list_tabs after {seen} s, want <= {EXIT_SEEN_SECONDS:g}",
    )


def switches(load: Load) -> None:
    """W9 and W10."""
    window = load.shown()
    alive = set(load.pane_ids())
    first = next(p for p in load.layout[window][:-1] if p in alive)
    busy = next(
        p
        for p in reversed(load.layout[window][1:-1])
        if p not in load.busy and p in alive and p != first
    )
    load.tmux(
        "send-keys",
        "-t",
        load.session[busy],
        "while :; do date +%N; sleep 0.02; done",
        "Enter",
    )
    # The waits differ by a tenth of a second per switch, so the switches land at every phase of the window's
    # once-a-second status tick: a window that learns of a switch only from that tick is late on most of them.
    times = []
    for k in range(SWITCHES):
        load.activate(first, window)
        time.sleep(1.0 + 0.1 * k)
        mark = load.log_lines(window)[1]
        load.activate(busy, window)
        times.append(
            within(lambda mark=mark: "snapshot" in load.log_lines(window, mark)[0], 2.0)
        )
    measured(
        f"first snapshot after each switch to the busy tab: {[None if t is None else round(t, 3) for t in times]}"
    )
    check(
        "W9",
        all(t is not None and t <= SWITCH_DRAWN_SECONDS for t in times),
        f"first snapshot after {times}, want each <= {SWITCH_DRAWN_SECONDS:g} s",
    )
    # The same spread for the hiding: the busy tab is shown for a different time before each of the hides.
    counts = []
    for shown in HIDDEN_AFTER:
        load.activate(busy, window)
        time.sleep(shown)
        load.activate(first, window)
        hidden = time.monotonic()
        time.sleep(HIDDEN_FROM)
        mark = load.log_lines(window)[1]
        time.sleep(max(0.0, hidden + HIDDEN_TO - time.monotonic()))
        # Only the busy tab's own snapshots: every other hidden pane keeps its refresh every 2 s (the side tabs' unread
        # mark), and a tmux status line redrawing all clients at once must not count here.
        entries = load.log_entries(window, mark)[0]
        counts.append(sum(1 for op, tab in entries if op == "snapshot" and tab == busy))
    measured(
        f"snapshot lines of the busy tab {HIDDEN_FROM:g}..{HIDDEN_TO:g} s after hiding it, shown for {HIDDEN_AFTER} s: "
        f"{counts}"
    )
    check(
        "W10",
        all(n <= HIDDEN_MAX for n in counts),
        f"{counts} snapshot lines of the busy tab, want each <= {HIDDEN_MAX}",
    )


def quiet_pane(app: Path) -> None:
    """W11: one window, its one pane at a bash prompt with no tmux, so the window's change wait for it is a long one."""
    load = Load(app, 0)
    try:
        load.display(1600, 1100)
        load.open_window(0, 1600, 1000)
        load.connect()
        pane = load.first_panes[0]
        until(lambda: load.cwd(pane).endswith("/rig"), "a shell starts", 30)

        def drawn_after(word: str) -> float | None:
            """Types `echo <word>` into the pane; seconds until the window asks for its snapshot."""
            mark = load.log_lines(0)[1]
            load.owner.call(3, "input", tab_id=pane, data=b64(f"echo {word}\r"))
            return within(
                lambda: ("snapshot", pane) in load.log_entries(0, mark)[0],
                QUIET_DRAWN_SECONDS + 3,
            )

        # In editor mode the prompt prints only its marks, so the shell is known ready once a first command's output
        # shows; that command is not timed.
        load.owner.call(3, "input", tab_id=pane, data=b64("echo 4710\r"))
        if (
            within(
                lambda: any(
                    # A read may mask a word's last character, so the line is matched without it.
                    len(line.strip()) == 4 and line.strip().startswith("471")
                    for line in snapshot_text(load.owner, pane)
                ),
                20,
                step=0.1,
            )
            is None
        ):
            raise Fail(
                f"no output of echo 4710 in 20 s: {[line for line in snapshot_text(load.owner, pane) if line.strip()]!r}"
            )
        time.sleep(2)
        before = drawn_after("4711")
        if before is None or before > QUIET_DRAWN_SECONDS:
            raise Fail(
                f"the window drew output after {before} s before the quiet wait, so W11 cannot tell"
            )
        time.sleep(QUIET_SECONDS)
        after = drawn_after("4712")
        lost = (load.work / "window0.err").read_text(errors="replace")
        measured(
            f"snapshot after output {before} s, then after {QUIET_SECONDS:g} s quiet {after} s"
        )
        check(
            "W11",
            after is not None and after <= QUIET_DRAWN_SECONDS,
            f"after {QUIET_SECONDS:g} s at a prompt the window asked for the pane's snapshot {after} s after output, "
            f"want <= {QUIET_DRAWN_SECONDS:g} (window stderr tail: {lost[-200:]!r})",
        )
    finally:
        load.close()


def load_runs(app: Path) -> None:
    """The K=0 and K=8 runs and the checks made on them."""
    idle_checks = ("C2a", "C2b", "C3a", "C3b", "W9", "W10", "C5a", "C5b", "A1", "A2")
    for busy, number, limit, target in (
        (0, "A2", IDLE_CPU_MAX, IDLE_CPU_TARGET),
        (BUSY, "A3", BUSY_CPU_MAX, BUSY_CPU_TARGET),
    ):
        first_only = idle_checks[:-1] if busy == 0 else ()
        if not wanted(number, *first_only):
            continue
        servers = []
        runs = RUNS if wanted(number) else 1
        for run_index in range(runs):
            if not quiet():
                fail_all(
                    [number, *first_only] if run_index == 0 else [number],
                    f"machine not quiet (1-minute load {os.getloadavg()[0]:.1f}, want < {QUIET_LOAD:g})",
                )
                break
            load = Load(app, busy)
            try:
                load.start()
                result = load.measure()
                servers.append(result["rates"]["server"])
                measured(
                    f"K={busy} run {run_index + 1}: ticks/s "
                    + ", ".join(f"{k} {v:.0f}" for k, v in result["rates"].items())
                    + f"; load {result['load'][0]} to "
                    f"{result['load'][1]}; requests a window {[sum(c.values()) for c in result['requests']]}"
                )
                if run_index == 0 and busy == 0:
                    measured(f"K=0 requests by op: {json.dumps(result['requests'])}")
                    idle_counts(result)
                    for step in (tick_gaps, agent_seen, exit_seen, switches):
                        try:
                            step(load)
                        except (
                            Fail,
                            OSError,
                            subprocess.CalledProcessError,
                            StopIteration,
                        ) as error:
                            names = {
                                tick_gaps: ("C5b",),
                                agent_seen: ("C2b",),
                                exit_seen: ("C3b",),
                                switches: ("W9", "W10"),
                            }[step]
                            fail_all(names, f"stopped: {error}")
            except (Fail, OSError, subprocess.CalledProcessError) as error:
                fail_all(
                    [number, *first_only] if run_index == 0 else [number],
                    f"stopped: {error}",
                )
                break
            finally:
                load.close()
        if len(servers) == runs and wanted(number):
            median = statistics.median(servers)
            measured(
                f"K={busy} server ticks/s {[round(v) for v in servers]}, median {median:.0f} "
                f"(limit {limit:g}, design target {target:g}: {'met' if median <= target else 'not met'})"
            )
            check(
                number,
                median <= limit,
                f"server median {median:.0f} ticks/s at K={busy}, want <= {limit:g}",
            )


# ---------------------------------------------------------------- main


def main() -> int:
    if unknown := [number for number in (arg("--only") or "").split(",") if number and number not in NAMES]:
        print(f"no such check: {', '.join(unknown)}; the checks are {', '.join(NAMES)}", file=sys.stderr)
        return 2
    if FAULT and FAULT not in FAULTS:
        print(f"unknown fault {FAULT!r}; known: {', '.join(FAULTS)}", file=sys.stderr)
        return 2
    if os.environ.get("BOLTTY_GATE_LOCK_HELD") != "1":
        env = dict(os.environ, BOLTTY_GATE_LOCK_HELD="1")
        os.execvpe(
            "flock",
            ["flock", GATE_LOCK, sys.executable, str(Path(__file__).resolve()), *ARGS],
            env,
        )
    for number in (signal.SIGTERM, signal.SIGHUP):
        signal.signal(number, lambda received, _frame: sys.exit(128 + received))
    if not APP.exists():
        print(
            f"FAIL no window binary at {APP} (scripts/build-programs.sh --faults --release)"
        )
        return 1
    pinned = Path(tempfile.mkdtemp(prefix="cpu-pin-", dir=TMP))
    try:
        (app,) = pin_binaries([APP], pinned)
        parts: list[tuple[tuple[str, ...], Callable[[Path], None]]] = [
            (("C1a", "C1b"), headless_reads),
            (("C1c", "C1d"), headless_answers),
            (("M1", "M2"), headless_masking),
            (("M3",), headless_mask_count),
            (("W11",), quiet_pane),
        ]
        for numbers, part in parts:
            if wanted(*numbers):
                try:
                    part(app)
                except (
                    Fail,
                    OSError,
                    KeyError,
                    ValueError,
                    subprocess.CalledProcessError,
                ) as error:
                    fail_all(numbers, f"stopped: {error!r}")
        load_runs(app)
    finally:
        shutil.rmtree(pinned, ignore_errors=True)
    for number in chosen():
        check(number, False, "not run")
    passed = all(results.get(n) for n in chosen())
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
