#!/usr/bin/env python3
"""Gate for the session server's stop, reset and status commands, its owner-only server_stop operation, and the
window's "Restart session server" and "Stop session server" entries (Marc, Y192).

Usage: gate_server_commands.py [--app PATH] [--only C1,C2,...] [--fault NAME] [--keep]

boltty is --app, else $BOLTTY_BIN, else target/release/boltty, built with control-faults. Run it under
gate-env and the gate lock. Every server runs on a private socket in a scratch folder (never the user's own
$XDG_RUNTIME_DIR/boltty/server.sock), every command is given that socket with --socket and the scratch folders as its
XDG folders, and every process the gate stops is one it started, by process ID.

"Gone" means the server process has exited (no /proc entry, or a zombie) and its socket file does not exist. The
version is the last word of `boltty --version`. A server's panes are counted from the owner API's list_tabs.

Expected results, fixed before the run:
  C1 stop-0       a server with no tab: `server stop --socket S` prints exactly "Session server stopped." and exits 0
                  within 2.0 s; when it returns the server is gone.
  C2 stop-1       the same with 1 tab running the shell.
  C3 stop-30      the same with 30 tabs running the shell, 10 of them in `trap '' HUP; exec sleep 30NN` (a foreground
                  program that ignores SIGHUP). 2.0 s is the session server's own stop limit with 30 panes
                  (gate_server_stop.py S5, where the same stop measured 0.75 s); the command adds one connection and
                  its wait for the socket, which polls, so the limit is kept and the 5 s wait of the command is never
                  reached on a sound build.
  C4 stop-none    no server at the socket: `server stop` prints exactly "No session server is running." and exits 0
                  within 1.0 s.
  C5 status       a server with 3 tabs: `server status` exits 0 within 1.0 s, and its output holds the version, the
                  server's process ID (the v3 hello's server_pid) and the pane count 3, each as a whole word (the
                  version's own text left out before the numbers are looked for). After `server stop`: `server
                  status` prints exactly "No session server is running." and exits 3.
  C6 reset        a server with 2 tabs: `server reset` prints exactly "Session server reset (version V). Its shells
                  were ended." (V the version) and exits 0 within 10 s; the old server is gone; the socket answers a v3 hello with a
                  server_pid other than the old one, whose /proc exe is the same file as the command's; neither old
                  pane's shell process is alive; `server status` then names the new process ID and V. Correction,
                  made 2026-12-17 as C8's was: this compared tab IDs, which every server numbers from t1, and the
                  restore after a reset brings the layout and the saved text back by design, so neither tab IDs nor
                  old output can tell; the old shells' processes can.
  C7 refused      a server with 1 tab running the shell: from inside that pane (the program the pane runs, which the
                  server counts as an agent, not the owner) both `boltty-cli server stop` (BOLTTY_SOCKET from the
                  pane's environment) and a raw v3 `server_stop` request on BOLTTY_SOCKET are refused: the command
                  exits non-zero and the request's reply has "ok": false. 2 s later the server is the same process
                  and its socket answers.
  C8 reconnect    one window (side_window.SideWindow) on its own server with 1 tab: `server reset` on the window's
                  socket; within 10 s the socket's server_pid is new, the window process still runs, the landmark
                  window-notice has a non-empty "text", the server lists at least one tab, no tab's screen or
                  scrollback holds OLD42PANE (printed by the old pane's shell before the restart with
                  `echo OLD$((40+2))PANE`, so only its output holds it), and a side-tab row is drawn.
                  Correction, made before the gate was proven: this first compared tab IDs (the new server must
                  not list the old tab's ID), which was worked out wrong, since every server numbers its tabs
                  from t1; the marker is the sign that the old pane is gone.
  C9 ask-first    one window with 2 tabs (2 shells). The palette (Ctrl+Shift+P, "reset session server" typed, Return
                  on the first row "Reset session server…"): within 3 s the landmark close-question shows with
                  "text" exactly "This ends 2 shells and agents." and buttons "Keep it" and "Reset server" in group
                  close-question;
                  Escape: within 2 s close-question is gone, and 2 s later the server_pid is the same, both tabs are
                  there and the window runs. Then the same for "stop session server" ("Stop session server"), kept
                  with Return (the keyboard starts on Keep it): the same results (its buttons "Keep it" only checked).
  C9b restart-keeps  right after C9, in the same window: the palette's "Restart session server" (typed "restart
                  session server") shows no close-question within 2 s; within 10 s the window-notice "text" is exactly
                  "Session server restarted (version V). 2 shells kept running.", and then the server_pid and the tab
                  IDs are the ones from before.
  C10 app-menu    the window's app menu (the "Boltty menu" button) lists menu-items "Restart session server",
                  "Reset session server…" and "Stop session server".
  C11 names-every-shell  two windows on one server: the first with 2 tabs, one running `sleep 600`, the second with 1 tab
                  running `sleep 600`. In the first window "Reset session server…" and "Stop session server" from the
                  palette end all 3 shells, so each asks with the close-question "text" exactly "This ends 3 shells and
                  agents." and one entry of "rows" per shell, in the words of "Stop server on HOST" (W18 in
                  scripts/remote/gate_remote_window.py): "bash · at its prompt" and twice "sleep · running for "
                  and a time. Escape keeps the server, its 3 tabs and both windows. (2.6.5 fails it: it counts the
                  first window's 2 shells and lists none.)

Since 2.5 `server restart` hands the server over and keeps its shells (scripts/instances/gate_restart_handover.py);
`server reset` is what restart was before, so C6 and C8 run it, with their expected results unchanged otherwise.

Planted faults (BOLTTY_CONTROL_FAULT in the command and in the server and window it starts), each with the checks it
must fail:
  stop-skips-wait            `server stop` prints and exits without waiting for the socket to go          C1 C2 C3
  status-none-exit-0         `server status` with no server exits 0 instead of 3                         C5
  restart-keeps-server       `server reset` prints its line but leaves the old server running            C6 C8
  stop-op-for-anyone         server_stop is carried out for a client that is not the owner               C7
  window-no-reconnect        a window whose server was reset does not reconnect                          C8
  palette-no-ask             the reset and stop entries act at once, without the question               C9 (C9b)
  palette-restart-resets     the palette's Restart session server resets (asks, then ends the shells)  C9b
  question-counts-window     the questions count and list this window's shells only                     C11 (and W18)

(C9b) fails as well under palette-no-ask: C9's Stop then stops the server at once.

Prints one "PASS Cn name" or "FAIL Cn name: why" line per check, then PASS (exit 0) or FAIL (exit 1).
"""

