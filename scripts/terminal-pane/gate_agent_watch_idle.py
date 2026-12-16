#!/usr/bin/env python3
"""Gate: a pane without an agent costs the session server almost nothing while other panes print.

Usage: gate_agent_watch_idle.py [--app PATH] [--fault NAME] [--only W1,W2] [--keep]

Each pane of the window has an agent watcher (crates/boltty/src/agent_link.rs). While its pane has no agent it should
sleep in one long `events` wait for the server's `agent_started` event (30 s), so an idle pane asks the server about
once in 30 s. The server's event ring is shared by every pane, so other panes' output must not wake that wait.

Runs boltty (--app, else $BOLTTY_BIN, else target/release/boltty) in a real window (gate_ai_help.AiWindow: a private
Xvfb, socket and session server, the fake ACP agent as an agent tool) with BOLTTY_REQUEST_LOG set, so the window
writes one line per request it sends ("<operation> <pane id>"). Ten tabs, one pane each: tabs 0 and 1 print without
pause (a bash loop of numbered lines), tabs 2 to 9 sit idle at their prompt.

Checks (each prints "PASS Wn name" or "FAIL Wn name: why"):

  W1 idle quiet    From 5 s after the two panes start printing, for 20 s: each of the 8 idle panes has at most 3
                   `events` and at most 2 `agent_transcript` requests in the log. Worked out from a watcher that
                   behaves: in 20 s at most one 30 s wait can end, and one pass of its loop asks newest (`events`),
                   the transcript (`agent_transcript`) and the next wait (`events`): 2 + 1 events with the wait that
                   was already open, 1 transcript, plus one of each for slack. The two printing panes really printed:
                   each one's last numbered line grew by at least 1,000 over the 20 s.
  W2 still seen    Then the fake ACP agent is started in tab 5's pane (agent_tool_set, agent_start, agent_prompt):
                   within 5 s the log holds an `agent_transcript` request for that pane sent after the start (the
                   watcher woke on agent_started and read the new agent's transcript).
  W3 real gaps     The gap still tells a reader that events it asked for were lost. On a bare session server (the
                   boltty-server beside --app, its own private socket, no window), three tabs through the owner API
                   (open_tab): B runs `echo b-line`; 2 s later the newest cursor N is read; then A prints
                   about 50 MB (`yes`), until the ring's oldest event is past both B's events and N (at most 30 s).
                   Then `events` (v4, timeout 0): after 0 for tab A, gap true (its own events left the ring); after 0
                   for tab B, gap true; after N for tab C (no events since N), gap false, and with kinds
                   ["agent_started"] gap false too; after 0 with no tab, gap true.

Planted fault (BOLTTY_CONTROL_FAULT, a build with control-faults; the run ends with "fault run: failed checks [...]"
and the check named must be among them):

  agent-watch-spins W1, W3   a filtered events request reports a gap whenever any event passed it (as before the
                             fix), so the idle watchers spin and tab C sees a gap.

Prints PASS (exit 0) or FAIL (exit 1) last.
"""

from __future__ import annotations

import argparse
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
SCRIPTS = HERE.parent
REPO = SCRIPTS.parent
sys.path.insert(0, str(SCRIPTS))
for part in ("window-chrome", "side-tabs", "agent-view", "ai-help"):
    sys.path.insert(0, str(SCRIPTS / part))

import boltty_gate_app
import gate_ai_help as kit
from agent_kit import ACP_TOOL, FAKE, PYTHON
from chrome_harness import Conn, Fail, until

# Private displays from :300 up, away from every desktop display.
boltty_gate_app.DISPLAY_FIRST, boltty_gate_app.DISPLAY_LAST = 300, 399

GATE = "gate-agent-watch-idle"
TABS = 10
PRINTING = (0, 1)
SETTLE_S = 5.0
MEASURE_S = 20.0
MAX_EVENTS = 3
MAX_TRANSCRIPTS = 2
MIN_LINES = 1000
SEEN_S = 5.0
AGENT_TAB = 5
SCENARIO = SCRIPTS / "agent-view" / "scenarios" / "echo-prompt.json"
FLOOD = "i=0; while :; do i=$((i+1)); echo flood-$i; done\r"
NAMES = {"W1": "idle quiet", "W2": "still seen", "W3": "real gaps"}
FAULTS = {"agent-watch-spins": "W1"}
NEWEST = 2**64 - 1
FLOOD_BYTES = 50_000_000
RING_S = 30.0


