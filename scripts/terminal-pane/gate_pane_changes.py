#!/usr/bin/env python3
"""Gate for per-pane change notices: output in one pane must not wake every other pane of the window.

Usage: gate_pane_changes.py [--app PATH] [--fault session-wide-notice|hidden-panes-fetch|pane-wait-session-wide]
                            [--keep]

The session server answers the owner op window_changes with an optional tab_id: with it, the wait ends only when
that tab's own terminal generation moves (or the tab is gone), and the v3 hello says "pane_changes": true. The
window's pane threads use that form when the server offers it, so an idle pane makes no snapshot request while
another pane prints. Without it every pane fetched a snapshot on every change anywhere, and the server's cost grew
with the number of panes squared. A pane on a tab that is not the active tab fetches its screen at most once every
2 s while it changes (enough for the tab's unread mark), and at once when its tab becomes active; panes on the active
tab fetch every change.

The window: boltty (--app, else $BOLTTY_BIN, else target/release/boltty, built with the
control-faults feature), copied first into a folder of its own under the repository's tmp/ so a build of target/
during the run cannot change what is tested. It runs in the side tabs harness (side_window.SideWindow: private Xvfb,
scratch HOME and XDG folders, bash in ~/HIH) at scale 1, 1200 x 800, side tabs without grouping (tab_groups none, so every tab has its row), the
tools panel off, Editor input,
cursor blink, animations and the startup animation off, with BOLTTY_REQUEST_LOG (one operation name per request
line, request_log.rs). The gate takes the window-gate lock, <tmp>/boltty-gate.lock (BOLTTY_GATE_LOCK, else in
BOLTTY_GATE_TMP or TMPDIR), unless BOLTTY_GATE_LOCK_HELD=1 says the caller holds it.

Scenario: 12 tabs of one pane each (the first, then 11 opened with Ctrl+Shift+T), every shell at its prompt in
~/HIH. The last tab (the visible one) runs `while :; do date +%N; sleep 0.02; done`; after 1 s of it the gate
measures for MEASURE_SECONDS (10 s): the request log's new "snapshot" lines (S), the busy tab's terminal generation
before and after (owner snapshot op; dG = after - before), and the session server's CPU time (utime + stime of
/proc/<server pid>/stat, in clock ticks of 1/100 s). Then the gate makes the first tab active (owner workspace_set,
active 0), so the busy tab is hidden, watches the busy tab's side-tab-row landmark for its unread mark for up to 3 s,
waits until 1 s after the switch and counts the "snapshot" lines of the next MEASURE_SECONDS (S_hidden). Last it makes
the busy tab active again and times the "snapshot" lines that follow (the log is polled every 10 ms).

The request log holds operation names only, so the busy pane's share of S is bounded, not counted: a pane thread
fetches a snapshot only when its wait returns a revision different from the last one it saw, so the busy pane makes
at most dG + 1 snapshot requests in the window (its generations are distinct and rising). Hence the idle panes made
at least S - (dG + 1); with the fix they make none (their generation never moves), so S - (dG + 1) is at most their
allowance. dG is one per output chunk the server reads (terminal.rs feed_masked), about one per printed line.

Expected results, fixed before the run:
  W1 idle-panes      S - (dG + 1) <= 22 (11 idle panes x 2: a couple per pane for start-up or focus). Before the fix
                     each line woke all 12 pane threads and each fetched a snapshot, so S is about 12 x dG and the
                     estimate about 11 x 400 = 4400 for the roughly 400 lines of 10 s.
  W2 busy-pane       the busy pane still updates live: dG >= 50, S - 22 >= 50 (at least 50 snapshot requests left
                     for the busy pane even if the idle panes used their whole allowance), and two screenshots of the
                     pane 0.5 s apart after the 10 s differ in at least 1 pixel (a new number drawn).
  W3 server-cpu      the server's CPU time over the 10 s is at most W3_LIMIT_TICKS, 900 ticks (9 s of one core in
                     10 s). A ceiling against gross regressions, not a proof of the fix: see W3_LIMIT_TICKS below.
  W4 hello           the server's v3 hello result has "pane_changes": true.
  W5 hidden-busy     with the busy tab hidden, S_hidden <= 7 in the 10 s: the hidden busy pane at most once every
                     2 s (5) plus 2 of slack, the idle panes none. Shown, the same pane makes about 450.
  W6 hidden-unread   within 3 s of the switch away, the busy tab's side-tab-row has "unread": true.
  W7 shown-again     after the busy tab is made active again: at least 1 "snapshot" line within 300 ms of the
                     workspace_set reply, at least 10 within 1 s (live again, about 45 a second), and two screenshots
                     of the pane 0.5 s apart, taken after that second, differ in at least 1 pixel (a new number).

A second window (same settings) checks the server side of the same fix: a pane's wait for its own tab sleeps on that
tab's signal inside the server, so output in one tab does not wake the server threads of the other waiting panes. 30
tabs of one pane each, every shell at its prompt; the last tab runs
`while :; do printf "%s\n" "$RANDOM$RANDOM$RANDOM"; done` and the first tab is made active (owner workspace_set), so
the busy tab is hidden and its own snapshot fetches are throttled. 3 s later the gate measures for MEASURE_SECONDS
(10 s) the CPU time (utime + stime of /proc/<server pid>/task/<tid>/stat, ticks of 1/100 s) of each server thread
named agent-client (one per connection, where the waits run), and the busy tab's terminal generation (dG).

  W8 waiting-panes-cpu  dG >= 50000 (the busy tab really printed), and the agent-client threads' CPU time, leaving out
                     the 2 busiest threads, is at most 400 ticks in the 10 s. The 2 busiest wake on every change of the
                     busy tab in either build (the busy pane's own wait and the window's session-wide one). Measured
                     before this limit was set: fixed 44 ticks for the rest (1302 for all 123 threads), fault 4425
                     (5653 for all), about 150 for each idle pane's thread; see W8_LIMIT_TICKS.

Planted faults (a boltty built with control-faults, BOLTTY_CONTROL_FAULT), each must make the run FAIL:
  session-wide-notice  puts the window's pane threads back on the session-wide form; W1 must FAIL. W3 is not covered
                       by any fault: the idle panes' extra requests cost the server little CPU, see W3_LIMIT_TICKS.
  hidden-panes-fetch   hidden panes fetch every change, as if shown; W5 must FAIL.
  pane-wait-session-wide  planted in the session server the window starts: a pane's wait for its own tab sleeps on
                       the session-wide change signal again, so every write wakes every waiting pane's server thread;
                       W8 must FAIL.

Prints one "PASS Wn name" or "FAIL Wn name: why" line per check, a "measured" line with the raw numbers, then PASS
(exit 0) or FAIL (exit 1).
"""