from __future__ import annotations

import base64
import os
import re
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
sys.path.insert(0, str(REPO / "scripts"))
from boltty_config_xml import mark_logo_shown
from boltty_gate_app import render_env, server_binary
from chrome_harness import Conn, Fail, private_folder, until
from side_window import SideWindow

ARGS = sys.argv[1:]


def arg(name: str, default: str | None = None) -> str | None:
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(
    arg(
        "--app",
        os.environ.get("BOLTTY_BIN", str(REPO / "target/release/boltty")),
    )
).resolve()
FAULT = arg("--fault")
ONLY = set((arg("--only") or "").split(",")) - {""}
KEEP = "--keep" in ARGS

NAMES = {
    "C1": "stop-0",
    "C2": "stop-1",
    "C3": "stop-30",
    "C4": "stop-none",
    "C5": "status",
    "C6": "reset",
    "C7": "refused",
    "C8": "reconnect",
    "C9": "ask-first",
    "C9b": "restart-keeps",
    "C10": "app-menu",
    "C11": "names-every-shell",
}
FAULTS = (
    "stop-skips-wait",
    "status-none-exit-0",
    "restart-keeps-server",
    "stop-op-for-anyone",
    "window-no-reconnect",
    "palette-no-ask",
    "palette-restart-resets",
    "question-counts-window",
)
STOPPED = "Session server stopped."
NONE = "No session server is running."
STOP_LIMIT = 2.0
QUICK = 1.0
RESTART_LIMIT = 10.0
MARK_TYPED = "OLD$((40+2))PANE"
MARK_SHOWN = "OLD42PANE"
SETTINGS = {
    "tab_style": "vertical",
    "tools_panel": "off",
    "command_input": "classic",
    "restore_layout": False,
    "new_window_panes": 1,
    "animations": False,
    "cursor_blink": "off",
}
results: dict[str, bool] = {}


