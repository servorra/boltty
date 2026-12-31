"""Shared harness for Boltty's multi-window gates.

Provides isolated session servers (`WindowServer`), raw JSON-line socket clients (`RawConn`), multi-window Xvfb
management (`WindowRig`, reusing `SideWindow` / `PaneWindow` and `mini_wm.py` on displays 300 to 399), and the
`Suite` runner used by `gate_windows_server.py`, `gate_windows_ui.py`, and `gate_window_drag.py`.
"""

from __future__ import annotations

import argparse
import atexit
import base64
import copy
import ctypes
import json
import os
import shutil
import signal
import socket
import subprocess
import sys
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any, Self

HERE = Path(__file__).resolve().parent
SCRIPTS = HERE.parent
REPO = SCRIPTS.parent
for _folder in (SCRIPTS, SCRIPTS / "window-chrome", SCRIPTS / "side-tabs", SCRIPTS / "sessions"):
    if str(_folder) not in sys.path:
        sys.path.insert(0, str(_folder))

import boltty_gate_app
from boltty_gate_app import pin_binaries
from chrome_harness import Fail, until
from gate_processes import end_processes_under, processes_under
from gate_work import work_folder
from pane_gate_kit import PaneWindow

# Gate displays stay in 300..399 so they never collide with desktop displays or older harnesses.
boltty_gate_app.DISPLAY_FIRST, boltty_gate_app.DISPLAY_LAST = 300, 399

MINI_WM = SCRIPTS / "help-window" / "mini_wm.py"
MAIN_SCREEN = "main-window"
HISTORY_PAGE = 500

PANE_CLIENT_SCRIPT = '''#!/usr/bin/env python3
"""Runs scripted JSON-line requests from inside a Boltty pane."""
import json, os, socket, sys

out_path = sys.argv[1]
requests = json.loads(sys.argv[2])
sock_path = sys.argv[3] if len(sys.argv) > 3 else os.environ.get("BOLTTY_SOCKET", "")
replies = []
try:
    s = socket.socket(socket.AF_UNIX)
    s.settimeout(10)
    s.connect(sock_path)
    reader = s.makefile("rb")
    for idx, req in enumerate(requests, 1):
        msg = dict(req)
        msg.setdefault("id", str(idx))
        s.sendall((json.dumps(msg) + "\\n").encode())
        raw = reader.readline(4 << 20)
        if not raw:
            replies.append("eof")
            break
        replies.append(raw.decode(errors="replace").strip())
    s.close()
except OSError as exc:
    replies.append(f"error: {exc}")
with open(out_path, "w", encoding="utf-8") as fh:
    for line in replies:
        fh.write(line + "\\n")
    fh.write("done\\n")
'''


def need(value: Any, why: str) -> Any:
    if not value:
        raise Fail(why)
    return value


def wait(predicate: Callable[[], Any], seconds: float = 5.0, step: float = 0.05) -> Any:
    deadline = time.monotonic() + seconds
    while True:
        result = predicate()
        if result or time.monotonic() >= deadline:
            return result
        time.sleep(step)


def error_of(reply: dict[str, Any]) -> tuple[str, str] | None:
    if reply.get("ok") is True:
        return None
    err = reply.get("error") or {}
    return str(err.get("code", "")), str(err.get("message", ""))


