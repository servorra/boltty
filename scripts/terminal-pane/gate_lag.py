#!/usr/bin/env python3
"""Gate: a window with many panes costs a typed key what a window with two does, and idles without drawing.

Usage: gate_lag.py [--app PATH] [--only L1,L2,L3,L4,L5a,L5b] [--fault NAME] [--keep]

Windows: boltty (--app, else $BOLTTY_BIN, else target/release/boltty, built with control-faults) in the side tabs
harness (side_window.py: a private Xvfb, socket and session server), config {tab_style vertical, tools_panel off}.
"41 panes" is 40 tabs, the last one split right with Ctrl+Shift+D. The window runs with BOLTTY_REQUEST_LOG, so it
writes one line per request it sends to its server ("<operation> <pane id>"), and with BOLTTY_FRAME_TRACE: a `frame`
line per frame presented, a `draw,<end us>,<draw us>,<layout nodes>` line per frame drawn. "Busy" tabs run `while :; do printf 'busy %d\n' $((i+=1)); sleep 0.005; done` and are not shown. A key's frames
are the draw lines that end within 200 ms after the gate sends it (the trace's clock line maps wall clock to the
trace's time).

Expected results, fixed before the run:
  L3 idle-quiet   41 panes, the window's own window group. The window is unfocused (X focus None) and the pointer is
                  off it, so no caret blinks and nothing is hovered. After it settles (3 s without a drawn frame, at
                  most 30 s of waiting), for 10 s: 0 frames drawn, and 0 `workspace_get` and 0 `windows_list`
                  requests in the window's request log.
  L4 busy-hidden  41 panes, tabs 1 to 8 busy (hidden; the last tab is shown), the window unfocused, the pointer off
                  it. After it settles as in L3, for 10 s: 0 frames drawn.
  L1 key-nodes    The L4 window focused, 40 letters typed into the shown pane's input bar, 150 ms apart; then a window
                  of 2 panes (one tab split right, nothing busy), the same 40 keys. The median layout nodes over the
                  41-pane window's key frames is at most 1.25 x the 2-pane window's (2.5: about 1,593 against 354).
  L2 key-draw     The same frames: the median draw time of the 41-pane window's key frames is at most 2 x the 2-pane
                  window's (2.5: about 9.9 against 2.4 ms).
  L5a cache-gates The side-tab gates gate_hierarchy_side, gate_projects, gate_side_drag, gate_split_focus,
                  gate_tab_names and gate_tab_switch (scripts/side-tabs, run here one after another with --app and
                  --fault passed on) with BOLTTY_CACHE_CHECK=1 in their environment, so their windows build the cached
                  side tabs fresh every frame as well and record a `stale-cache` line on any difference: each exits 0,
                  and their windows recorded 0 stale-cache lines (BOLTTY_GATE_STALE_LOG, boltty_gate_app.closed).
                  gate_side_tabs is left out: it runs gate-controls under the gate lock this run already holds.
  L5b cache-true  A window with BOLTTY_CACHE_CHECK=1, config {tab_style vertical, tab_groups project, tools_panel off},
                  git repositories ~/HIH/alpha and ~/HIH/beta, four tabs (tabs 0 and 1 in alpha, 2 and 3 in beta), each
                  shown once with Ctrl+1 to Ctrl+4 so that tab 3 is shown and none needs the user. In turn, each
                  within 2 s: (fold) alpha opened if it starts folded (projects other than the shown tab's do), then a
                  click on its header: folded true; a second click: folded false and tab 1's row drawn; (title)
                  tab_rename of tab 1 to "renamed-l5": its side-tab-row text is "renamed-l5"; (unread) tab 0 shown and
                  left again, then `echo l5-unread` in it: its row's unread is true; (filter) "beta" typed into the
                  Filter tabs field (control 6990): only tabs 2 and 3 draw rows, and after Escape all four again;
                  (state) `sh -c 'sleep 1; exit 3'` in the shown tab 3: within 4 s its row's latest line has state
                  "failed" and state_label "exit 3". Over the whole check the record holds 0 stale-cache lines.

Prints one "PASS Ln name" or "FAIL Ln name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted fault
(BOLTTY_CONTROL_FAULT): status-global-revision, the server's status answers the global workspace revision whatever
the caller's window group (as 2.5), so the window sees an outside change every status tick; it must fail L3.
side-tabs-uncached, the side tabs' rows are built, laid out and painted every frame (as 2.5); it must fail L1 and L2.
running-command-at-shell, a pane whose typed command is still running (its OSC 133 block open) counts as at the
shell whenever the shell itself is its foreground program, between a loop's children, so a busy hidden tab's row
flips between working and quiet (as 2.6.0-dev.7); it must fail L4.
side-cache-key-misses-state, a row's state read from its pane during the draw (a command finishing or failing in
the shown pane) is left out of the side view's cache key; it must fail L5b.
"""