def report(number: str, wrong: list[str], note: str = "") -> None:
    results[number] = not wrong
    if wrong:
        print(f"FAIL {number} {NAMES[number]}: {'; '.join(wrong[:6])}", flush=True)
    else:
        print(f"PASS {number} {NAMES[number]}{': ' + note if note else ''}", flush=True)


def stopped(error: BaseException) -> str:
    frame = (
        traceback.extract_tb(error.__traceback__)[-1] if error.__traceback__ else None
    )
    where = f" at {Path(frame.filename).name}:{frame.lineno}" if frame else ""
    return f"stopped: {error!r}{where}"


def wanted(number: str) -> bool:
    return not ONLY or number in ONLY


# ---------------------------------------------------------------- processes and servers


def alive(pid: int) -> bool:
    try:
        status = Path(f"/proc/{pid}/status").read_text()
    except OSError:
        return False
    return "State:\tZ" not in status and "State:\tX" not in status


def gone(pid: int, sock: Path) -> bool:
    return not alive(pid) and not sock.exists()


def children(pid: int) -> list[tuple[int, str]]:
    """(pid, command line) of every process whose parent is `pid`."""
    found = []
    for entry in Path("/proc").iterdir():
        if not entry.name.isdigit():
            continue
        try:
            stat = (entry / "stat").read_text()
            argv = (
                (entry / "cmdline")
                .read_bytes()
                .replace(b"\0", b" ")
                .decode(errors="replace")
                .strip()
            )
        except OSError:
            continue
        if int(stat[stat.rindex(")") + 2 :].split()[1]) == pid:
            found.append((int(entry.name), argv))
    return found


def scratch_env(work: Path) -> dict[str, str]:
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


class Server:
    """A session server of the gate's own, on a private socket."""

    def __init__(self, work: Path) -> None:
        self.work, self.env, self.sock = work, scratch_env(work), work / "server.sock"
        self.process = subprocess.Popen(
            [str(Path(APP).with_name("boltty-server")), "--server", "--socket", str(self.sock)],
            env=self.env,
            cwd=str(work / "home"),
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=(work / "server.err").open("wb"),
        )
        until(
            lambda: self.sock.exists() and self.process.poll() is None,
            "the server's socket",
            20,
        )
        self.owner = owner_of(self.sock)
        # The started process is the server's reaper; the server is the process hello names.
        self.pid = int(self.owner.call(3, "hello")["server_pid"])

    def shell_tab(self) -> tuple[str, int]:
        """A tab running the shell; (tab, the shell's process ID), found by its program among the server's children
        (the server is a child subreaper, so other adopted processes are its children too)."""
        before = {pid for pid, _ in children(self.pid)}
        shell = self.owner.call(3, "shell_defaults")["argv"]
        tab = self.owner.call(1, "open_tab", allow_agent=False)["tab_id"]
        self.owner.call(1, "run", tab_id=tab, argv=shell, cwd=str(self.work / "home"))
        new = until(
            lambda: [
                p
                for p, argv in children(self.pid)
                if p not in before and argv.split(" ")[0] == shell[0]
            ],
            "the tab's shell",
            10,
        )
        return tab, new[0]

    def type_into(self, tab: str, text: str) -> None:
        self.owner.call(
            3, "input", tab_id=tab, data=base64.b64encode(text.encode()).decode()
        )

    def kill(self) -> None:
        reaper = self.process.pid
        for pid in [self.pid, *(p for p, _ in children(self.pid)), reaper, *(p for p, _ in children(reaper))]:
            try:
                os.kill(pid, signal.SIGKILL)
            except OSError:
                pass
        if self.process.poll() is None:
            self.process.wait()


def owner_of(sock: Path) -> Conn:
    owner = Conn(sock)
    owner.call(3, "auth", token=Path(str(sock) + ".owner").read_text().strip())
    return owner


def hello_pid(sock: Path) -> int | None:
    try:
        return Conn(sock).call(3, "hello").get("server_pid")
    except (OSError, Fail, ValueError):
        return None


def tab_ids(sock: Path) -> list[str]:
    tabs = owner_of(sock).call(1, "list_tabs")["tabs"]
    return [t.get("tab_id", t.get("id")) if isinstance(t, dict) else t for t in tabs]