def socket_id(path: str | Path) -> str:
    """FNV-1a 64 hash of the socket path bytes, matching boltty-state restore folder naming."""
    value = 0xCBF29CE484222325
    for byte in str(path).encode():
        value = ((value ^ byte) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return f"{value:016x}"


def proc_alive(pid: int | str) -> bool:
    try:
        os.kill(int(pid), 0)
    except OSError:
        return False
    stat = Path(f"/proc/{pid}/stat")
    if not stat.exists():
        return False
    text = stat.read_text(encoding="utf-8", errors="replace")
    close = text.rfind(")")
    if close == -1:
        return False
    fields = text[close + 2 :].split()
    return bool(fields) and fields[0] != "Z"


def drawn(line: dict[str, Any] | None) -> bool:
    return bool(line) and line.get("box") not in (None, [0, 0, 0, 0])


def send_wm_delete(display_name: str, wid: int | str) -> None:
    """Sends a real X11 WM_DELETE_WINDOW ClientMessage to `wid`."""
    x11 = ctypes.CDLL("libX11.so.6")
    x11.XOpenDisplay.restype = ctypes.c_void_p
    x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
    x11.XInternAtom.restype = ctypes.c_ulong
    x11.XInternAtom.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_int]

    class ClientMessage(ctypes.Structure):
        _fields_ = [
            ("type", ctypes.c_int),
            ("serial", ctypes.c_ulong),
            ("send_event", ctypes.c_int),
            ("display", ctypes.c_void_p),
            ("window", ctypes.c_ulong),
            ("message_type", ctypes.c_ulong),
            ("format", ctypes.c_int),
            ("data", ctypes.c_long * 5),
        ]

    class Event(ctypes.Union):
        _fields_ = [("client", ClientMessage), ("pad", ctypes.c_long * 24)]

    x11.XSendEvent.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_int, ctypes.c_long, ctypes.POINTER(Event)]
    x11.XSync.argtypes = [ctypes.c_void_p, ctypes.c_int]
    x11.XCloseDisplay.argtypes = [ctypes.c_void_p]

    display = x11.XOpenDisplay(display_name.encode())
    if not display:
        raise Fail(f"cannot open X display {display_name}")
    try:
        protocols = x11.XInternAtom(display, b"WM_PROTOCOLS", 0)
        delete = x11.XInternAtom(display, b"WM_DELETE_WINDOW", 0)
        ev = Event()
        ev.client.type = 33
        ev.client.window = int(wid)
        ev.client.message_type = protocols
        ev.client.format = 32
        ev.client.data[0] = delete
        ev.client.data[1] = 0
        x11.XSendEvent(display, int(wid), 0, 0, ctypes.byref(ev))
        x11.XSync(display, 0)
    finally:
        x11.XCloseDisplay(display)


class RawConn:
    """Unix socket client for Boltty's JSON-line RPC protocol."""

    def __init__(self, path: str | Path, timeout: float = 15.0) -> None:
        self.path = Path(path)
        self.stream = socket.socket(socket.AF_UNIX)
        self.stream.settimeout(timeout)
        self.stream.connect(str(self.path))
        self.reader = self.stream.makefile("rb")
        self.seq = 0

    def exchange(self, version: int, op: str, **arguments: Any) -> dict[str, Any]:
        self.seq += 1
        message = {"v": version, "id": str(self.seq), "op": op, **arguments}
        self.stream.sendall((json.dumps(message) + "\n").encode())
        raw = self.reader.readline(4 << 20)
        if not raw:
            raise Fail(f"RPC {op}: connection closed")
        return json.loads(raw)

    def call(self, version: int, op: str, **arguments: Any) -> dict[str, Any]:
        reply = self.exchange(version, op, **arguments)
        if reply.get("ok") is not True:
            err = reply.get("error") or {}
            raise Fail(f"RPC {op}: {err.get('code')}: {err.get('message')}")
        return reply["result"]

    def auth(self, token: str) -> dict[str, Any]:
        return self.call(3, "auth", token=token)

    def close(self) -> None:
        try:
            self.reader.close()
        finally:
            self.stream.close()


def server_arguments(program: Path) -> list[str]:
    return [] if program.name == "boltty-server" else ["--server"]


def resolve_programs(args: argparse.Namespace, pin_dir: Path) -> tuple[Path, Path, Path]:
    """Resolves and pins (boltty, boltty-server, boltty-cli) into `pin_dir`."""
    app_src = Path(args.app or os.environ.get("BOLTTY_BIN") or (REPO / "target/release/boltty")).resolve()
    need(app_src.is_file(), f"window binary not found: {app_src}")
    server_src = Path(args.server).resolve() if getattr(args, "server", None) else app_src.with_name("boltty-server")
    if not server_src.is_file():
        server_src = app_src
    cli_src = Path(args.cli).resolve() if getattr(args, "cli", None) else app_src.with_name("boltty-cli")
    if not cli_src.is_file():
        cli_src = app_src

    to_pin: list[Path] = [app_src]
    if server_src.name != app_src.name and server_src.parent != app_src.parent:
        to_pin.append(server_src)
    if cli_src.name not in {p.name for p in to_pin} and cli_src.parent != app_src.parent:
        to_pin.append(cli_src)
    pin_binaries(to_pin, pin_dir)
    app = (pin_dir / app_src.name).resolve()
    server = (pin_dir / "boltty-server").resolve() if (pin_dir / "boltty-server").is_file() else app
    cli = (pin_dir / "boltty-cli").resolve() if (pin_dir / "boltty-cli").is_file() else app
    return app, server, cli