class Log:
    """The window's request log: one line per request, "<operation> [<pane id>]"."""

    def __init__(self, path: Path) -> None:
        self.path = path

    def size(self) -> int:
        return self.path.stat().st_size if self.path.exists() else 0

    def since(self, offset: int) -> list[tuple[str, str]]:
        with self.path.open("rb") as stream:
            stream.seek(offset)
            data = stream.read()
        data = data[: data.rfind(b"\n") + 1]
        found = []
        for line in data.decode("utf-8", errors="replace").splitlines():
            words = line.split()
            if words:
                found.append((words[0], words[1] if len(words) > 1 else ""))
        return found


def last_number(win, pane: str) -> int:
    """The highest flood-N on the pane's screen, 0 when none shows."""
    lines = win.owner.call(4, "screen", tab_id=pane, history_offset=0, history_limit=1)["lines"]
    numbers = [int(m) for line in lines for m in re.findall(r"flood-(\d+)", line if isinstance(line, str)
                                                            else line.get("text", ""))]
    return max(numbers, default=0)


def run(app: str, fault: str | None, keep: bool, only: set[str]) -> dict[str, list[str]]:
    results: dict[str, list[str]] = {}
    folder = Path(tempfile.mkdtemp(prefix="boltty-watch-", dir=os.environ.get("TMPDIR") or "/tmp"))
    log = Log(folder / "requests.log")
    try:
        with kit.AiWindow(app, fault=fault, keep=keep, extra_env={"BOLTTY_REQUEST_LOG": str(log.path)}) as win:
            until(log.path.exists, "the window's request log", 10)
            measure(win, log, only, results)
    finally:
        if not keep:
            shutil.rmtree(folder, ignore_errors=True)
    return results


def measure(win, log: Log, only: set[str], results: dict[str, list[str]]) -> None:
    """W1 and W2 in the open window."""
    for _ in range(TABS - 1):
        win.new_tab()
    panes = [win.pane_of(tab) for tab in range(TABS)]
    for tab in PRINTING:
        win.owner.call(3, "input", tab_id=panes[tab], data=base64.b64encode(FLOOD.encode()).decode())
    time.sleep(SETTLE_S)
    idle = [panes[tab] for tab in range(TABS) if tab not in PRINTING]
    start_lines = [last_number(win, panes[tab]) for tab in PRINTING]
    mark = log.size()
    time.sleep(MEASURE_S)
    lines = log.since(mark)
    end_lines = [last_number(win, panes[tab]) for tab in PRINTING]
    if not only or "W1" in only:
        wrong = []
        for tab, before, after in zip(PRINTING, start_lines, end_lines):
            if after - before < MIN_LINES:
                wrong.append(f"tab {tab} printed {after - before} lines in {MEASURE_S:g} s (want >= {MIN_LINES})")
        for index, pane in enumerate(idle):
            events = sum(1 for op, tab in lines if op == "events" and tab == pane)
            transcripts = sum(1 for op, tab in lines if op == "agent_transcript" and tab == pane)
            if events > MAX_EVENTS or transcripts > MAX_TRANSCRIPTS:
                wrong.append(f"idle tab {index + 2}: {events} events, {transcripts} agent_transcript in "
                             f"{MEASURE_S:g} s (at most {MAX_EVENTS} and {MAX_TRANSCRIPTS})")
        results["W1"] = wrong
    if not only or "W2" in only:
        pane = panes[AGENT_TAB]
        mark = log.size()
        win.owner.call(3, "agent_tool_set", tab_id=pane, name=ACP_TOOL)
        argv = [PYTHON, str(FAKE), "--scenario", str(SCENARIO)]
        win.owner.call(4, "agent_start", tab_id=pane, argv=argv, cwd=win.cwd(pane) or str(win.work / "home"))
        time.sleep(1.0)
        win.owner.call(4, "agent_prompt", tab_id=pane, text="Go on")
        seen = False
        deadline = time.monotonic() + SEEN_S
        while time.monotonic() < deadline and not seen:
            seen = any(op == "agent_transcript" and tab == pane for op, tab in log.since(mark))
            time.sleep(0.1)
        results["W2"] = [] if seen else [
            f"no agent_transcript for tab {AGENT_TAB}'s pane within {SEEN_S:g} s of agent_start"
        ]