def command(
    env: dict[str, str], *words: str, timeout: float = 15.0
) -> tuple[int, str, float]:
    """`boltty-cli server WORDS...`: (exit code, stdout and stderr, seconds taken)."""
    began = time.monotonic()
    done = subprocess.run(
        [str(Path(APP).with_name("boltty-cli")), "server", *words],
        env=env,
        capture_output=True,
        text=True,
        timeout=timeout,
        check=False,
    )
    return (
        done.returncode,
        (done.stdout + done.stderr).strip(),
        time.monotonic() - began,
    )


def version() -> str:
    said = subprocess.run(
        [str(APP), "--version"], capture_output=True, text=True, check=False
    ).stdout.split()
    return said[-1] if said else ""


# ---------------------------------------------------------------- the command checks


def check_stop(number: str, work: Path, shells: int, ignoring: int) -> None:
    server = None
    try:
        server = Server(work)
        for n in range(shells):
            tab, _ = server.shell_tab()
            if n < ignoring:
                time.sleep(0.3)
                server.type_into(tab, f"trap '' HUP; exec sleep {3001 + n}\n")
        time.sleep(1.5 if shells else 0.5)
        code, said, took = command(server.env, "stop", "--socket", str(server.sock))
        wrong = []
        if said != STOPPED or code != 0:
            wrong.append(f"exit {code}, said {said!r} (want exit 0, {STOPPED!r})")
        if took > STOP_LIMIT:
            wrong.append(f"took {took:.2f} s, want at most {STOP_LIMIT}")
        if not gone(server.pid, server.sock):
            wrong.append(
                f"when it returned, the server process alive {alive(server.pid)}, socket there {server.sock.exists()}"
            )
        report(number, wrong, f"{shells} panes: stopped in {took:.2f} s")
    except (Fail, OSError, KeyError, ValueError, subprocess.TimeoutExpired) as error:
        report(number, [stopped(error)])
    finally:
        if server is not None:
            server.kill()


def check_stop_none(work: Path) -> None:
    try:
        env = scratch_env(work)
        code, said, took = command(env, "stop", "--socket", str(work / "none.sock"))
        wrong = []
        if said != NONE or code != 0:
            wrong.append(f"exit {code}, said {said!r} (want exit 0, {NONE!r})")
        if took > QUICK:
            wrong.append(f"took {took:.2f} s, want at most {QUICK}")
        report("C4", wrong, f"answered in {took:.2f} s")
    except (Fail, OSError, subprocess.TimeoutExpired) as error:
        report("C4", [stopped(error)])


def check_status(work: Path) -> None:
    server = None
    try:
        server = Server(work)
        for _ in range(3):
            server.shell_tab()
        want = version()
        code, said, took = command(server.env, "status", "--socket", str(server.sock))
        wrong = []
        rest = said.replace(want, " ") if want else said
        if code != 0 or took > QUICK:
            wrong.append(
                f"running: exit {code} after {took:.2f} s (want 0 within {QUICK} s)"
            )
        if not want or want not in said:
            wrong.append(f"running: {said!r} does not name the version {want!r}")
        for label, value in (("process ID", server.pid), ("pane count", 3)):
            if not re.search(rf"\b{value}\b", rest):
                wrong.append(f"running: {said!r} does not name the {label} {value}")
        command(server.env, "stop", "--socket", str(server.sock))
        until(lambda: gone(server.pid, server.sock), "the server gone after stop", 5)
        code, said, _ = command(server.env, "status", "--socket", str(server.sock))
        if code != 3 or said != NONE:
            wrong.append(f"stopped: exit {code}, said {said!r} (want exit 3, {NONE!r})")
        report("C5", wrong)
    except (Fail, OSError, KeyError, ValueError, subprocess.TimeoutExpired) as error:
        report("C5", [stopped(error)])
    finally:
        if server is not None:
            server.kill()


