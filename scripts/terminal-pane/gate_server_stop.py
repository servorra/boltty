#!/usr/bin/env python3
"""Gates S1 to S4: the session server stops promptly on SIGTERM, whoever is waiting on it.

Usage: gate_server_stop.py [--app PATH] [--only S1,S2,...] [--fault shutdown-skips-wait-wake] [--keep]

boltty-gui is --app, else $BOLTTY_GPUI_BIN, else target/release/boltty-gui, built with control-faults. Run it under
gate-env and the gate lock. Nothing reaches the user's session: every folder is scratch and every process the gate
stops is one it started, by process ID.

"Gone" means the server process has exited (no /proc entry, or a zombie its parent has not reaped yet) and its socket
file does not exist. Both are looked at every 20 ms from the moment SIGTERM is sent.

Expected results, fixed before the run:
  S1 window-stop  one window attached (the side tabs harness, side_window.SideWindow), the server's v3 hello saying
                  "long_waits": true and a pane waiting on window_changes: the window's request log
                  (BOLTTY_REQUEST_LOG) holds a "window_changes <pane>" line and gains none for 3 s, so that wait is a
                  long one. SIGTERM to the server: the server is gone within 2.0 s.
  S2 restart      right after (as soon as the server is gone, at the latest 2.0 s after the SIGTERM) the old window
                  is terminated and a new window starts with the same socket and settings: within 20 s the socket
                  answers the owner with a server_pid that is not the old one, with at least one tab, the new window
                  still runs and its stderr holds no "cannot connect".
  S3 events-wait  a server without a window (boltty-gui --server) with one tab open to agents; an agent waits in v4
                  events (kinds ["agent_started"], which never happens here, timeout_ms 30000), unanswered after 1 s.
                  SIGTERM: the server is gone within 2.0 s.
  S4 input-wait   the same server setup with `sleep 60` run in the tab (v1 run); an agent waits in v4 wait_input
                  (timeout_ms 30000), unanswered after 1 s. SIGTERM: the server is gone within 2.0 s.

Prints one "PASS Sn name" or "FAIL Sn name: why" line per check (with the measured times), then PASS (exit 0) or FAIL
(exit 1).

Planted fault (BOLTTY_CONTROL_FAULT in the server):
  shutdown-skips-wait-wake   shutdown leaves the pending waits (window_changes, workspace_wait, events, wait_input)
                             unwoken while the server joins its client threads, so each runs to its own deadline.
                             Must fail S1, S3 and S4 (S2 follows from S1).
"""

import json
import os
import select
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import traceback
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(REPO / "scripts/side-tabs"))
sys.path.insert(0, str(REPO / "scripts/window-chrome"))
import chrome_harness
from boltty_config_xml import mark_logo_shown
from boltty_gate_app import render_env
from chrome_harness import Conn, Fail, private_folder, until
from side_window import SideWindow

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(arg("--app", os.environ.get("BOLTTY_GPUI_BIN", REPO / "target/release/boltty-gui"))).resolve()
FAULT = arg("--fault")
ONLY = set((arg("--only") or "").split(",")) - {""}
KEEP = "--keep" in ARGS

NAMES = {"S1": "window-stop", "S2": "restart", "S3": "events-wait", "S4": "input-wait"}
FAULTS = ("shutdown-skips-wait-wake",)
LIMIT = 2.0
# How long a late server is still watched, so a failure says how late it was.
WATCH = 40.0
SETTINGS = {
    "tab_style": "vertical",
    "tools_panel": "off",
    "command_input": "classic",
    "restore_layout": False,
    "new_window_panes": 1,
    "animations": False,
    "cursor_blink": "off",
}
results = {}


def report(number, wrong, note=""):
    results[number] = not wrong
    if wrong:
        print(f"FAIL {number} {NAMES[number]}: {'; '.join(wrong)}", flush=True)
    else:
        print(f"PASS {number} {NAMES[number]}{': ' + note if note else ''}", flush=True)


def stopped(error):
    frame = traceback.extract_tb(error.__traceback__)[-1] if error.__traceback__ else None
    where = f" at {Path(frame.filename).name}:{frame.lineno} ({frame.line})" if frame else ""
    return f"stopped: {error!r}{where}"


def alive(pid):
    try:
        status = Path(f"/proc/{pid}/status").read_text()
    except OSError:
        return False
    return "State:\tZ" not in status and "State:\tX" not in status