from __future__ import annotations

import os
import shutil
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
sys.path.insert(0, str(HERE.parent / "window-chrome"))
sys.path.insert(0, str(HERE.parent))
from boltty_gate_app import pin_binaries
from chrome_harness import Fail, until
from pane_api import to_shell
from side_window import SideWindow

ARGS = sys.argv[1:]


def own_view(win: SideWindow) -> None:
    """Makes the window's owner connection speak for the window: a hello naming the client id the window gave the
    server (its record's session-client line). Since window groups, a workspace_set from a connection that names no
    window moves only the shared view, not what this window shows, and workspace_get answers with that view."""
    if getattr(win, "_named_conn", None) is win.owner:
        return
    client = until(lambda: (win.landmark_lines("session-client").get(0) or {}).get("client"),
                   "the window's session-client line", 5)
    win.owner.call(3, "hello", client=client)
    win._named_conn = win.owner  # type: ignore[attr-defined]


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
FAULTS = {"session-wide-notice", "hidden-panes-fetch", "pane-wait-session-wide"}

TABS = 12
IDLE_PANES = TABS - 1
IDLE_ALLOWANCE = IDLE_PANES * 2
BUSY_MIN = 50
SETTLE_SECONDS = 3.0
WARM_SECONDS = 1.0
MEASURE_SECONDS = 10.0
HIDDEN_MAX = 7
UNREAD_SECONDS = 3.0
FIRST_FETCH_SECONDS = 0.3
LIVE_SECONDS, LIVE_MIN = 1.0, 10
BUSY_COMMAND = b"while :; do date +%N; sleep 0.02; done\r"
# The server's CPU time in 10 s, in ticks of 1/100 s. Measured with this scenario on the build machine (2026-11-30),
# one run each: with the planted fault (the window as it was before the fix) 699 and 723 ticks; with the fix 689 and
# 674; 12 idle tabs and no busy one 14; one tab alone running the busy loop 633. Nearly all of the cost is the busy
# pane's own snapshots (about 14 ms of server CPU for each of its ~45 a second); the idle panes' 5000 extra requests
# return "unchanged" and cost about 50 ticks, inside the runs' spread. So no limit separates the two builds; this one
# is the fixed cost plus 30 % for a slower or busier machine, and catches only a gross regression.
W3_LIMIT_TICKS = 900
# The second window, for W8: many waiting panes and one hidden tab printing as fast as bash can.
W8_TABS = 30
W8_BUSY_COMMAND = b'while :; do printf "%s\\n" "$RANDOM$RANDOM$RANDOM"; done\r'
W8_BUSY_MIN = 50_000
# Measured with this scenario on the build machine (2026-11-30, 20 threads), in ticks of 1/100 s over the 10 s, the
# agent-client threads (123 of them in each run) summed:
#   fixed:  1317 and 1302 (in the second run the two busiest 959 and 299, all the others 44), busy generations
#           1045208 and 925397;
#   fault:  5385 and 5653 (in the second run the two busiest 953 and 275, all the others 4425, about 150 for each idle
#           pane's thread),
#           busy generations 280706 and 325983 (the woken threads slow the server's reading of the busy tab).
# The two busiest threads wake on every change of the busy tab in both builds (the busy pane's own wait and the
# window's session-wide one), so they are left out; what is left is the waiting panes' cost. 400 ticks is nine
# times the fixed 44 and a tenth of the fault's 4425.
W8_EXCLUDED_THREADS = 2
W8_LIMIT_TICKS = 400
FIXED_FOLDER = "/usr/bin:/bin"