def check_restart(work: Path) -> None:
    server = None
    new_pid = None
    try:
        server = Server(work)
        old_shells = [server.shell_tab()[1] for _ in range(2)]
        want = version()
        code, said, took = command(server.env, "reset", "--socket", str(server.sock))
        wrong = []
        line = f"Session server reset (version {want}). Its shells were ended."
        if said != line or code != 0:
            wrong.append(f"exit {code}, said {said!r} (want exit 0, {line!r})")
        if took > RESTART_LIMIT:
            wrong.append(f"took {took:.2f} s, want at most {RESTART_LIMIT}")
        if alive(server.pid):
            wrong.append("the old server still runs")
        new_pid = hello_pid(server.sock)
        if new_pid is None or new_pid == server.pid:
            wrong.append(
                f"the socket's server_pid is {new_pid}, want a new one (old {server.pid})"
            )
        else:
            try:
                same = os.path.samefile(f"/proc/{new_pid}/exe", server_binary(APP))
            except OSError:
                same = False
            if not same:
                wrong.append(
                    f"the new server {new_pid} runs another program than {server_binary(APP)}"
                )
            kept = [pid for pid in old_shells if alive(pid)]
            if kept:
                wrong.append(f"the old panes' shells {kept} still run after the reset")
            code, said, _ = command(server.env, "status", "--socket", str(server.sock))
            if code != 0 or not re.search(rf"\b{new_pid}\b", said) or want not in said:
                wrong.append(f"status after the restart: exit {code}, {said!r}")
        report(
            "C6", wrong, f"reset in {took:.2f} s, server {server.pid} -> {new_pid}"
        )
    except (Fail, OSError, KeyError, ValueError, subprocess.TimeoutExpired) as error:
        report("C6", [stopped(error)])
    finally:
        if server is not None:
            server.kill()
        if new_pid and alive(new_pid):
            os.kill(new_pid, signal.SIGKILL)


PANE_PROBE = r"""
import json, os, socket, subprocess, sys
done = subprocess.run([sys.argv[1], "server", "stop"], capture_output=True, text=True)
print("COMMAND", done.returncode)
s = socket.socket(socket.AF_UNIX)
s.connect(os.environ["BOLTTY_SOCKET"])
s.sendall((json.dumps({"v": 3, "id": "1", "op": "server_stop"}) + "\n").encode())
reply = json.loads(s.makefile().readline())
print("RAW", "ok" if reply.get("ok") else "refused")
"""


def check_refused(work: Path) -> None:
    server = None
    try:
        server = Server(work)
        tab = server.owner.call(1, "open_tab", allow_agent=True)["tab_id"]
        probe = work / "home" / "probe.py"
        probe.write_text(PANE_PROBE, encoding="utf-8")
        result = server.owner.call(
            1,
            "run",
            tab_id=tab,
            argv=[sys.executable, str(probe), str(APP)],
            cwd=str(work / "home"),
        )
        command_id = result["command_id"]
        text = ""
        deadline = time.monotonic() + 15
        while time.monotonic() < deadline and "RAW " not in text:
            time.sleep(0.2)
            if not alive(server.pid):
                break
            try:
                reply = server.owner.call(
                    1,
                    "get_output",
                    tab_id=tab,
                    command_id=command_id,
                    offset=0,
                    limit=65536,
                    encoding="base64",
                )
            except (Fail, OSError):
                break
            text = base64.b64decode(reply.get("data", "")).decode(errors="replace")
        time.sleep(2)
        wrong = []
        command_exit = re.search(r"COMMAND (-?\d+)", text)
        if not command_exit or command_exit.group(1) == "0":
            wrong.append(
                f"`server stop` from the pane: {command_exit.group(0) if command_exit else 'no result'}"
            )
        if "RAW refused" not in text:
            raw = re.search(r"RAW \w+", text)
            wrong.append(
                f"the raw server_stop from the pane: {raw.group(0) if raw else 'no reply'}"
            )
        if not alive(server.pid) or hello_pid(server.sock) != server.pid:
            wrong.append("the server did not keep running")
        report("C7", wrong, "both refused; the server keeps running")
    except (Fail, OSError, KeyError, ValueError) as error:
        report("C7", [stopped(error)])
    finally:
        if server is not None:
            server.kill()


# ---------------------------------------------------------------- the window checks


def all_controls(win: SideWindow) -> list[dict]:
    """The controls of the latest line of every screen in the record."""
    latest: dict[str, dict] = {}
    for line in win.records():
        if line.get("record") == "screen":
            latest[line.get("screen")] = line
    return [c for line in latest.values() for c in line.get("controls", [])]


def landmark(win: SideWindow, name: str) -> dict:
    line = win.landmark_lines(name).get(0) or {}
    return line if any(line.get("box") or [0, 0, 0, 0]) else {}


def window_socket(win: SideWindow) -> Path:
    return win.work / "window.sock"


def window_env(win: SideWindow) -> dict[str, str]:
    return {k: v for k, v in win.env.items() if k != "DISPLAY"}