class WindowServer:
    """Private headless boltty-server with isolated HOME, XDG folders, config and CLI helper."""

    def __init__(
        self,
        server_bin: Path,
        cli_bin: Path,
        work: Path,
        fault: str | None = None,
        config: dict[str, Any] | None = None,
        sock_name: str = "s.sock",
        instance: str | None = None,
        extra_env: dict[str, str] | None = None,
    ) -> None:
        self.server_bin = server_bin
        self.cli_bin = cli_bin
        self.work = work
        self.work.mkdir(parents=True, mode=0o700, exist_ok=True)
        self.work.chmod(0o700)
        self.home = work / "home"
        for sub in ("home", "config/boltty", "data", "state", "cache", "run", "run/boltty"):
            folder = work / sub
            folder.mkdir(parents=True, mode=0o700, exist_ok=True)
            folder.chmod(0o700)
        if instance == "main":
            self.sock = work / "run/boltty/server.sock"
        elif instance:
            self.sock = work / "run/boltty" / f"instance-{instance}.sock"
        else:
            self.sock = work / sock_name
        self.config_path = work / "config/boltty/config.json"
        self.config_path.write_text(json.dumps({"post_ai": False, **(config or {})}), encoding="utf-8")
        (self.home / ".bashrc").write_text("unset PROMPT_COMMAND\nPS1='$ '\n", encoding="utf-8")
        client_script = self.home / "pane_client.py"
        client_script.write_text(PANE_CLIENT_SCRIPT, encoding="utf-8")
        client_script.chmod(0o755)
        self.env = {
            k: v
            for k, v in os.environ.items()
            if not k.startswith(("XDG_", "BOLTTY", "WAYLAND", "DISPLAY", "DBUS", "GIT_"))
        }
        self.env.update(
            HOME=str(self.home),
            SHELL="/bin/bash",
            TZ="UTC",
            XDG_CONFIG_HOME=str(work / "config"),
            XDG_DATA_HOME=str(work / "data"),
            XDG_STATE_HOME=str(work / "state"),
            XDG_CACHE_HOME=str(work / "cache"),
            XDG_RUNTIME_DIR=str(work / "run"),
            GIT_CONFIG_NOSYSTEM="1",
            GIT_CONFIG_GLOBAL=os.devnull,
        )
        if fault:
            self.env["BOLTTY_CONTROL_FAULT"] = fault
            self.env["BOLTTY_GATE_FAULT"] = fault
        self.env.update(extra_env or {})
        self.errors = work / "server.err"
        self.conns: list[RawConn] = []
        self.process: subprocess.Popen[bytes] | None = None
        self.owner: RawConn | None = None
        self.pid = 0
        self.token = ""
        self.instance = instance
        self.start_server()

    def start_server(self) -> None:
        argv = [str(self.server_bin), *server_arguments(self.server_bin), "--config", str(self.config_path)]
        if self.instance:
            argv += ["--instance", self.instance]
        else:
            argv += ["--socket", str(self.sock)]
        self.process = subprocess.Popen(
            argv,
            env=self.env,
            cwd=str(self.home),
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=self.errors.open("ab"),
            start_new_session=True,
        )
        token_path = Path(f"{self.sock}.owner")
        until(
            lambda: (self.process is not None and self.process.poll() is not None)
            or (self.sock.exists() and token_path.exists()),
            "session server starts",
            20,
        )
        need(
            self.process.poll() is None,
            f"server exited: {self.errors.read_text(errors='replace')[-300:]}",
        )
        self.token = token_path.read_text(encoding="utf-8").strip()
        self.owner = self.connect(owner=True)
        hello = self.owner.call(3, "hello")
        self.pid = int(hello["server_pid"])

    def connect(self, owner: bool = True, timeout: float = 15.0) -> RawConn:
        conn = RawConn(self.sock, timeout=timeout)
        self.conns.append(conn)
        if owner:
            conn.auth(self.token)
        return conn

    def window_conn(self, client_id: str, window: str = "new") -> tuple[RawConn, dict[str, Any]]:
        conn = self.connect(owner=True)
        reply = conn.exchange(3, "hello", client=client_id, window=window)
        return conn, reply

    def open_window(self, client_id: str, window: str = "new") -> tuple[RawConn, str]:
        conn, reply = self.window_conn(client_id, window=window)
        err = error_of(reply)
        if err is not None:
            raise Fail(f"hello window={window!r} refused: {err[0]}: {err[1]}")
        result = reply["result"]
        wid = result.get("window")
        need(isinstance(wid, str) and wid, f"hello did not return a window id: {result}")
        return conn, wid

    def require_window_groups(self) -> dict[str, Any]:
        assert self.owner is not None
        hello = self.owner.call(3, "hello")
        need(hello.get("window_groups") is True, "server hello does not advertise window_groups=true")
        return hello

    def open_tab(
        self,
        conn: RawConn | None = None,
        name: str | None = None,
        cwd: str | Path | None = None,
        argv: list[str] | None = None,
        rows: int = 24,
        cols: int = 80,
    ) -> str:
        target = conn or self.owner
        assert target is not None
        tab_id = target.call(1, "open_tab", rows=rows, cols=cols, allow_agent=True)["tab_id"]
        target.call(1, "run", tab_id=tab_id, argv=argv or ["bash", "-i"], cwd=str(cwd or self.home))
        if name:
            target.call(3, "tab_rename", tab_id=tab_id, name=name)
        return tab_id

    def send(self, tab_id: str, text: str) -> None:
        assert self.owner is not None
        self.owner.call(3, "input", tab_id=tab_id, data=base64.b64encode(text.encode()).decode())

    def pid_of(self, tab_id: str) -> int:
        marker = self.home / f".pid-{tab_id}-{time.monotonic_ns()}"
        marker.unlink(missing_ok=True)
        self.send(tab_id, f"echo $$ > {marker}\n")
        until(lambda: marker.exists() and marker.read_text(encoding="utf-8").strip().isdigit(), f"pid of {tab_id}", 10)
        return int(marker.read_text(encoding="utf-8").strip())

    def screen(self, tab_id: str) -> str:
        assert self.owner is not None
        return "\n".join(str(line) for line in self.owner.call(4, "screen", tab_id=tab_id).get("lines", []))

    def history_and_screen(self, tab_id: str) -> list[str]:
        assert self.owner is not None
        lines: list[str] = []
        offset = 0
        while True:
            page = self.owner.call(3, "history", tab_id=tab_id, offset=offset, limit=HISTORY_PAGE)
            got = page.get("lines") or []
            lines.extend(line if isinstance(line, str) else str(line.get("text", "")) for line in got)
            offset += len(got)
            if not got or not page.get("has_more", len(got) == HISTORY_PAGE):
                break
        lines.extend(str(line) for line in self.owner.call(4, "screen", tab_id=tab_id).get("lines", []))
        return lines

    def cli(self, *args: str, timeout: float = 20.0, use_socket: bool = True) -> subprocess.CompletedProcess[str]:
        cmd = [str(self.cli_bin)]
        if use_socket and not self.instance:
            cmd += ["--socket", str(self.sock)]
        elif self.instance:
            cmd += ["--instance", self.instance]
        cmd.extend(args)
        return subprocess.run(
            cmd,
            env=self.env,
            cwd=str(self.home),
            capture_output=True,
            text=True,
            timeout=timeout,
            check=False,
        )

    def pane_requests(
        self,
        requests: list[dict[str, Any]],
        conn: RawConn | None = None,
        sock_override: Path | None = None,
        name: str = "pane",
    ) -> list[dict[str, Any] | str]:
        out = self.home / f"{name}-{time.monotonic_ns()}.out"
        argv = ["python3", str(self.home / "pane_client.py"), str(out), json.dumps(requests)]
        if sock_override is not None:
            argv.append(str(sock_override))
        self.open_tab(conn=conn, argv=argv)
        until(lambda: out.exists() and out.read_text(encoding="utf-8").endswith("done\n"), f"{name} finishes", 20)
        lines = out.read_text(encoding="utf-8").splitlines()[:-1]
        return [json.loads(line) if line.startswith("{") else line for line in lines]

    def restore_folder(self) -> Path:
        return self.work / "state/boltty/restore" / socket_id(self.sock)

    def kill_for_reboot(self) -> None:
        self._close_conns()
        if self.process is not None and self.process.poll() is None:
            # A reboot: nothing gets to save. The server goes first, by the pid its hello named, with SIGKILL (a
            # SIGTERM, to it or through its reaper, is a clean stop that saves the layout after the pane programs
            # ended), then the spawned process (the reaper, or the server itself), and only then the pane programs.
            if self.pid and self.pid != self.process.pid:
                try:
                    os.kill(self.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                until(lambda: not proc_alive(self.pid), f"server pid {self.pid} ends after SIGKILL", 10)
            self.process.kill()
            self.process.wait(timeout=10)
            end_processes_under([self.work])
        self.sock.unlink(missing_ok=True)
        Path(f"{self.sock}.lock").unlink(missing_ok=True)
        Path(f"{self.sock}.owner").unlink(missing_ok=True)

    def _close_conns(self) -> None:
        for conn in self.conns:
            try:
                conn.close()
            except OSError:
                pass
        self.conns.clear()
        self.owner = None

    def close(self) -> None:
        self._close_conns()
        if self.process is not None:
            try:
                end_processes_under([self.work])
            except OSError:
                pass
            if self.process.poll() is None:
                self.process.terminate()
                try:
                    self.process.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    self.process.kill()
                    self.process.wait(timeout=5)
            self.process = None


class WindowHandle:
    """Thin view over one running Boltty window process and its BOLTTY_CONTROL_RECORD file."""

    def __init__(
        self,
        env: dict[str, str],
        record_path: Path,
        process: subprocess.Popen[bytes] | None,
        wid: str,
        owner: RawConn | None = None,
    ) -> None:
        self.env = env
        self.record_path = record_path
        self.process = process
        self.wid = wid
        self.owner = owner
        self._parsed: list[dict[str, Any]] = []
        self._offset = 0
        self._partial = b""

    def records(self) -> list[dict[str, Any]]:
        if not self.record_path.exists():
            return self._parsed
        with self.record_path.open("rb") as fh:
            fh.seek(self._offset)
            chunk = fh.read()
            self._offset += len(chunk)
        if chunk:
            lines = (self._partial + chunk).split(b"\n")
            self._partial = lines.pop()
            for raw in lines:
                if raw.strip():
                    self._parsed.append(json.loads(raw))
        return self._parsed

    def screen(self, name: str) -> dict[str, Any] | None:
        found = None
        for line in self.records():
            if line.get("record") == "screen" and line.get("screen") == name:
                found = line
        return found

    def controls(self, screen_name: str = MAIN_SCREEN) -> list[dict[str, Any]]:
        scr = self.screen(screen_name)
        return scr.get("controls", []) if scr else []

    def landmark_lines(self, name: str) -> dict[int, dict[str, Any]]:
        latest: dict[int, dict[str, Any]] = {}
        for line in self.records():
            if line.get("record") == "landmark" and line.get("name") == name:
                latest[int(line.get("index", 0))] = line
        return latest

    def landmark(self, name: str, index: int = 0) -> dict[str, Any] | None:
        return self.landmark_lines(name).get(index)

    def session_window(self) -> dict[str, Any] | None:
        found = None
        for line in self.records():
            if line.get("record") == "session-window":
                found = line
        return found

    def side_rows(self) -> list[dict[str, Any]]:
        rows = [row for _, row in sorted(self.landmark_lines("side-tab-row").items()) if drawn(row)]
        rows.sort(key=lambda r: (r["box"][1], r["box"][0]))
        return rows

    def side_groups(self) -> list[dict[str, Any]]:
        groups = [grp for _, grp in sorted(self.landmark_lines("side-tab-group").items()) if drawn(grp)]
        groups.sort(key=lambda g: (g["box"][1], g["box"][0]))
        return groups

    def x(self, *args: str) -> str:
        reply = subprocess.run(
            ["xdotool", *args],
            env=self.env,
            capture_output=True,
            text=True,
            check=False,
        )
        return reply.stdout

    def focus(self) -> None:
        self.x("windowactivate", "--sync", self.wid)
        self.x("windowfocus", "--sync", self.wid)
        time.sleep(0.15)

    def key(self, chord: str) -> None:
        self.focus()
        self.x("key", "--clearmodifiers", chord)
        time.sleep(0.25)

    def click_box(self, box: list[int], button: int = 1) -> None:
        self.focus()
        x, y, w, h = box
        self.x("mousemove", "--window", self.wid, "--sync", str(int(x + w / 2)), str(int(y + h / 2)))
        time.sleep(0.1)
        self.x("click", str(button))
        time.sleep(0.25)

    def wm_close(self) -> None:
        send_wm_delete(self.env["DISPLAY"], self.wid)

    def alive(self) -> bool:
        if self.process is not None:
            return self.process.poll() is None
        out = self.x("getwindowgeometry", self.wid)
        return "Window" in out


class WindowRig:
    """Multi-window Xvfb rig with mini_wm.py on displays 300..399."""

    def __init__(
        self,
        work: Path,
        app: Path,
        config: dict[str, Any] | None = None,
        fault: str | None = None,
        keep: bool = False,
        extra_env: dict[str, str] | None = None,
        screen: str = "2500x1000",
    ) -> None:
        self.work = work
        self.app = app
        self.fault = fault
        self.keep = keep
        base_config: dict[str, Any] = {
            "tab_style": "vertical",
            "tab_groups": "project",
            "tools_panel": "off",
            "new_window_panes": 1,
            "restore_layout": False,
            "animations": False,
            "cursor_blink": "off",
            "ask_before_closing": False,
        }
        base_config.update(config or {})
        self.win = PaneWindow(
            work,
            app,
            config=base_config,
            fault=fault,
            keep=keep,
            extra_env=extra_env,
        )
        # Widen the Xvfb screen when running side by side.
        self.wm_log = self.win.work / "wm.log"
        self.wm = subprocess.Popen(
            [sys.executable, "-I", str(MINI_WM), str(self.wm_log)],
            env=self.win.env,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        need(wait(lambda: self.wm_log.exists() and "ready" in self.wm_log.read_text(encoding="utf-8"), 5), "mini_wm")
        self.sock = self.win.work / "window.sock"
        self.token = Path(f"{self.sock}.owner").read_text(encoding="utf-8").strip()
        self.owner = RawConn(self.sock)
        self.owner.auth(self.token)
        self.extra_procs: list[subprocess.Popen[bytes]] = []
        self.primary = WindowHandle(self.win.env, self.win.record_path, self.win.process, self.win.wid, self.owner)
        self.primary.focus()
        self._screen = screen

    def spawn_window(
        self,
        name: str = "b",
        size: str = "800x600",
        pos: tuple[int, int] = (1220, 0),
        extra_args: list[str] | None = None,
        sock_override: Path | None = None,
    ) -> WindowHandle:
        rec = self.win.work / f"controls-{name}.jsonl"
        env = dict(
            self.win.env,
            BOLTTY_CONTROL_RECORD=str(rec),
            BOLTTY_FRAME_TRACE=str(self.win.work / f"frames-{name}.csv"),
        )
        sock = sock_override or self.sock
        cmd = [
            str(self.app),
            "--socket",
            str(sock),
            "--config",
            str(self.win.config_path),
            "--size",
            size,
            *(extra_args or ()),
        ]
        proc = subprocess.Popen(
            cmd,
            env=env,
            cwd=str(self.win.home),
            stdout=subprocess.DEVNULL,
            stderr=(self.win.work / f"window-{name}.err").open("wb"),
        )
        self.extra_procs.append(proc)
        self.win.procs.append(proc)

        def find_wid() -> str | None:
            if proc.poll() is not None:
                err = (self.win.work / f"window-{name}.err").read_text(errors="replace")[-300:]
                raise Fail(f"window {name} exited early: {err}")
            out = subprocess.run(
                ["xdotool", "search", "--onlyvisible", "--pid", str(proc.pid)],
                env=env,
                capture_output=True,
                text=True,
                check=False,
            ).stdout.split()
            return out[0] if out else None

        wid = need(wait(find_wid, 25), f"window {name} maps")
        handle = WindowHandle(env, rec, proc, wid, self.owner)
        handle.x("windowmove", "--sync", wid, str(pos[0]), str(pos[1]))
        need(wait(lambda: handle.screen(MAIN_SCREEN), 15), f"window {name} draws")
        handle.focus()
        return handle

    def child_records(self, base: Path | None = None) -> list[Path]:
        root = base or self.win.record_path
        prefix = root.name + "."
        return sorted(p for p in root.parent.iterdir() if p.name.startswith(prefix) and p.name[len(prefix) :].isdigit())

    def visible_windows(self) -> list[str]:
        return subprocess.run(
            ["xdotool", "search", "--onlyvisible", "--name", "."],
            env=self.win.env,
            capture_output=True,
            text=True,
            check=False,
        ).stdout.split()

    def close(self) -> None:
        try:
            self.owner.close()
        except OSError:
            pass
        if self.wm.poll() is None:
            self.wm.terminate()
            try:
                self.wm.wait(timeout=5)
            except subprocess.TimeoutExpired:
                self.wm.kill()
        self.win.close()

    def __enter__(self) -> Self:
        return self

    def __exit__(self, *_: object) -> bool:
        self.close()
        return False


def make_parser(description: str, default_order: tuple[str, ...]) -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=description)
    parser.add_argument("--app", help="Path to boltty window binary (default: $BOLTTY_BIN or target/release/boltty)")
    parser.add_argument("--server", help="Path to boltty-server binary (default: sibling of --app)")
    parser.add_argument("--cli", help="Path to boltty-cli binary (default: sibling of --app)")
    parser.add_argument("--old-server", help="Path to a pinned 2.3/2.4 boltty-server for compatibility checks")
    parser.add_argument("--old-window", help="Path to a pinned 2.3/2.4 boltty window for compatibility checks")
    parser.add_argument("--fault", help="Planted fault name (BOLTTY_CONTROL_FAULT)")
    parser.add_argument("--only", default=",".join(default_order), help="Comma-separated check ids to run")
    parser.add_argument("--keep", action="store_true", help="Keep the gate work folder after exit")
    parser.add_argument("--manual-ok", action="store_true", help="Allow SKIP/MANUAL results without failing exit code")
    return parser


class Suite:
    """Runs named checks, prints one PASS/FAIL/SKIP line per check, and summarizes at the end."""

    def __init__(
        self,
        gate_name: str,
        work_var: str,
        order: tuple[str, ...],
        names: dict[str, str],
        faults: dict[str, tuple[str, ...]],
        args: argparse.Namespace,
    ) -> None:
        self.gate_name = gate_name
        self.order = order
        self.names = names
        self.faults = faults
        self.args = args
        self.selected = [item.strip() for item in args.only.split(",") if item.strip()]
        if unknown := [item for item in self.selected if item not in order]:
            print(f"{gate_name}: no such check: {', '.join(unknown)}; the checks are {', '.join(order)}", file=sys.stderr)
            sys.exit(2)
        self.work = work_folder(work_var, gate_name)
        self.work.mkdir(parents=True, mode=0o700, exist_ok=True)
        self.work.chmod(0o700)
        # However the gate ends, by a signal too, nothing it started stays behind.
        atexit.register(end_processes_under, [self.work])
        signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
        self.results: dict[str, str] = {}
        self.failed_ids: list[str] = []
        self.skipped_ids: list[str] = []
        # True: a fault run says whether exactly the checks named for the fault failed, and fails as a good run would,
        # which is what gate-final.sh asks of a planted fault. Otherwise it passes when all of the named ones failed.
        self.exact_faults = False
        self.app, self.server, self.cli = resolve_programs(args, self.work / "bin")
        self.old_server = Path(args.old_server).resolve() if args.old_server else None
        self.old_window = Path(args.old_window).resolve() if args.old_window else None

    def check_folder(self, check_id: str) -> Path:
        folder = self.work / check_id.lower()
        folder.mkdir(parents=True, mode=0o700, exist_ok=True)
        folder.chmod(0o700)
        return folder

    def record(self, check_id: str, status: str, reason: str = "") -> None:
        self.results[check_id] = status
        label = self.names.get(check_id, check_id)
        if status == "PASS":
            print(f"PASS {check_id} {label}", flush=True)
        elif status == "SKIP":
            self.skipped_ids.append(check_id)
            print(f"SKIP {check_id} {label}: {reason}", flush=True)
        else:
            self.failed_ids.append(check_id)
            print(f"FAIL {check_id} {label}: {reason}", flush=True)

    def run_check(self, check_id: str, fn: Callable[[], None]) -> bool:
        if check_id not in self.selected:
            return True
        try:
            fn()
            self.record(check_id, "PASS")
            return True
        except SkipCheck as exc:
            self.record(check_id, "SKIP", str(exc))
            return False
        except Fail as exc:
            self.record(check_id, "FAIL", str(exc))
            return False
        except Exception as exc:  # noqa: BLE001
            self.record(check_id, "FAIL", f"{type(exc).__name__}: {exc}")
            return False

    def left_running(self) -> list[str]:
        """What is still alive below the gate's folder, by name; ended here, since each check ends its own."""
        # A window's last helpers can take a moment to follow it.
        wait(lambda: not processes_under([self.work]), 3)
        names = []
        for pid in processes_under([self.work]):
            try:
                names.append(f"{Path(f'/proc/{pid}/comm').read_text(encoding='utf-8').strip()} {pid}")
            except OSError:
                continue
        end_processes_under([self.work])
        return names

    def finish(self) -> int:
        if left := self.left_running():
            print(f"FAIL nothing-left: {len(left)} processes of the gate were still running: {left[:6]}", flush=True)
            print(f"{self.gate_name}: FAIL (processes left running)", flush=True)
        if not self.args.keep:
            shutil.rmtree(self.work, ignore_errors=True)
        if self.args.fault:
            print(f"fault run: failed checks {self.failed_ids}", flush=True)
            expected = self.faults.get(self.args.fault, ())
            ok = not left and bool(expected) and all(cid in self.failed_ids for cid in expected if cid in self.selected)
            if self.exact_faults:
                others = [cid for cid in self.failed_ids if cid not in expected]
                named = [cid for cid in expected if cid in self.selected]
                missed = [cid for cid in named if cid not in self.failed_ids]
                says = "caught by exactly its checks" if named else "failed none of these checks, which are not its own"
                if missed or others:
                    says = f"NOT caught exactly: did not fail {missed}, also failed {others}"
                print(f"{self.gate_name}: FAIL, fault {self.args.fault} {says}", flush=True)
                return 1
            print(f"{self.gate_name}: {'PASS' if ok else 'FAIL'}", flush=True)
            return 0 if ok else 1
        passed = not left and not self.failed_ids and (not self.skipped_ids or self.args.manual_ok)
        summary = "PASS" if passed else f"FAIL ({len(self.failed_ids)} failed, {len(self.skipped_ids)} skipped)"
        print(f"{self.gate_name}: {summary}", flush=True)
        return 0 if passed else 1


class SkipCheck(Exception):
    """Raised when a check cannot run on this host (missing optional prerequisite)."""


def copy_handle_for_child(parent: WindowHandle, record_path: Path, wid: str) -> WindowHandle:
    handle = copy.copy(parent)
    handle.record_path = record_path
    handle.process = None
    handle.wid = wid
    handle._parsed, handle._offset, handle._partial = [], 0, b""
    return handle