class Stop:
    """SIGTERM to a session server, and when its process and its socket file were first seen gone."""

    def __init__(self, pid, sock):
        self.pid, self.sock = pid, sock
        self.process_at = self.socket_at = None
        os.kill(pid, signal.SIGTERM)
        self.began = time.monotonic()

    def watch(self, seconds):
        """Looks until both are gone or `seconds` after the signal."""
        while True:
            now = time.monotonic() - self.began
            if self.process_at is None and not alive(self.pid):
                self.process_at = now
            if self.socket_at is None and not os.path.exists(self.sock):
                self.socket_at = now
            if (self.process_at is not None and self.socket_at is not None) or now >= seconds:
                return
            time.sleep(0.02)

    def wrong(self):
        found = []
        for what, at in (("the server process", self.process_at), ("its socket file", self.socket_at)):
            if at is None:
                found.append(f"{what} still there {WATCH:.0f} s after SIGTERM")
            elif at > LIMIT:
                found.append(f"{what} gone only {at:.2f} s after SIGTERM, want at most {LIMIT} s")
        return found

    def note(self):
        return f"process gone after {self.process_at:.2f} s, socket after {self.socket_at:.2f} s"


def owner_of(sock):
    owner = Conn(sock)
    owner.call(3, "auth", token=Path(str(sock) + ".owner").read_text().strip())
    return owner


# ---------------------------------------------------------------- with a window


def waiting_pane(win, log):
    """The pane whose window_changes wait is pending and long: its line is in the log and no line of its has been
    added for 3 s."""
    pane = win.pane_of(0)
    line = f"window_changes {pane}"
    deadline = time.monotonic() + 20
    while True:
        count = log.read_text().splitlines().count(line) if log.exists() else 0
        time.sleep(3.0)
        after = log.read_text().splitlines().count(line) if log.exists() else 0
        if count and after == count:
            return pane
        if time.monotonic() >= deadline:
            raise Fail(f"no long wait of pane {pane}: {count} then {after} '{line}' lines 3 s apart")


def restart(win, old_server, work):
    """S2: a new window on the same socket; returns what was wrong."""
    sock = win.work / "window.sock"
    errors = work / "window2.err"
    env = dict(
        win.env,
        BOLTTY_CONTROL_RECORD=str(work / "record2.jsonl"),
        BOLTTY_FRAME_TRACE=str(work / "frames2.csv"),
        BOLTTY_REQUEST_LOG=str(work / "requests2.log"),
    )
    old_window = win.process
    old_window.terminate()
    window = subprocess.Popen(
        [
            str(APP),
            "--socket",
            str(sock),
            "--config",
            str(win.config_path),
            "--size",
            f"{chrome_harness.LOGICAL_W}x{chrome_harness.LOGICAL_H}",
        ],
        env=env,
        cwd=str(win.work / "home"),
        stdout=subprocess.DEVNULL,
        stderr=errors.open("wb"),
    )
    win.procs.append(window)

    def said():
        return errors.read_text(encoding="utf-8", errors="replace").strip()[-300:]

    found = None
    deadline = time.monotonic() + 20
    while time.monotonic() < deadline and window.poll() is None and not found:
        try:
            owner = owner_of(sock)
            server = owner.call(3, "hello").get("server_pid")
            if server != old_server and owner.call(1, "list_tabs")["tabs"]:
                found = server
        except (Fail, OSError, ValueError):
            pass
        time.sleep(0.1)
    # A window that cannot reach its server says so and exits; give it that moment before looking.
    time.sleep(1.0)
    wrong = []
    if not found:
        wrong.append("no new server with a tab answered within 20 s")
    if window.poll() is not None:
        wrong.append(f"the new window exited ({window.returncode})")
    if "cannot connect" in said():
        wrong.append(f"its stderr says: {said()!r}")
    elif wrong and said():
        wrong.append(f"stderr: {said()!r}")
    return wrong