NAMES = {
    "W1": "idle-panes",
    "W2": "busy-pane",
    "W3": "server-cpu",
    "W4": "hello",
    "W5": "hidden-busy",
    "W6": "hidden-unread",
    "W7": "shown-again",
    "W8": "waiting-panes-cpu",
}
FIRST_WINDOW = ("W1", "W2", "W3", "W4", "W5", "W6", "W7")
SECOND_WINDOW = ("W8",)
results: dict[str, bool] = {}


def check(number: str, passed: bool, why: str = "") -> None:
    """Records and prints one check's result."""
    results[number] = passed
    print(
        f"PASS {number} {NAMES[number]}"
        if passed
        else f"FAIL {number} {NAMES[number]}: {why}",
        flush=True,
    )


def config_writer(folder: Path) -> Path:
    """The window's settings: one pane per new window, nothing on screen that moves by itself."""
    folder.mkdir(parents=True, exist_ok=True)
    path = folder / "config.xml"
    path.write_text(
        '<?xml version="1.0"?>\n<boltty version="1">\n'
        "  <new_window_panes>1</new_window_panes>\n"
        "  <restore_layout>false</restore_layout>\n"
        "  <tab_style>vertical</tab_style>\n"
        "  <tab_groups>none</tab_groups>\n"
        "  <tools_panel>off</tools_panel>\n"
        "  <command_input>editor</command_input>\n"
        "  <cursor_blink>off</cursor_blink>\n"
        "  <animations>false</animations>\n"
        "</boltty>\n",
        encoding="utf-8",
    )
    return path