from __future__ import annotations

import base64
import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(REPO / "scripts/side-tabs"))
sys.path.insert(0, str(REPO / "scripts/window-chrome"))
from chrome_harness import Fail, until
from side_window import SideWindow

ARGS = sys.argv[1:]


def arg(name: str, default: str | None = None) -> str | None:
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(arg("--app", os.environ.get("BOLTTY_BIN", str(REPO / "target/release/boltty"))) or "").resolve()
FAULT = arg("--fault")
ONLY = set((arg("--only", "") or "").split(",")) - {""}
KEEP = "--keep" in ARGS
NAMES = {"L1": "key-nodes", "L2": "key-draw", "L3": "idle-quiet", "L4": "busy-hidden", "L5a": "cache-gates",
         "L5b": "cache-true"}
FAULTS = {
    "status-global-revision": {"L3"},
    "running-command-at-shell": {"L4"},
    "side-tabs-uncached": {"L1", "L2"},
    "side-cache-key-misses-state": {"L5b"},
}
CACHE_GATES = ("gate_hierarchy_side.py", "gate_projects.py", "gate_side_drag.py", "gate_split_focus.py",
               "gate_tab_names.py", "gate_tab_switch.py")
FILTER_ID = 6990
CHANGE_SECONDS = 2.0
BUSY_TABS = 8
BUSY = "i=0; while :; do printf 'busy %d\\n' $((i+=1)); sleep 0.005; done\n"
KEYS, KEY_GAP, KEY_WINDOW_US = 40, 0.15, 200_000
NODE_RATIO, DRAW_RATIO = 1.25, 2.0
TABS = 40
QUIET_SECONDS, SETTLE_LIMIT, WATCH_SECONDS = 3.0, 30.0, 10.0
WATCHED_OPS = ("workspace_get", "windows_list")
results: dict[str, bool] = {}


def check(number: str, passed: bool, why: str = "") -> None:
    if number in results:
        return
    results[number] = bool(passed)
    print(f"PASS {number} {NAMES[number]}" if passed else f"FAIL {number} {NAMES[number]}: {why}", flush=True)


def leaves(layout: dict) -> list[str]:
    if "Leaf" in layout:
        return [layout["Leaf"]]
    split = layout["Split"]
    return leaves(split["first"]) + leaves(split["second"])


def panes(win: SideWindow) -> int:
    return sum(len(leaves(group["layout"])) for group in win.workspace()["groups"])


def requests(log: Path) -> list[str]:
    return [line.split()[0] for line in log.read_text(encoding="utf-8").splitlines() if line.strip()] if log.exists() else []


def frames_presented(win: SideWindow) -> int:
    """Frames the window has presented: the frame trace's `frame` lines (one per frame drawn to the screen)."""
    trace = win.work / "frames.csv"
    if not trace.exists():
        return 0
    return sum(1 for line in trace.read_text(encoding="utf-8").splitlines() if line.startswith("frame,"))


def window_with_panes(work: Path, log: Path) -> SideWindow:
    win = SideWindow(
        work,
        APP,
        {"tab_style": "vertical", "tools_panel": "off"},
        fault=FAULT,
        extra_env={"SHELL": "/bin/bash", "PATH": "/usr/bin:/bin", "BOLTTY_REQUEST_LOG": str(log)},
        keep=KEEP,
    )
    until(lambda: win.screen("main-window"), "the window draws", 20)
    for _ in range(TABS - 1):
        win.new_tab()
    win.x("windowfocus", "--sync", win.wid)
    win.key("ctrl+shift+d")
    until(lambda: panes(win) == TABS + 1, f"{TABS + 1} panes", 20)
    return win


def settle(win: SideWindow) -> None:
    """Waits until the window has presented no frame for QUIET_SECONDS (at most SETTLE_LIMIT)."""
    deadline = time.monotonic() + SETTLE_LIMIT
    last, quiet_since = frames_presented(win), time.monotonic()
    while time.monotonic() < deadline and time.monotonic() - quiet_since < QUIET_SECONDS:
        time.sleep(0.2)
        now = frames_presented(win)
        if now != last:
            last, quiet_since = now, time.monotonic()