def check_reconnect(work: Path) -> None:
    win = None
    new_server = None
    try:
        win = SideWindow(work, APP, SETTINGS, fault=FAULT)
        until(lambda: win.screen("main-window"), "the window draws", 20)
        sock = window_socket(win)
        old_pid = hello_pid(sock)
        # The marker is printed by the old pane's shell; the typed line holds MARK_TYPED, never MARK_SHOWN.
        win.send(0, f"echo {MARK_TYPED}\n")
        until(
            lambda: win.text_count(MARK_SHOWN) >= 1,
            "the old pane prints its marker",
            10,
        )
        code, said, _ = command(window_env(win), "reset", "--socket", str(sock))
        wrong = []
        if code != 0:
            wrong.append(f"`server reset` exited {code}: {said!r}")
        deadline = time.monotonic() + RESTART_LIMIT
        state = {}
        while time.monotonic() < deadline:
            new_pid = hello_pid(sock)
            try:
                tabs = tab_ids(sock) if new_pid else []
            except (Fail, OSError, KeyError):
                tabs = []
            try:
                marked = marker_panes(sock, tabs) if tabs else []
            except (Fail, OSError, KeyError):
                marked = ["(screen unreadable)"]
            notice = (landmark(win, "window-notice") or {}).get("text") or ""
            drawn = bool(win.rows())
            state = {
                "pid": new_pid,
                "tabs": tabs,
                "marked": marked,
                "notice": notice,
                "drawn": drawn,
            }
            if (
                new_pid
                and new_pid != old_pid
                and tabs
                and not marked
                and notice
                and drawn
            ):
                break
            time.sleep(0.25)
        if win.process.poll() is not None:
            wrong.append("the window exited")
        if not state.get("pid") or state["pid"] == old_pid:
            wrong.append(f"the socket's server_pid {state.get('pid')}, old {old_pid}")
        if not state.get("tabs"):
            wrong.append("the new server lists no tab")
        if state.get("marked"):
            wrong.append(
                f"the old pane's marker {MARK_SHOWN!r} shows in {state['marked']} after the restart"
            )
        if not state.get("notice"):
            wrong.append("no window-notice text after the restart")
        if not state.get("drawn"):
            wrong.append("no side-tab row drawn after the restart")
        report("C8", wrong, f"notice {state.get('notice')!r}")
        new_server = state.get("pid")
    except (Fail, OSError, KeyError, ValueError, subprocess.TimeoutExpired) as error:
        report("C8", [stopped(error)])
    finally:
        if win is not None:
            new_server = new_server or hello_pid(window_socket(win))
            win.close()
        if new_server and alive(new_server):
            os.kill(new_server, signal.SIGKILL)


def marker_panes(sock: Path, tabs: list[str]) -> list[str]:
    """The tabs of the server at `sock` whose screen or scrollback holds MARK_SHOWN."""
    owner = owner_of(sock)
    found = []
    for tab in tabs:
        screen = owner.call(4, "screen", tab_id=tab, history_offset=0, history_limit=64)
        lines = screen.get("history", {}).get("lines", []) + screen.get("lines", [])
        text = "\n".join(
            line if isinstance(line, str) else line.get("text", "") for line in lines
        )
        if MARK_SHOWN in text:
            found.append(tab)
    return found


def palette_pick(win: SideWindow, words: str, label: str) -> None:
    win.key("ctrl+shift+p")
    until(lambda: win.screen("palette") is not None, "the palette opens", 5)
    win.type(words)
    rows = lambda: [
        c.get("label")
        for c in (win.screen("palette") or {}).get("controls", [])
        if c.get("kind") == "palette-row"
    ]
    until(
        lambda: rows() and rows()[0] == label, f"the palette's first row {label!r}", 5
    )
    win.key("Return")