def cpu_ticks(pid: int) -> int:
    """utime + stime of process `pid`, all its threads, in clock ticks."""
    stat = Path(f"/proc/{pid}/stat").read_text(encoding="ascii")
    # The command name may hold spaces and parentheses; the fields after its last ")" start at field 3 (state).
    fields = stat[stat.rindex(")") + 2 :].split()
    return int(fields[11]) + int(fields[12])


def thread_ticks(pid: int, name: str) -> dict[str, int]:
    """utime + stime of each thread of process `pid` whose name (comm) is `name`, in clock ticks, by thread id."""
    ticks: dict[str, int] = {}
    for task in Path(f"/proc/{pid}/task").iterdir():
        try:
            comm = (task / "comm").read_text(encoding="utf-8").strip()
            stat = (task / "stat").read_text(encoding="ascii")
        except OSError:
            continue  # the thread ended between the listing and the read
        if comm == name:
            fields = stat[stat.rindex(")") + 2 :].split()
            ticks[task.name] = int(fields[11]) + int(fields[12])
    return ticks


def snapshot_lines(log: Path) -> int:
    """How many "snapshot" requests the window has noted so far."""
    try:
        return sum(
            1
            for line in log.read_text(encoding="utf-8").splitlines()
            # A line is the operation, then the tab id when the request names one.
            if line.split()[:1] == ["snapshot"]
        )
    except OSError:
        return 0


def generation(win: SideWindow, pane: str) -> int:
    """The pane's terminal generation, from the server's owner snapshot."""
    return int(win.owner.call(3, "snapshot", tab_id=pane)["generation"])


def pane_pixels(win: SideWindow, label: str) -> Any:
    """The visible pane's pixels (the pane landmark's box) in a screenshot."""
    box = win.landmark_box("pane", 0)
    if not box or box[2] <= 0 or box[3] <= 0:
        raise Fail("no pane landmark on screen")
    x, y, w, h = (round(v) for v in box)
    return win.shot(label)[y : y + h, x : x + w]


def activate(win: SideWindow, index: int) -> None:
    """Makes tab `index` the active tab through the owner API, for this window's own view."""
    own_view(win)
    space = win.workspace()
    win.owner.call(
        3,
        "workspace_set",
        revision=space["revision"],
        groups=space["groups"],
        active=index,
    )


def pixels_change(win: SideWindow, label: str) -> int:
    """Pixels of the visible pane that differ between two screenshots 0.5 s apart; -1 when the pane moved."""
    before = pane_pixels(win, f"{label}-a")
    time.sleep(0.5)
    after = pane_pixels(win, f"{label}-b")
    if before.shape != after.shape:
        return -1
    return int((before != after).any(axis=2).sum())


def scenario(win: SideWindow, log: Path) -> None:
    """Runs the 12-tab scenario and makes the seven checks."""
    hello = win.owner.call(3, "hello")
    check("W4", hello.get("pane_changes") is True, f"hello result {hello}")
    first = win.pane_of(0)
    until(lambda: win.cwd(first).endswith("/HIH"), "the first shell starts", 20)
    while len(win.workspace()["groups"]) < TABS:
        win.new_tab()
    panes = win.panes()
    if len(panes) != TABS:
        raise Fail(f"{len(panes)} panes open, want {TABS}")
    time.sleep(SETTLE_SECONDS)
    busy = win.pane_of(TABS - 1)
    to_shell(win, busy, BUSY_COMMAND)
    time.sleep(WARM_SECONDS)
    server = int(win.server)
    s0, g0, c0 = snapshot_lines(log), generation(win, busy), cpu_ticks(server)
    time.sleep(MEASURE_SECONDS)
    s1, g1, c1 = snapshot_lines(log), generation(win, busy), cpu_ticks(server)
    changed = pixels_change(win, "busy")
    snaps, d_gen, ticks = s1 - s0, g1 - g0, c1 - c0
    idle = snaps - (d_gen + 1)
    print(
        f"measured: snapshot requests {snaps}, busy generations {d_gen}, idle estimate {idle}, "
        f"server cpu {ticks} ticks in {MEASURE_SECONDS:g} s, pane pixels changed {changed}",
        flush=True,
    )
    check(
        "W1",
        idle <= IDLE_ALLOWANCE,
        f"snapshot requests {snaps} - (busy generations {d_gen} + 1) = {idle}, want <= {IDLE_ALLOWANCE}",
    )
    check(
        "W2",
        d_gen >= BUSY_MIN and snaps - IDLE_ALLOWANCE >= BUSY_MIN and changed > 0,
        f"busy generations {d_gen} (want >= {BUSY_MIN}); snapshot requests {snaps} - {IDLE_ALLOWANCE} "
        f"(want >= {BUSY_MIN}); pane pixels changed in 0.5 s {changed} (want > 0)",
    )
    check(
        "W3",
        ticks <= W3_LIMIT_TICKS,
        f"server cpu {ticks} ticks in {MEASURE_SECONDS:g} s, want <= {W3_LIMIT_TICKS}",
    )
    hidden(win, log, busy)