def key_frames(win: SideWindow, pressed: list[float]) -> list[tuple[int, int | None]]:
    """(draw us, layout nodes or None) of every draw line ending within KEY_WINDOW_US after one of the key presses
    (wall-clock seconds), each draw line once. The trace's `clock,<unix us>,0` line is the wall clock at its zero."""
    zero, draws = None, []
    for line in (win.work / "frames.csv").read_text(encoding="utf-8").splitlines():
        fields = line.split(",")
        if fields[0] == "clock":
            zero = int(fields[1])
        elif fields[0] == "draw":
            draws.append((int(fields[1]), int(fields[2]), int(fields[3]) if len(fields) > 3 else None))
    if zero is None:
        raise Fail("the frame trace has no clock line")
    keys = [int(at * 1_000_000) - zero for at in pressed]
    return [(us, nodes) for end, us, nodes in draws if any(0 <= end - key <= KEY_WINDOW_US for key in keys)]


def type_keys(win: SideWindow) -> list[tuple[int, int | None]]:
    """Types KEYS letters into the window, KEY_GAP apart; returns their frames. xdotool's key returns once the X
    server has the event, so a key's time is taken just before it is sent."""
    win.x("windowfocus", "--sync", win.wid)
    time.sleep(1.0)
    pressed = []
    for n in range(KEYS):
        pressed.append(time.time())
        win.key("abcdefghij"[n % 10])
        time.sleep(KEY_GAP)
    time.sleep(1.0)
    return key_frames(win, pressed)