def asks_and_keeps(win: SideWindow, words: str, label: str, keep_key: str, go: str | None = None) -> list[str]:
    sock = window_socket(win)
    pid, tabs = hello_pid(sock), tab_ids(sock)
    palette_pick(win, words, label)
    wrong = []
    want = "This ends 2 shells and agents."
    try:
        until(
            lambda: landmark(win, "close-question").get("text") == want,
            "the question",
            3,
        )
    except Fail:
        wrong.append(
            f"{label}: close-question {landmark(win, 'close-question')!r}, want text {want!r}"
        )
    keep = [
        c
        for c in all_controls(win)
        if c.get("group") == "close-question" and c.get("label") == "Keep it"
    ]
    if not keep and not wrong:
        wrong.append(f"{label}: no Keep it button in the question")
    if go and not wrong and not any(
        c.get("group") == "close-question" and c.get("label") == go for c in all_controls(win)
    ):
        wrong.append(f"{label}: no {go} button in the question")
    win.key(keep_key)
    try:
        until(lambda: not landmark(win, "close-question"), "the question gone", 2)
    except Fail:
        wrong.append(f"{label}: the question still shows after {keep_key}")
    time.sleep(2)
    if (
        hello_pid(sock) != pid
        or tab_ids(sock) != tabs
        or win.process.poll() is not None
    ):
        wrong.append(
            f"{label}: after {keep_key} the server is {hello_pid(sock)} (was {pid}), tabs {tab_ids(sock)}"
        )
    return wrong


def restart_keeps(win: SideWindow) -> None:
    """C9b: the palette's Restart hands the server over: no question, the restarted notice, same pid and tabs."""
    sock = window_socket(win)
    pid, tabs = hello_pid(sock), tab_ids(sock)
    want = f"Session server restarted (version {version()}). 2 shells kept running."
    palette_pick(win, "restart session server", "Restart session server")
    wrong = []
    deadline = time.monotonic() + 2
    while time.monotonic() < deadline:
        if landmark(win, "close-question"):
            wrong.append(f"a close-question showed: {landmark(win, 'close-question')!r}")
            win.key("Escape")
            break
        time.sleep(0.1)
    if not wrong:
        try:
            until(lambda: landmark(win, "window-notice").get("text") == want, "the restarted notice", 10)
        except Fail:
            wrong.append(f"window-notice {landmark(win, 'window-notice').get('text')!r}, want {want!r}")
    if hello_pid(sock) != pid or tab_ids(sock) != tabs:
        wrong.append(f"the server is {hello_pid(sock)} (was {pid}), tabs {tab_ids(sock)} (were {tabs})")
    report("C9b", wrong, "handed over, shells kept")


def check_ask_first(work: Path) -> None:
    win = None
    try:
        win = SideWindow(work, APP, SETTINGS, fault=FAULT)
        until(lambda: win.screen("main-window"), "the window draws", 20)
        win.new_tab()
        win.focus_window()
        win.away()
        if wanted("C10"):
            menu_check(win)
        if wanted("C9"):
            wrong = asks_and_keeps(
                win, "reset session server", "Reset session server\u2026", "Escape", "Reset server"
            )
            wrong += asks_and_keeps(
                win, "stop session server", "Stop session server", "Return"
            )
            report("C9", wrong, "both asked; Escape and Return kept everything")
        if wanted("C9b"):
            restart_keeps(win)
    except (Fail, OSError, KeyError, ValueError) as error:
        for number in ("C9", "C9b", "C10"):
            if wanted(number) and number not in results:
                report(number, [stopped(error)])
    finally:
        if win is not None:
            win.close()