def hidden(win: SideWindow, log: Path, busy: str) -> None:
    """W5 to W7: the busy tab hidden behind the first tab, then shown again."""
    last = TABS - 1
    activate(win, 0)
    switched = time.monotonic()
    unread = until_true(
        lambda: win.rows_by_tab().get(last, {}).get("unread") is True, UNREAD_SECONDS
    )
    seen = win.rows_by_tab().get(last, {}).get("unread")
    check(
        "W6",
        unread,
        f"busy tab's unread {seen!r} {UNREAD_SECONDS:g} s after the switch, want True",
    )
    time.sleep(max(0.0, switched + WARM_SECONDS - time.monotonic()))
    h0 = snapshot_lines(log)
    time.sleep(MEASURE_SECONDS)
    hidden_snaps = snapshot_lines(log) - h0
    activate(win, last)
    shown = time.monotonic()
    first = None
    while time.monotonic() - shown < LIVE_SECONDS:
        if first is None and snapshot_lines(log) > h0 + hidden_snaps:
            first = time.monotonic() - shown
        time.sleep(0.01)
    live = snapshot_lines(log) - (h0 + hidden_snaps)
    changed = pixels_change(win, "shown")
    print(
        f"measured: hidden snapshot requests {hidden_snaps} in {MEASURE_SECONDS:g} s; after showing it, first "
        f"snapshot after {first if first is None else round(first, 3)} s, {live} in {LIVE_SECONDS:g} s, "
        f"pane pixels changed {changed}",
        flush=True,
    )
    check(
        "W5",
        hidden_snaps <= HIDDEN_MAX,
        f"{hidden_snaps} snapshot requests in {MEASURE_SECONDS:g} s with the busy tab hidden, want <= {HIDDEN_MAX}",
    )
    check(
        "W7",
        first is not None
        and first <= FIRST_FETCH_SECONDS
        and live >= LIVE_MIN
        and changed > 0,
        f"first snapshot after {first} s (want <= {FIRST_FETCH_SECONDS:g}); {live} in {LIVE_SECONDS:g} s "
        f"(want >= {LIVE_MIN}); pane pixels changed in 0.5 s {changed} (want > 0)",
    )