def real_gaps(app: str, fault: str | None, keep: bool) -> list[str]:
    """W3: a gap is reported where a reader's own events left the ring, and only there. On a bare server."""
    folder = Path(tempfile.mkdtemp(prefix="boltty-gaps-", dir=os.environ.get("TMPDIR") or "/tmp"))
    sock = folder / "s"
    env = {"PATH": "/usr/bin:/bin", "HOME": str(folder), "XDG_RUNTIME_DIR": str(folder), "SHELL": "/bin/sh"}
    if fault:
        env["BOLTTY_CONTROL_FAULT"] = fault
    server = subprocess.Popen([str(Path(app).parent / "boltty-server"), "--server", "--socket", str(sock)], env=env,
                              stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        until(lambda: Path(str(sock) + ".owner").exists(), "the bare server's owner token", 10)
        owner = Conn(sock)
        owner.call(3, "auth", token=Path(str(sock) + ".owner").read_text().strip())
        return gaps_on(owner, folder)
    finally:
        server.terminate()
        try:
            server.wait(10)
        except subprocess.TimeoutExpired:
            server.kill()
        if not keep:
            shutil.rmtree(folder, ignore_errors=True)


def gaps_on(owner: Conn, folder: Path) -> list[str]:
    def events(after: int, **filters) -> dict:
        return owner.call(4, "events", after=after, limit=1, timeout_ms=0, **filters)

    tab_a, tab_b, tab_c = (owner.call(1, "open_tab", rows=24, cols=80)["tab_id"] for _ in range(3))
    owner.call(1, "run", tab_id=tab_b, argv=["sh", "-c", "echo b-line"], cwd=str(folder))
    time.sleep(2.0)
    newest = events(NEWEST)["next_cursor"]
    owner.call(1, "run", tab_id=tab_a, argv=["sh", "-c", f"yes flood | head -c {FLOOD_BYTES}"], cwd=str(folder))
    deadline = time.monotonic() + RING_S
    while events(0)["oldest_cursor"] <= newest + 1:
        if time.monotonic() > deadline:
            return [f"the ring's oldest event did not pass cursor {newest} within {RING_S:g} s"]
        time.sleep(0.2)
    wrong = []
    for label, reply, want in (
        ("tab A after 0", events(0, tab_id=tab_a), True),
        ("tab B after 0", events(0, tab_id=tab_b), True),
        (f"tab C after {newest}", events(newest, tab_id=tab_c), False),
        (f"tab C after {newest}, kinds agent_started", events(newest, tab_id=tab_c, kinds=["agent_started"]), False),
        ("no tab after 0", events(0), True),
    ):
        if reply.get("gap") is not want:
            wrong.append(f"{label}: gap {reply.get('gap')}, want {want}")
    return wrong


def main() -> int:
    parser = argparse.ArgumentParser(description="The idle agent watcher gate.")
    parser.add_argument("--app", default=os.environ.get("BOLTTY_BIN", str(REPO / "target/release/boltty")))
    parser.add_argument("--fault")
    parser.add_argument("--only", default="")
    parser.add_argument("--keep", action="store_true")
    args = parser.parse_args()
    only = {name.strip() for name in args.only.split(",") if name.strip()}
    if only - set(NAMES):
        print(f"unknown checks: {sorted(only - set(NAMES))}")
        return 2
    if args.fault and args.fault not in FAULTS:
        print(f"unknown fault: {args.fault}")
        return 2
    app = str(Path(args.app).resolve())
    results: dict[str, list[str]] = {}
    window_checks = {"W1", "W2"} & (only or set(NAMES))
    if window_checks:
        try:
            results.update(run(app, args.fault, args.keep, window_checks))
        except (Fail, kit.Fail) as error:
            results.update({name: [f"HARNESS {error}"] for name in sorted(window_checks)})
    if not only or "W3" in only:
        try:
            results["W3"] = real_gaps(app, args.fault, args.keep)
        except (Fail, kit.Fail, OSError) as error:
            results["W3"] = [f"HARNESS {error}"]
    failed = []
    for name, title in NAMES.items():
        if name not in results:
            continue
        if results[name]:
            failed.append(name)
            print(f"FAIL {name} {title}: " + "; ".join(results[name])[:1500], flush=True)
        else:
            print(f"PASS {name} {title}", flush=True)
    if args.fault:
        print(f"fault run: failed checks {failed}", flush=True)
    print(f"{GATE}: FAIL {' '.join(failed)}" if failed else f"{GATE}: PASS", flush=True)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