def names_every_shell(work: Path) -> None:
    """C11: the questions that end the server name the shells of every window on it."""
    win, other, wrong = None, None, []
    try:
        win = SideWindow(work, APP, SETTINGS, fault=FAULT)
        until(lambda: win.screen("main-window"), "the window draws", 20)
        win.new_tab()
        sock = window_socket(win)
        mine = set(tab_ids(sock))
        env = {**win.env, "BOLTTY_CONTROL_RECORD": str(work / "second.jsonl")}
        env.pop("BOLTTY_FRAME_TRACE", None)
        other = subprocess.Popen(
            [str(APP), "--socket", str(sock), "--config", str(win.config_path)],
            env=env,
            cwd=str(win.work / "home"),
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        theirs = until(lambda: set(tab_ids(sock)) - mine, "the second window's own tab", 20)
        time.sleep(3)
        busy = [max(mine), *theirs]
        owner = owner_of(sock)
        for tab in busy:
            owner.call(3, "input", tab_id=tab, data=base64.b64encode(b"sleep 600\n").decode())
        time.sleep(2)
        pid, tabs = hello_pid(sock), sorted(tab_ids(sock))
        if len(tabs) != 3:
            raise Fail(f"the server holds {tabs}, want 3 tabs")
        for words, label in (
            ("reset session server", "Reset session server\u2026"),
            ("stop session server", "Stop session server"),
        ):
            win.x("windowraise", win.wid)
            win.focus_window()
            palette_pick(win, words, label)
            until(lambda: landmark(win, "close-question"), f"{label}: the question", 3)
            said = landmark(win, "close-question")
            rows = sorted(said.get("rows") or [])
            if said.get("text") != "This ends 3 shells and agents.":
                wrong.append(f"{label}: {said.get('text')!r}, want 'This ends 3 shells and agents.'")
            running = [row for row in rows if row.startswith("sleep \u00b7 running for ")]
            if len(rows) != 3 or len(running) != 2 or "bash \u00b7 at its prompt" not in rows:
                wrong.append(f"{label}: rows {rows}, want one bash at its prompt and two running sleep")
            win.key("Escape")
            until(lambda: not landmark(win, "close-question"), f"{label}: the question gone", 2)
        time.sleep(2)
        if hello_pid(sock) != pid or sorted(tab_ids(sock)) != tabs:
            wrong.append(f"after Escape the server is {hello_pid(sock)} (was {pid}), tabs {tab_ids(sock)}")
        if win.process.poll() is not None or other.poll() is not None:
            wrong.append("a window ended")
        report("C11", wrong, "every shell counted and listed")
    except (Fail, OSError, KeyError, ValueError) as error:
        report("C11", [*wrong, stopped(error)])
    finally:
        if other is not None and other.poll() is None:
            other.terminate()
            other.wait(timeout=10)
        if win is not None:
            win.close()


def menu_check(win: SideWindow) -> None:
    button = next(
        (c for c in all_controls(win) if c.get("label") == "Boltty menu"), None
    )
    if button is None:
        report("C10", ['no "Boltty menu" control'])
        return
    win.click_box(button["box"])
    items = []
    deadline = time.monotonic() + 2
    while time.monotonic() < deadline:
        items = [
            c.get("label")
            for c in all_controls(win)
            if c.get("kind") == "menu-item" and c.get("group") == "app-menu"
        ]
        if len(items) >= 3:
            break
        time.sleep(0.1)
    win.key("Escape")
    time.sleep(0.5)
    missing = [
        label
        for label in ("Restart session server", "Reset session server\u2026", "Stop session server")
        if label not in items
    ]
    report("C10", [f"the app menu {items} lacks {missing}"] if missing else [])


# ---------------------------------------------------------------- main


def main() -> int:
    if unknown := [number for number in sorted(ONLY) if number not in NAMES]:
        print(f"no such check: {', '.join(unknown)}; the checks are {', '.join(NAMES)}", file=sys.stderr)
        return 2
    if FAULT and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    if not APP.is_file():
        print(f"FAIL: no window binary at {APP}")
        return 2
    plan = [
        ("C1", lambda w: check_stop("C1", w, 0, 0)),
        ("C2", lambda w: check_stop("C2", w, 1, 0)),
        ("C3", lambda w: check_stop("C3", w, 30, 10)),
        ("C4", check_stop_none),
        ("C5", check_status),
        ("C6", check_restart),
        ("C7", check_refused),
        ("C8", check_reconnect),
    ]
    for number, run in plan:
        if wanted(number):
            work = Path(tempfile.mkdtemp(prefix="boltty-srvcmd-"))
            try:
                private_folder(work)
                run(work)
            finally:
                if not KEEP:
                    shutil.rmtree(work, ignore_errors=True)
    if wanted("C9") or wanted("C9b") or wanted("C10"):
        work = Path(tempfile.mkdtemp(prefix="boltty-srvcmd-"))
        try:
            private_folder(work)
            check_ask_first(work)
        finally:
            if not KEEP:
                shutil.rmtree(work, ignore_errors=True)
    if wanted("C11"):
        work = Path(tempfile.mkdtemp(prefix="boltty-srvcmd-"))
        try:
            private_folder(work)
            names_every_shell(work)
        finally:
            if not KEEP:
                shutil.rmtree(work, ignore_errors=True)
    chosen = [n for n in NAMES if wanted(n)]
    for number in chosen:
        if number not in results:
            report(number, ["not reached"])
    passed = all(results[n] for n in chosen)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