def median(values: list[float]) -> float:
    ordered = sorted(values)
    return ordered[len(ordered) // 2]


def l4_l1_l2(work: Path) -> None:
    log = work / "requests.log"
    win = window_with_panes(work, log)
    try:
        groups = win.workspace()["groups"]
        for group in groups[1 : BUSY_TABS + 1]:
            pane = leaves(group["layout"])[0]
            win.owner.call(3, "input", tab_id=pane, data=base64.b64encode(BUSY.encode()).decode())
        time.sleep(2.0)
        win.unfocus()
        win.away()
        settle(win)
        frames = frames_presented(win)
        time.sleep(WATCH_SECONDS)
        drawn = frames_presented(win) - frames
        if not ONLY or "L4" in ONLY:
            check("L4", drawn == 0, f"{drawn} frames drawn in {WATCH_SECONDS:g} s with {BUSY_TABS} busy hidden tabs")
        if ONLY and not ONLY & {"L1", "L2"}:
            return
        many = type_keys(win)
    finally:
        win.close()
    small_work = work / "two"
    small_work.mkdir()
    small = SideWindow(
        small_work,
        APP,
        {"tab_style": "vertical", "tools_panel": "off"},
        fault=FAULT,
        extra_env={"SHELL": "/bin/bash", "PATH": "/usr/bin:/bin"},
        keep=KEEP,
    )
    try:
        until(lambda: small.screen("main-window"), "the 2-pane window draws", 20)
        small.x("windowfocus", "--sync", small.wid)
        small.key("ctrl+shift+d")
        until(lambda: panes(small) == 2, "2 panes", 20)
        time.sleep(1.0)
        few = type_keys(small)
    finally:
        small.close()
    print(f"measured L1/L2: 41 panes {len(many)} key frames, 2 panes {len(few)}", flush=True)
    if not many or not few:
        for number in ("L1", "L2"):
            check(number, False, f"key frames: 41 panes {len(many)}, 2 panes {len(few)}")
        return
    nodes_many = [n for _, n in many if n is not None]
    nodes_few = [n for _, n in few if n is not None]
    if len(nodes_many) != len(many) or len(nodes_few) != len(few):
        check("L1", False, "draw lines without a layout node count")
    else:
        a, b = median(nodes_many), median(nodes_few)
        print(f"measured L1: median layout nodes 41 panes {a}, 2 panes {b} ({a / b:.2f} x)", flush=True)
        check("L1", a <= NODE_RATIO * b, f"median nodes {a} at 41 panes, {b} at 2 ({a / b:.2f} x, limit {NODE_RATIO})")
    a, b = median([us for us, _ in many]), median([us for us, _ in few])
    print(f"measured L2: median draw 41 panes {a / 1000:.2f} ms, 2 panes {b / 1000:.2f} ms ({a / b:.2f} x)", flush=True)
    check("L2", a <= DRAW_RATIO * b, f"median draw {a / 1000:.2f} ms at 41 panes, {b / 1000:.2f} at 2 "
                                      f"({a / b:.2f} x, limit {DRAW_RATIO:g})")


def l5a(work: Path) -> None:
    log = work / "stale.jsonl"
    env = {**os.environ, "BOLTTY_CACHE_CHECK": "1", "BOLTTY_GATE_STALE_LOG": str(log)}
    failed = []
    for gate in CACHE_GATES:
        argv = [sys.executable, "-B", str(REPO / "scripts/side-tabs" / gate), "--app", str(APP)]
        if FAULT:
            argv += ["--fault", FAULT]
        done = subprocess.run(argv, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, check=False)
        lines = [line for line in done.stdout.splitlines() if line.startswith("FAIL")]
        print(f"measured L5a: {gate} exit {done.returncode}", flush=True)
        if done.returncode != 0:
            failed.append(f"{gate} exit {done.returncode} ({lines[0][:160] if lines else 'no FAIL line'})")
    stale = log.read_text(encoding="utf-8").splitlines() if log.exists() else []
    problems = ([f"{len(stale)} stale-cache lines, first {stale[0][:200]}"] if stale else []) + failed
    print(f"measured L5a: {len(stale)} stale-cache lines", flush=True)
    by_gate: dict[str, int] = {}
    for line in stale:
        gate = json.loads(line).get("gate", "?")
        by_gate[gate] = by_gate.get(gate, 0) + 1
    for gate, count in sorted(by_gate.items()):
        print(f"measured L5a: {gate} {count} stale-cache lines", flush=True)
    check("L5a", not problems, "; ".join(problems))


def row_text(win: SideWindow, tab: int) -> dict:
    line = win.rows_by_tab().get(tab) or {}
    return line if line.get("box") not in (None, [0, 0, 0, 0]) else {}


def l5b(work: Path) -> None:
    win = SideWindow(
        work,
        APP,
        {"tab_style": "vertical", "tab_groups": "project", "tools_panel": "off"},
        fault=FAULT,
        extra_env={"SHELL": "/bin/bash", "PATH": "/usr/bin:/bin", "BOLTTY_CACHE_CHECK": "1"},
        keep=KEEP,
    )
    try:
        until(lambda: win.screen("main-window"), "the window draws", 20)
        hih = win.work / "home" / "HIH"
        for name in ("alpha", "beta"):
            folder = hih / name
            folder.mkdir(parents=True, exist_ok=True)
            subprocess.run(["git", "init", "-q", "-b", "main", str(folder)], check=True,
                           env={"PATH": "/usr/bin:/bin", "GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1"})
        for _ in range(3):
            win.new_tab()
        groups = win.workspace()["groups"]
        tabs = [leaves(group["layout"])[0] for group in groups]
        for pane, folder in zip(tabs, ("alpha", "alpha", "beta", "beta"), strict=True):
            data = base64.b64encode(f"cd ~/HIH/{folder}\n".encode()).decode()
            win.owner.call(3, "input", tab_id=pane, data=data)
            until(lambda p=pane, f=folder: win.cwd(p).endswith("/HIH/" + f), f"{pane} in {folder}", 10)
        time.sleep(1.5)
        # each shell is back at its prompt after its cd, which needs the user until the tab is seen: show each once
        for index in (0, 1, 2, 3):
            show_tab(win, index)
        problems = []

        def shows(what: str, test) -> None:
            if not until_true(test, CHANGE_SECONDS):
                problems.append(f"{what} not shown within {CHANGE_SECONDS:g} s")

        # fold: projects other than the shown tab's start folded (Y79), so alpha is opened first, then a click folds it
        # and a second click opens it again
        def alpha() -> dict:
            return next((g for g in win.landmark_lines("side-tab-group").values() if g.get("project") == "alpha"), {})

        def click_alpha() -> None:
            win.x("windowfocus", "--sync", win.wid)
            win.click_box(alpha()["box"])
            win.away()

        if not alpha():
            problems.append("no alpha header")
        else:
            if alpha().get("folded") is True:
                click_alpha()
                until(lambda: alpha().get("folded") is False, "alpha opens", 3)
            click_alpha()
            shows("alpha folded", lambda: alpha().get("folded") is True)
            click_alpha()
            shows("alpha opened again", lambda: alpha().get("folded") is False and row_text(win, 1) != {})
        # title
        win.owner.call(3, "tab_rename", tab_id=tabs[1], name="renamed-l5")
        shows("tab 1 renamed", lambda: row_text(win, 1).get("text") == "renamed-l5")
        # unread: tab 0 shown and left again, so it starts read
        show_tab(win, 0)
        show_tab(win, 3)
        win.owner.call(3, "input", tab_id=tabs[0], data=base64.b64encode(b"echo l5-unread\n").decode())
        shows("tab 0 unread", lambda: row_text(win, 0).get("unread") is True)
        # filter
        field = next((c for c in win.screen("main-window").get("controls", []) if c.get("id") == FILTER_ID), None)
        if field is None:
            problems.append(f"no filter field {FILTER_ID}")
        else:
            win.click_box(field["box"])
            win.type("beta")
            shows("filter beta", lambda: sorted(t for t in range(4) if row_text(win, t)) == [2, 3])
            win.key("Escape")
            shows("filter cleared", lambda: sorted(t for t in range(4) if row_text(win, t)) == [0, 1, 2, 3])
        # state: a command failing in the shown pane, read by the side tabs from the pane during the draw
        win.owner.call(3, "input", tab_id=tabs[3], data=base64.b64encode(b"sh -c 'sleep 1; exit 3'\n").decode())
        # The row's latest line is judged whether or not its box is set at that moment: the check mode compares what
        # every frame draws with the fresh rows, so a stale drawn row shows as a stale-cache line.
        def row3() -> dict:
            return win.rows_by_tab().get(3) or {}

        if not until_true(lambda: (row3().get("state"), row3().get("state_label")) == ("failed", "exit 3"), 4.0):
            problems.append(f"tab 3's row after exit 3: state {row3().get('state')!r}, "
                            f"label {row3().get('state_label')!r}")
        stale = [line for line in win.records() if line.get("record") == "stale-cache"]
        if stale:
            problems.append(f"{len(stale)} stale-cache lines, first {stale[0]}")
        check("L5b", not problems, "; ".join(problems))
    finally:
        win.close()


def show_tab(win: SideWindow, index: int) -> None:
    """Shows tab `index` with Ctrl+<index + 1> (the rows are drawn in tab order: alpha's two, then beta's two). The
    window keeps its own group, so the owner API's workspace_set would move only the shared view."""
    win.x("windowfocus", "--sync", win.wid)
    win.key(f"ctrl+{index + 1}")
    time.sleep(0.6)


def until_true(test, seconds: float) -> bool:
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        if test():
            return True
        time.sleep(0.05)
    return bool(test())


def l3(work: Path) -> None:
    log = work / "requests.log"
    win = window_with_panes(work, log)
    try:
        win.unfocus()
        win.away()
        settle(win)
        frames, asked = frames_presented(win), len(requests(log))
        time.sleep(WATCH_SECONDS)
        drawn = frames_presented(win) - frames
        ops = requests(log)[asked:]
        counts = {op: ops.count(op) for op in WATCHED_OPS}
        problems = []
        if drawn:
            problems.append(f"{drawn} frames drawn in {WATCH_SECONDS:g} s")
        problems += [f"{count} {op} requests" for op, count in counts.items() if count]
        check("L3", not problems, "; ".join(problems) + f" (idle, {TABS + 1} panes)")
    finally:
        win.close()


def main() -> int:
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))
    if unknown := [number for number in sorted(ONLY) if number not in NAMES]:
        print(f"no such check: {', '.join(unknown)}; the checks are {', '.join(NAMES)}", file=sys.stderr)
        return 2
    if FAULT and FAULT not in FAULTS:
        raise SystemExit(f"unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
    steps = (("L3", l3, {"L3"}), ("L1", l4_l1_l2, {"L1", "L2", "L4"}), ("L5b", l5b, {"L5b"}), ("L5a", l5a, {"L5a"}))
    for number, step, covers in steps:
        if ONLY and not covers & ONLY:
            continue
        work = Path(tempfile.mkdtemp(prefix="boltty-lag-"))
        try:
            step(work)
        except Fail as error:
            for each in sorted(covers):
                check(each, False, str(error))
        finally:
            if not KEEP:
                shutil.rmtree(work, ignore_errors=True)
    passed = all(results.values()) and bool(results)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