def crowd(win: SideWindow, log: Path) -> None:
    """Runs the 30-tab scenario and makes check W8."""
    del log  # W8 reads the server's threads, not the request log
    first = win.pane_of(0)
    until(lambda: win.cwd(first).endswith("/HIH"), "the first shell starts", 20)
    while len(win.workspace()["groups"]) < W8_TABS:
        win.new_tab()
    panes = win.panes()
    if len(panes) != W8_TABS:
        raise Fail(f"{len(panes)} panes open, want {W8_TABS}")
    time.sleep(SETTLE_SECONDS)
    busy = win.pane_of(W8_TABS - 1)
    to_shell(win, busy, W8_BUSY_COMMAND)
    activate(win, 0)
    time.sleep(SETTLE_SECONDS)
    server = int(win.server)
    a0, c0, g0 = (
        thread_ticks(server, "agent-client"),
        cpu_ticks(server),
        generation(win, busy),
    )
    time.sleep(MEASURE_SECONDS)
    a1, c1, g1 = (
        thread_ticks(server, "agent-client"),
        cpu_ticks(server),
        generation(win, busy),
    )
    # A thread that started during the 10 s counts from 0; one that ended is gone from both sides.
    per_thread = sorted((a1[tid] - a0.get(tid, 0) for tid in a1), reverse=True)
    clients, ticks, d_gen = sum(per_thread), c1 - c0, g1 - g0
    rest = sum(per_thread[W8_EXCLUDED_THREADS:])
    print(
        f"measured: {W8_TABS} tabs, busy generations {d_gen}, {len(per_thread)} agent-client threads "
        f"{clients} ticks (busiest {per_thread[:4]}, all but the {W8_EXCLUDED_THREADS} busiest {rest}), "
        f"server {ticks} ticks in {MEASURE_SECONDS:g} s",
        flush=True,
    )
    check(
        "W8",
        d_gen >= W8_BUSY_MIN and rest <= W8_LIMIT_TICKS,
        f"agent-client threads but the {W8_EXCLUDED_THREADS} busiest {rest} ticks in {MEASURE_SECONDS:g} s "
        f"(want <= {W8_LIMIT_TICKS}); busy generations {d_gen} (want >= {W8_BUSY_MIN})",
    )


def until_true(test: Callable[[], bool], seconds: float) -> bool:
    """True once `test()` is, polling every 50 ms for at most `seconds`."""
    end = time.monotonic() + seconds
    while True:
        if test():
            return True
        if time.monotonic() > end:
            return False
        time.sleep(0.05)


def with_window(
    app: Path, step: Callable[[SideWindow, Path], None], numbers: tuple[str, ...]
) -> None:
    """Starts the window, runs `step` (checks `numbers`), and closes the window and its server however it ends."""
    work = Path(tempfile.mkdtemp(prefix="boltty-pane-changes-"))
    log = work / "requests.log"
    try:
        win = SideWindow(
            work,
            app,
            {},
            fault=FAULT,
            extra_env={
                "SHELL": "/bin/bash",
                "PATH": FIXED_FOLDER,
                "BOLTTY_REQUEST_LOG": str(log),
            },
            keep=KEEP,
            config_file=config_writer,
        )
        try:
            until(lambda: win.screen("main-window"), "the window draws", 20)
            step(win, log)
        finally:
            win.close()
    except (Fail, KeyError, IndexError, TypeError, ValueError, OSError) as error:
        for number in numbers:
            if number not in results:
                check(number, False, f"stopped: {error!r}")
    finally:
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)


def main() -> int:
    """Takes the gate lock, pins the binary, runs the scenario and prints the verdict."""
    if FAULT and FAULT not in FAULTS:
        print(
            f"unknown fault {FAULT!r}; known: {', '.join(sorted(FAULTS))}",
            file=sys.stderr,
        )
        return 2
    if os.environ.get("BOLTTY_GATE_LOCK_HELD") != "1":
        env = dict(os.environ, BOLTTY_GATE_LOCK_HELD="1")
        os.execvpe(
            "flock",
            ["flock", GATE_LOCK, sys.executable, str(Path(__file__).resolve()), *ARGS],
            env,
        )
    if not APP.exists():
        print(
            f"FAIL no window binary at {APP} (scripts/build-programs.sh --faults --release)"
        )
        return 1
    pinned = Path(tempfile.mkdtemp(prefix="pane-changes-", dir=TMP))
    try:
        (app,) = pin_binaries([APP], pinned)
        with_window(app, scenario, FIRST_WINDOW)
        with_window(app, crowd, SECOND_WINDOW)
    finally:
        shutil.rmtree(pinned, ignore_errors=True)
    passed = all(results.get(n) for n in NAMES)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
