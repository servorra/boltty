#!/usr/bin/env python3
"""Server SIGTERM gate: the session server ends within 2 s of SIGTERM, whatever its windows did just before.

Usage: gate_server_term.py --app WINDOW [--server SERVER] [--only T1,T2] [--keep]

A defect seen 2026-12-05: a server whose window had just been killed took about 27 s to exit on SIGTERM (a server
that never had a window ended within 1 s). Every run is on a private server, socket, HOME and config under the run's
temporary folder (TMPDIR, set to a short folder by the gate environment), under the gate lock. The window and the
server program are copied side by side first.

Checks, expected results fixed before the fix (2 s is gate_server_stop.py's limit for a stop):
  T0  a server no window ever attached to: after a command ran and ended in a pane, SIGTERM: the pid is gone within 2 s
  T1  a window attached and alive, a command ran and ended in its pane: SIGTERM to the server: gone within 2 s
  T2  as T1, then the window is sent SIGTERM and waited for; at once SIGTERM to the server: gone within 2 s
  T3  the steps the defect was seen with: a window started in a bare environment with no display, its server's pane
      runs the command to its end, the window is sent SIGTERM and waited for; SIGTERM to the server: gone within 2 s

Prints "PASS Tn name" or "FAIL Tn name: why" per check, then "gate-server-term: PASS" (exit 0) or "... FAIL ..."
(exit 1). On the pins of 2026-12-05 (handover-8 and -9), T2 FAILs (about 27 s): that defect is this gate's proof.
"""

from __future__ import annotations

import argparse
import os
import signal
import subprocess
import sys
import time
from collections.abc import Callable
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "window-chrome"))
sys.path.insert(0, str(HERE.parent / "sessions"))
sys.path.insert(0, str(HERE.parent))
from gate_sessions_p1 import Headless, Sessions
from pane_gate_kit import Conn, Expect, PaneWindow, need, take_lock, wait

GATE = "gate-server-term"
LIMIT = 2.0
COMMAND = ["sh", "-c", "i=0; while [ $i -lt 40 ]; do echo n$i; i=$((i+1)); sleep 0.1; done; exit 5"]


def ran_and_ended(owner, cwd: str) -> None:
    """Runs the 4 s counting command in a new tab and waits for it to end (exit 5)."""
    tab = owner.call(1, "open_tab", rows=24, cols=80, allow_agent=False)["tab_id"]
    command = owner.call(1, "run", tab_id=tab, argv=COMMAND, cwd=cwd)["command_id"]
    done = owner.call(1, "wait", tab_id=tab, command_id=command, timeout_ms=15000)
    need(done.get("exit_code") == 5, f"the command did not end with 5: {done}")


def gone_within(pid: int, limit: float) -> float | None:
    """SIGTERM to `pid`; the seconds until it is gone, or None past `limit` (it is then killed)."""
    started = time.monotonic()
    os.kill(pid, signal.SIGTERM)
    if wait(lambda: not Path(f"/proc/{pid}").exists() or "zombie" in Path(f"/proc/{pid}/status").read_text(), limit):
        return time.monotonic() - started
    os.kill(pid, signal.SIGKILL)
    return None


def window_server(win: PaneWindow) -> int:
    return int(win.owner.call(3, "hello")["server_pid"])


def t0(suite: Sessions, expect: Expect) -> None:
    folder = suite.folder()
    h = Headless(suite.server_app, folder, suite.fault, None)
    try:
        ran_and_ended(h.owner, str(h.home))
        took = gone_within(h.pid, LIMIT)
        expect.that(took is not None, f"the server was still there {LIMIT} s after SIGTERM")
    finally:
        h.close()


def t1(suite: Sessions, expect: Expect) -> None:
    with suite.window() as win:
        ran_and_ended(win.owner, str(win.home))
        pid = window_server(win)
        took = gone_within(pid, LIMIT)
        expect.that(took is not None, f"the server was still there {LIMIT} s after SIGTERM, its window alive")


def t2(suite: Sessions, expect: Expect) -> None:
    with suite.window() as win:
        ran_and_ended(win.owner, str(win.home))
        pid = window_server(win)
        win.process.send_signal(signal.SIGTERM)
        win.process.wait(10)
        took = gone_within(pid, LIMIT)
        expect.that(took is not None, f"the server was still there {LIMIT} s after SIGTERM, its window just killed")


def t3(suite: Sessions, expect: Expect) -> None:
    """The steps the defect was seen with: a window started with no display, in a bare environment, killed."""
    folder = suite.folder()
    folder.chmod(0o700)
    sock = folder / "s.sock"
    config = folder / "config.toml"
    config.write_text("", encoding="utf-8")
    env = {
        "HOME": str(folder),
        "XDG_RUNTIME_DIR": str(folder),
        "TMPDIR": str(folder),
        "PATH": "/usr/bin:/bin",
        "SHELL": "/bin/sh",
    }
    window = subprocess.Popen(
        [str(suite.app), "--socket", str(sock), "--config", str(config)],
        env=env,
        cwd=folder,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        stderr=(folder / "window.err").open("wb"),
    )
    pid = None
    try:
        token = Path(str(sock) + ".owner")
        need(wait(lambda: sock.exists() and token.exists(), 20), "the window started no server")
        owner = Conn(sock)
        owner.call(3, "auth", token=token.read_text().strip())
        pid = int(owner.call(3, "hello")["server_pid"])
        ran_and_ended(owner, "/")
        window.send_signal(signal.SIGTERM)
        window.wait(10)
        took = gone_within(pid, LIMIT)
        expect.that(took is not None, f"the server was still there {LIMIT} s after SIGTERM (window with no display)")
        pid = None
    finally:
        if window.poll() is None:
            window.kill()
        if pid and Path(f"/proc/{pid}").exists():
            os.kill(pid, signal.SIGKILL)


CHECKS: dict[str, tuple[str, Callable[[Sessions, Expect], None]]] = {
    "T0": ("no-window", t0),
    "T1": ("window-alive", t1),
    "T2": ("window-just-killed", t2),
    "T3": ("no-display-window-killed", t3),
}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--app", required=True, help="the window program")
    parser.add_argument("--server", help="the server program (default: the window program, started with --server)")
    parser.add_argument("--only", help="comma-separated check numbers")
    parser.add_argument("--keep", action="store_true")
    arguments = parser.parse_args()
    wanted = arguments.only.split(",") if arguments.only else list(CHECKS)
    if unknown := [number for number in wanted if number not in CHECKS]:
        parser.error(f"unknown checks: {unknown}")
    take_lock(Path(__file__).resolve(), sys.argv[1:])
    app = Path(arguments.app).resolve()
    server = Path(arguments.server).resolve() if arguments.server else None
    suite = Sessions(app, server, None, arguments.keep, "st")
    for number in wanted:
        name, check = CHECKS[number]
        suite.run(number, name, check)
    return suite.finish(GATE)


if __name__ == "__main__":
    sys.exit(main())