def with_window(work):
    log = work / "requests.log"
    win = None
    first = "S1"
    try:
        win = SideWindow(
            work,
            APP,
            SETTINGS,
            fault=FAULT,
            extra_env={"SHELL": "/bin/bash", "PATH": "/usr/bin:/bin", "BOLTTY_REQUEST_LOG": str(log)},
            keep=KEEP,
        )
        server = win.server
        if win.owner.call(3, "hello").get("long_waits") is not True:
            raise Fail("the server's hello does not say long_waits")
        waiting_pane(win, log)
        stop = Stop(server, win.work / "window.sock")
        # The harness must not signal a process ID that may be another's by the time it closes.
        win.server = None
        stop.watch(LIMIT)
        wrong2 = None
        if "S2" in chosen():
            first = "S2"
            wrong2 = restart(win, server, work)
        stop.watch(WATCH)
        if "S1" in chosen():
            report("S1", stop.wrong(), "" if stop.wrong() else stop.note())
        if wrong2 is not None:
            report("S2", wrong2)
    except (Fail, KeyError, IndexError, TypeError, ValueError, OSError, subprocess.CalledProcessError) as error:
        for number in ("S1", "S2"):
            if number in chosen() and number not in results:
                report(number, [stopped(error) if number >= first else "not run"])
    finally:
        if win is not None:
            win.close()


# ---------------------------------------------------------------- without a window


def server_env(work):
    env = {
        name: value
        for name, value in os.environ.items()
        if not name.startswith(("XDG_", "BOLTTY", "WAYLAND", "DBUS", "DISPLAY", "GIT_"))
    }
    for name in ("home", "config", "data", "state", "runtime", "cache"):
        private_folder(work / name)
    mark_logo_shown(str(work / "state"))
    env.update(
        HOME=str(work / "home"),
        XDG_CONFIG_HOME=str(work / "config"),
        XDG_DATA_HOME=str(work / "data"),
        XDG_STATE_HOME=str(work / "state"),
        XDG_CACHE_HOME=str(work / "cache"),
        XDG_RUNTIME_DIR=str(work / "runtime"),
        SHELL="/bin/bash",
        PATH="/usr/bin:/bin",
    )
    render_env(env)
    if FAULT:
        env["BOLTTY_CONTROL_FAULT"] = FAULT
    return env


def pending_wait(number, work):
    """S3 and S4: a server with an agent in a long wait, then SIGTERM."""
    sock = work / "server.sock"
    server = None
    try:
        server = subprocess.Popen(
            [str(APP), "--server", "--socket", str(sock)],
            env=server_env(work),
            cwd=str(work / "home"),
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=(work / "server.err").open("wb"),
        )
        until(lambda: sock.exists() and server.poll() is None, "the server's socket", 20)
        owner = owner_of(sock)
        tab = owner.call(1, "open_tab", allow_agent=True)["tab_id"]
        time.sleep(1.5)
        agent = Conn(sock)
        if number == "S3":
            cursor = 0
            while True:
                page = agent.call(4, "events", after=cursor, timeout_ms=0)
                if page["next_cursor"] == cursor:
                    break
                cursor = page["next_cursor"]
            message = {"v": 4, "id": "wait", "op": "events", "after": cursor, "kinds": ["agent_started"],
                       "timeout_ms": 30000}
        else:
            owner.call(1, "run", tab_id=tab, argv=["/usr/bin/sleep", "60"], cwd=str(work / "home"))
            time.sleep(1.5)
            message = {"v": 4, "id": "wait", "op": "wait_input", "tab_id": tab, "timeout_ms": 30000}
        agent.stream.sendall((json.dumps(message) + "\n").encode())
        if select.select([agent.stream], [], [], 1.0)[0]:
            raise Fail(f"the wait was answered at once: {agent.reader.readline(1 << 20)[:300]!r}")
        stop = Stop(server.pid, sock)
        stop.watch(WATCH)
        report(number, stop.wrong(), "" if stop.wrong() else stop.note())
    except (Fail, KeyError, IndexError, TypeError, ValueError, OSError) as error:
        report(number, [stopped(error)])
    finally:
        if server is not None and server.poll() is None:
            server.kill()
            server.wait()


def chosen():
    return [n for n in NAMES if not ONLY or n in ONLY]


def main():
    if FAULT and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    if "S1" in chosen() or "S2" in chosen():
        work = Path(tempfile.mkdtemp(prefix="boltty-stop-"))
        try:
            with_window(work)
        finally:
            if not KEEP:
                shutil.rmtree(work, ignore_errors=True)
    for number in ("S3", "S4"):
        if number in chosen():
            work = Path(tempfile.mkdtemp(prefix="boltty-stop-"))
            try:
                private_folder(work)
                pending_wait(number, work)
            finally:
                if not KEEP:
                    shutil.rmtree(work, ignore_errors=True)
    passed = all(results.get(n) for n in chosen())
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
