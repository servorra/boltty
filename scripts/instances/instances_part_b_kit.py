"""Shared harness for the instance profile, restart handover and Settings > Servers gates.

Every run lives in a private scratch folder from gate_work.work_folder with isolated HOME, XDG folders, runtime
directory and Xvfb displays (300 to 399), so nothing touches the user's own Boltty server or display. Binaries are
copied side by side before any check starts so PATH always resolves to the pinned build.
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
import traceback
import xml.etree.ElementTree as ET
from collections.abc import Callable
from pathlib import Path
from typing import Any, Self
from xml.sax.saxutils import escape

HERE = Path(__file__).resolve().parent
SCRIPTS = HERE.parent
REPO = SCRIPTS.parent
for _folder in (HERE, SCRIPTS, SCRIPTS / "window-chrome", SCRIPTS / "side-tabs", SCRIPTS / "sessions"):
    if str(_folder) not in sys.path:
        sys.path.insert(0, str(_folder))

import boltty_config_xml
import boltty_gate_app
import chrome_harness
import gate_work
from boltty_config_xml import mark_logo_shown
from boltty_gate_app import clean_up_on_exit, closed, pin_binaries, render_env, start_xvfb
from chrome_harness import Conn, Fail, until
from pane_gate_kit import Expect, need, short, shown, take_lock, wait

try:
    import instance_kit as _instance_kit
except ImportError:
    _instance_kit = None

# Gate displays live in 300..399 so they stay clear of desktop displays and lower test ranges.
if _instance_kit is not None:
    _instance_kit.configure_displays()
else:
    boltty_gate_app.DISPLAY_FIRST = 300
    boltty_gate_app.DISPLAY_LAST = 399

SCREEN = "main-window"
LOGICAL_W, LOGICAL_H = chrome_harness.LOGICAL_W, chrome_harness.LOGICAL_H
STATE_FORMAT = 10

# Fixed contract strings shared across the instance profile, handover and Servers UI gates.
NAME_RULE_UI = (
    _instance_kit.INVALID_NAME_UI
    if _instance_kit is not None
    else "An instance name has 1 to 32 lower-case letters, digits and '-', and starts with a letter."
)
NAME_RULE_CLI = (
    _instance_kit.INVALID_NAME_CLI
    if _instance_kit is not None
    else "boltty-cli: an instance name has 1 to 32 lower-case letters, digits and '-', and starts with a letter"
)
CAP_TEXT_UI = "At most 16 instances."
CAP_TEXT_CLI = "at most 16 instances"
OWNER_NOTE_TEXT = (
    "Restart keeps the shells running. Reset\u2026 ends them and starts afresh. Stopping a server ends its shells too."
)
REMOVE_MAIN_FOOTER = "main cannot be removed."
RESET_STOPPED_FOOTER = "Nothing to reset: it is stopped."
MAX_TERMINALS_ERR = "Terminals at most takes a number from 8 to 256."
REMOTE_LOCAL_REASON = "Not for a remote host yet"
UNIT_MAIN_REFUSAL = (
    _instance_kit.MAIN_TEMPLATE_REFUSED if _instance_kit is not None else "main runs as boltty-server.service"
)

PANE_CLIENT_SCRIPT = r'''#!/usr/bin/python3
"""Sends JSON requests from argv[2] to $BOLTTY_SOCKET and writes replies to argv[1]."""
import json, os, socket, sys
out = open(sys.argv[1], "w", encoding="utf-8")
s = socket.socket(socket.AF_UNIX)
s.connect(os.environ["BOLTTY_SOCKET"])
reader = s.makefile("rb")
for n, request in enumerate(json.loads(sys.argv[2])):
    request = dict(request, id=str(n))
    s.sendall((json.dumps(request) + "\n").encode())
    line = reader.readline(64 << 20)
    out.write(line.decode("utf-8", "replace").strip() + "\n")
    out.flush()
out.write("done\n")
'''


def light_refusal(name: str) -> str:
    if _instance_kit is not None:
        return _instance_kit.light_refusal(name)
    return (
        f"This server is a Light instance ({name}): the agent API and AI help are off. "
        "Settings > Servers changes its profile."
    )


def light_reason(name: str) -> str:
    if _instance_kit is not None:
        return _instance_kit.light_reason(name)
    return f"Off on the Light server {name}"


def ai_help_light_note(name: str) -> str:
    return f"Off on the Light server {name}. Changes here apply to Full servers."


def agents_light_note(name: str) -> str:
    return f"Off on the Light server {name}. Settings > Servers changes its profile."


def duplicate_name_ui(name: str) -> str:
    return f"There is already a server named {name}."


def remove_panes_footer(name: str) -> str:
    return f"Stop it first: boltty-cli --instance {name} server stop"


def restart_refusal_hint(name: str) -> str:
    if _instance_kit is not None:
        return _instance_kit.restart_hint(name)
    if name == "main":
        return "To end the shells and start afresh: boltty-cli server reset"
    return f"To end the shells and start afresh: boltty-cli --instance {name} server reset"


def keep_off_restart_hint(name: str) -> str:
    if name == "main":
        return "To go ahead: boltty-cli server restart --end-shells"
    return f"To go ahead: boltty-cli --instance {name} server restart --end-shells"


class Manual(Exception):
    """A check that needs an explicit flag (such as --systemd) to run."""


def raw_call(conn: Conn, version: int, op: str, **arguments: Any) -> dict[str, Any]:
    """Sends one JSON-line request and returns the raw reply object."""
    conn.seq += 1
    message = dict(v=version, id=str(conn.seq), op=op, **arguments)
    conn.stream.sendall((json.dumps(message) + "\n").encode())
    line = conn.reader.readline(64 << 20)
    if not line:
        raise Fail(f"RPC {op}: connection closed")
    return json.loads(line)


def error_of(reply: dict[str, Any]) -> tuple[str, str] | None:
    if reply.get("ok") is True:
        return None
    error = reply.get("error") or {}
    return str(error.get("code", "")), str(error.get("message", ""))


def alive(pid: int | str) -> bool:
    try:
        stat = Path(f"/proc/{pid}/stat").read_text(encoding="utf-8")
    except OSError:
        return False
    return stat.rsplit(")", 1)[1].split()[0] != "Z"


def parent_of(pid: int | str) -> int | None:
    try:
        stat = Path(f"/proc/{pid}/stat").read_text(encoding="utf-8")
    except OSError:
        return None
    fields = stat.rsplit(")", 1)[1].split()
    return int(fields[1]) if len(fields) > 1 else None


def exe_inode(pid: int | str) -> int | None:
    try:
        return os.stat(f"/proc/{pid}/exe").st_ino
    except OSError:
        return None


def private_dir(path: Path) -> Path:
    path.mkdir(parents=True, exist_ok=True)
    subprocess.run(["chmod", "g-s,u=rwx,go=", str(path)], check=True)
    return path


def socket_path(runtime_dir: Path, name: str = "main") -> Path:
    """Socket path for `name`: $XDG_RUNTIME_DIR/boltty/server.sock for main, instance-NAME.sock for any other."""
    if _instance_kit is not None:
        class _RuntimePaths:
            def __init__(self, rdir: Path) -> None:
                self.runtime_dir = rdir

            boltty_runtime_dir = _instance_kit.Sandbox.boltty_runtime_dir

        return _instance_kit.Sandbox.socket_path(_RuntimePaths(runtime_dir), name)
    folder = runtime_dir / "boltty"
    if name == "main":
        return folder / "server.sock"
    return folder / f"instance-{name}.sock"


def logs_folder(state_dir: Path, name: str) -> Path:
    """Log folder for `name`: $XDG_STATE_HOME/boltty/logs/NAME/."""
    if _instance_kit is not None:
        class _StatePaths:
            def __init__(self, sdir: Path) -> None:
                self.state_home = sdir

        return _instance_kit.Sandbox.logs_folder(_StatePaths(state_dir), name)
    return state_dir / "boltty" / "logs" / name


def dump_config_xml(
    cfg: dict[str, Any],
    instances: list[dict[str, Any]] | None = None,
    ai_models: list[dict[str, Any]] | None = None,
    ask_ai: bool = False,
) -> str:
    """Renders config.xml including optional <instances> and <ai_models> sections."""
    base = dict(cfg)
    if not ask_ai and "post_ai" not in base and "ai_features_asked" not in base:
        base["post_ai"] = False
    lines = ["<?xml version=\"1.0\" encoding=\"UTF-8\"?>", "<boltty version=\"1\">"]
    for key, value in base.items():
        if key == "agents":
            parts = []
            for agent in value:
                inner = f"<name>{escape(str(agent['name']))}</name><command>{escape(str(agent['command']))}</command>"
                if agent.get("acp_command"):
                    inner += f"<acp_command>{escape(str(agent['acp_command']))}</acp_command>"
                parts.append(f"<agent>{inner}</agent>")
            lines.append("  <agents>" + "".join(parts) + "</agents>")
        elif key == "tools":
            lines.append("  <tools>" + "".join(f"<tool>{escape(str(t))}</tool>" for t in value) + "</tools>")
        elif isinstance(value, bool):
            lines.append(f"  <{key}>{'true' if value else 'false'}</{key}>")
        elif isinstance(value, (int, float)):
            lines.append(f"  <{key}>{value}</{key}>")
        else:
            lines.append(f"  <{key}>{escape(str(value))}</{key}>")
    if ai_models:
        parts = []
        for model in ai_models:
            inner = "".join(
                f"<{k}>{escape(str(v))}</{k}>" for k, v in model.items() if v is not None
            )
            parts.append(f"<ai_model>{inner}</ai_model>")
        lines.append("  <ai_models>" + "".join(parts) + "</ai_models>")
    if instances:
        lines.append("  <instances>")
        for inst in instances:
            name = escape(str(inst["name"]))
            profile = inst.get("profile")
            attrs = f' name="{name}"'
            if profile is not None:
                attrs += f' profile="{escape(str(profile))}"'
            inner: list[str] = []
            for field in ("log", "max_terminals", "keep_shells_on_upgrade", "restore_layout"):
                if field in inst and inst[field] is not None:
                    val = inst[field]
                    text = ("true" if val else "false") if isinstance(val, bool) else escape(str(val))
                    inner.append(f"      <{field}>{text}</{field}>")
            if inst.get("driven_from"):
                items = "".join(f"<instance>{escape(str(src))}</instance>" for src in inst["driven_from"])
                inner.append(f"      <driven_from>{items}</driven_from>")
            if inner:
                lines.append(f"    <instance{attrs}>")
                lines.extend(inner)
                lines.append("    </instance>")
            else:
                lines.append(f"    <instance{attrs}/>")
        lines.append("  </instances>")
    lines.append("</boltty>")
    return "\n".join(lines) + "\n"


def parse_instances_xml(path: Path) -> dict[str, dict[str, Any]]:
    """Reads <instances> from config.xml, keyed by instance name."""
    if not path.is_file():
        return {}
    try:
        root = ET.fromstring(path.read_text(encoding="utf-8"))
    except (OSError, ET.ParseError):
        return {}
    container = root.find("instances")
    if container is None:
        return {}
    out: dict[str, dict[str, Any]] = {}
    for elem in container.findall("instance"):
        name = (elem.attrib.get("name") or elem.findtext("name") or "").strip()
        if not name:
            continue
        entry: dict[str, Any] = {"name": name}
        profile = elem.attrib.get("profile") or elem.findtext("profile")
        if profile is not None:
            entry["profile"] = profile.strip()
        for child in elem:
            tag = child.tag
            if tag in ("name", "profile"):
                continue
            if tag == "driven_from":
                entry["driven_from"] = [(sub.text or "").strip() for sub in child if (sub.text or "").strip()]
            elif tag == "max_terminals":
                text = (child.text or "").strip()
                entry["max_terminals"] = int(text) if text.isdigit() else text
            elif tag in ("keep_shells_on_upgrade", "restore_layout"):
                text = (child.text or "").strip()
                entry[tag] = {"true": True, "false": False}.get(text, text)
            else:
                entry[tag] = (child.text or "").strip()
        out[name] = entry
    return out


def parse_top_xml(path: Path) -> dict[str, Any]:
    """Reads top-level scalar keys from config.xml."""
    return boltty_config_xml.load(path)


def snapshot_rows(conn: Conn, tab: str) -> list[str]:
    snap = conn.call(3, "snapshot", tab_id=tab)
    snap = snap.get("snapshot", snap) if isinstance(snap, dict) else {}
    cells, cols = snap.get("cells") or [], int(snap.get("cols") or 1)
    return ["".join(str(c.get("ch", " ")) for c in cells[r : r + cols]).rstrip() for r in range(0, len(cells), cols)]


def shell_pid(conn: Conn, home: Path, tab: str) -> str:
    marker = home / f"pid-{tab}"
    marker.unlink(missing_ok=True)
    conn.call(3, "input", tab_id=tab, data=base64.b64encode(f"echo $$ > {marker}\r".encode()).decode())
    until(lambda: marker.exists() and marker.read_text(encoding="utf-8").strip().isdigit(), f"{tab} writes pid", 10)
    return marker.read_text(encoding="utf-8").strip()


def reconnect(sock: Path, token: str, expect_pid: int | None = None, seconds: float = 10.0) -> Conn:
    """Reconnects as owner after a handover or restart."""
    deadline = time.monotonic() + seconds
    last_error = "no reply"
    while time.monotonic() < deadline:
        try:
            conn = Conn(sock)
            tok = Path(str(sock) + ".owner").read_text(encoding="utf-8").strip() if Path(str(sock) + ".owner").exists() else token
            conn.call(3, "auth", token=tok)
            hello = conn.call(3, "hello")
            if expect_pid is None or int(hello.get("server_pid", -1)) == expect_pid:
                return conn
            conn.stream.close()
        except Exception as error:  # noqa: BLE001
            last_error = str(error)
        time.sleep(0.1)
    raise Fail(f"could not reconnect to {sock} within {seconds} s ({last_error})")


def stage_fresh_binary(exe: Path) -> int:
    """Replaces `exe` with a fresh copy of itself (new inode), like a package upgrade."""
    staged = exe.with_name(f".staged-{os.getpid()}")
    shutil.copy2(exe, staged)
    os.replace(staged, exe)
    return exe.stat().st_ino


class InstanceEnv:
    """Isolated runtime environment for one check: HOME, XDG folders, config.xml, pinned bin dir, tracked processes."""

    def __init__(
        self,
        work: Path,
        bin_dir: Path,
        fault: str | None = None,
        config: dict[str, Any] | None = None,
        instances: list[dict[str, Any]] | None = None,
        ai_models: list[dict[str, Any]] | None = None,
        ask_ai: bool = False,
        extra_env: dict[str, str] | None = None,
        short_runtime: bool = False,
    ) -> None:
        self.work = private_dir(work)
        self.bin_dir = bin_dir
        self.fault = fault
        self.home = private_dir(work / "home")
        self.config_dir = private_dir(work / "config")
        private_dir(self.config_dir / "boltty")
        self.data_dir = private_dir(work / "data")
        self.state_dir = private_dir(work / "state")
        self.cache_dir = private_dir(work / "cache")
        # ssh's connection sockets live in $XDG_RUNTIME_DIR/boltty/ssh, and a remote window refuses a folder too long
        # for them; a check that connects over ssh gets a short runtime folder of its own, removed on close.
        self.short_runtime = Path(tempfile.mkdtemp(prefix="r", dir=os.environ.get("TMPDIR"))) if short_runtime else None
        self.runtime_dir = self.short_runtime or private_dir(work / "run")
        private_dir(self.home / "HIH")
        (self.home / ".bashrc").write_text("unset PROMPT_COMMAND\nPS1='$ '\ncd ~/HIH\n", encoding="utf-8")
        client = self.home / "client.py"
        client.write_text(PANE_CLIENT_SCRIPT, encoding="utf-8")
        client.chmod(0o755)
        if not ask_ai:
            mark_logo_shown(str(self.state_dir))
        self.config_path = self.config_dir / "boltty" / "config.xml"
        self.config_path.write_text(
            dump_config_xml(config or {}, instances=instances, ai_models=ai_models, ask_ai=ask_ai),
            encoding="utf-8",
        )
        env = {
            k: v
            for k, v in os.environ.items()
            if not k.startswith(
                ("XDG_", "BOLTTY", "WAYLAND", "DBUS", "GNOME", "GSETTINGS", "VTE", "DISPLAY", "GIT_")
            )
        }
        env.update(
            HOME=str(self.home),
            PATH=f"{bin_dir}:{self.home / 'bin'}:/usr/bin:/bin",
            SHELL="/bin/bash",
            TZ="UTC",
            XDG_CONFIG_HOME=str(self.config_dir),
            XDG_DATA_HOME=str(self.data_dir),
            XDG_STATE_HOME=str(self.state_dir),
            XDG_CACHE_HOME=str(self.cache_dir),
            XDG_RUNTIME_DIR=str(self.runtime_dir),
            GSETTINGS_BACKEND="memory",
            GIT_CONFIG_NOSYSTEM="1",
            GIT_CONFIG_GLOBAL=os.devnull,
        )
        if fault:
            env["BOLTTY_CONTROL_FAULT"] = fault
            env["BOLTTY_GATE_FAULT"] = fault
        if extra_env:
            env.update(extra_env)
        self.env = env
        self.procs: list[subprocess.Popen] = []
        self.conns: list[Conn] = []
        self.windows: list[InstanceWindow] = []
        clean_up_on_exit(self)

    @property
    def app(self) -> Path:
        return self.bin_dir / "boltty"

    @property
    def server_bin(self) -> Path:
        candidate = self.bin_dir / "boltty-server"
        return candidate if candidate.is_file() else self.app

    @property
    def cli_bin(self) -> Path:
        candidate = self.bin_dir / "boltty-cli"
        return candidate if candidate.is_file() else self.app

    def sock(self, name: str = "main") -> Path:
        return socket_path(self.runtime_dir, name)

    def logs_folder(self, name: str) -> Path:
        return logs_folder(self.state_dir, name)

    def cli(
        self,
        *args: str,
        instance: str | None = None,
        timeout: float = 30.0,
        input_text: str | None = None,
        extra_env: dict[str, str] | None = None,
    ) -> subprocess.CompletedProcess[str]:
        cmd = [str(self.cli_bin)]
        if instance is not None:
            cmd += ["--instance", instance]
        cmd += list(args)
        env = dict(self.env, **(extra_env or {}))
        return subprocess.run(
            cmd,
            env=env,
            cwd=str(self.home),
            input=input_text,
            capture_output=True,
            text=True,
            timeout=timeout,
            check=False,
        )

    def start_server(self, name: str = "main", extra_args: tuple[str, ...] = ()) -> tuple[subprocess.Popen, Conn, int]:
        """Starts boltty-server for `name` (using --instance NAME when name != 'main') and returns (proc, owner, pid)."""
        sock = self.sock(name)
        private_dir(sock.parent)
        cmd = [str(self.server_bin)]
        if self.server_bin.name != "boltty-server":
            cmd.append("--server")
        if name != "main":
            cmd += ["--instance", name]
        cmd += list(extra_args)
        err_file = self.work / f"server-{name}.err"
        proc = subprocess.Popen(
            cmd,
            env=self.env,
            cwd=str(self.home),
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=err_file.open("wb"),
            start_new_session=True,
        )
        self.procs.append(proc)
        token_path = Path(str(sock) + ".owner")
        until(lambda: proc.poll() is not None or (sock.exists() and token_path.exists()), f"server {name} starts", 20)
        if proc.poll() is not None:
            err = err_file.read_text(encoding="utf-8", errors="replace").strip()[-300:]
            raise Fail(f"server {name} exited ({proc.returncode}): {err}")
        conn = self.owner_conn(name)
        pid = int(conn.call(3, "hello")["server_pid"])
        return proc, conn, pid

    def owner_conn(self, name: str = "main") -> Conn:
        sock = self.sock(name)
        token_path = Path(str(sock) + ".owner")
        need(sock.exists() and token_path.exists(), f"no running server socket for {name} at {sock}")
        conn = Conn(sock)
        conn.call(3, "auth", token=token_path.read_text(encoding="utf-8").strip())
        self.conns.append(conn)
        return conn

    def agent_conn(self, name: str = "main") -> Conn:
        sock = self.sock(name)
        need(sock.exists(), f"no server socket for {name} at {sock}")
        conn = Conn(sock)
        self.conns.append(conn)
        return conn

    def open_shell(self, conn: Conn, allow_agent: bool = False, name: str | None = None) -> str:
        tab = conn.call(1, "open_tab", rows=24, cols=80, allow_agent=allow_agent)["tab_id"]
        conn.call(1, "run", tab_id=tab, argv=["/bin/bash", "-i"], cwd=str(self.home))
        if name:
            conn.call(3, "tab_rename", tab_id=tab, name=name)
        time.sleep(0.4)
        return tab

    def pane_client(
        self, conn: Conn, requests: list[dict[str, Any]], label: str = "client"
    ) -> list[dict[str, Any] | str]:
        out = self.home / f"{label}.out"
        out.unlink(missing_ok=True)
        tab = conn.call(1, "open_tab", rows=24, cols=80, allow_agent=False)["tab_id"]
        conn.call(
            1,
            "run",
            tab_id=tab,
            argv=[sys.executable, str(self.home / "client.py"), str(out), json.dumps(requests)],
            cwd=str(self.home),
        )
        until(lambda: out.exists() and out.read_text(encoding="utf-8").endswith("done\n"), f"{label} finishes", 25)
        return [
            json.loads(line) if line.startswith("{") else line
            for line in out.read_text(encoding="utf-8").splitlines()[:-1]
        ]

    def open_window(
        self,
        instance: str = "main",
        scale: float = 1.0,
        extra_args: tuple[str, ...] = (),
        extra_env: dict[str, str] | None = None,
        record_name: str | None = None,
    ) -> InstanceWindow:
        win = InstanceWindow(
            self,
            instance=instance,
            scale=scale,
            extra_args=extra_args,
            extra_env=extra_env,
            record_name=record_name,
        )
        self.windows.append(win)
        return win

    def close(self) -> None:
        closed(self)
        for win in list(self.windows):
            try:
                win.close()
            except OSError:
                continue
        self.windows.clear()
        for conn in self.conns:
            try:
                conn.stream.close()
            except OSError:
                continue
        self.conns.clear()
        # Stop any servers started under this work folder (including runtime sockets and inner --socket servers).
        socks = [*self.work.rglob("*.sock"), *(self.short_runtime.rglob("*.sock") if self.short_runtime else [])]
        for sock_file in socks:
            token_file = Path(str(sock_file) + ".owner")
            if not token_file.exists():
                continue
            try:
                c = Conn(sock_file)
                c.call(3, "auth", token=token_file.read_text(encoding="utf-8").strip())
                pid = int(c.call(3, "hello").get("server_pid", 0))
                c.stream.close()
                if pid > 1:
                    os.kill(pid, signal.SIGTERM)
            except (Fail, OSError, ValueError):
                continue
        for proc in reversed(self.procs):
            if proc.poll() is None:
                try:
                    os.killpg(proc.pid, signal.SIGTERM)
                except OSError:
                    try:
                        proc.terminate()
                    except OSError:
                        pass
                try:
                    proc.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    try:
                        os.killpg(proc.pid, signal.SIGKILL)
                    except OSError:
                        proc.kill()
                    proc.wait(timeout=5)
        self.procs.clear()
        if self.short_runtime:
            shutil.rmtree(self.short_runtime, ignore_errors=True)

    def __enter__(self) -> Self:
        return self

    def __exit__(self, *exc: object) -> bool:
        self.close()
        return False


class InstanceWindow:
    """A real boltty window connected to one instance on a private Xvfb (display 300+)."""

    def __init__(
        self,
        inst_env: InstanceEnv,
        instance: str = "main",
        scale: float = 1.0,
        extra_args: tuple[str, ...] = (),
        extra_env: dict[str, str] | None = None,
        record_name: str | None = None,
        launch: bool = True,
    ) -> None:
        self.inst_env = inst_env
        self.instance = instance
        self.scale = scale
        self.pw, self.ph = round(LOGICAL_W * scale), round(LOGICAL_H * scale)
        tag = record_name or f"{instance}-{len(inst_env.windows) + 1}"
        self.record_path = inst_env.work / f"controls-{tag}.jsonl"
        self.trace_path = inst_env.work / f"frames-{tag}.csv"
        self.error_file = inst_env.work / f"window-{tag}.err"
        self._parsed: list[dict[str, Any]] = []
        self._offset = 0
        self._partial = b""
        self.procs: list[subprocess.Popen] = []
        self.process: subprocess.Popen | None = None
        self.wid: str = ""
        self.display: str = ""
        xvfb, display = start_xvfb(f"{self.pw + 200}x{self.ph + 200}x24")
        self.procs.append(xvfb)
        self.display = display
        env = dict(inst_env.env)
        env.update(
            DISPLAY=display,
            GPUI_X11_SCALE_FACTOR=f"{scale:g}",
            LP_NUM_THREADS=os.environ.get("LP_NUM_THREADS", "8"),
            BOLTTY_CONTROL_RECORD=str(self.record_path),
            BOLTTY_FRAME_TRACE=str(self.trace_path),
        )
        render_env(env)
        if extra_env:
            env.update(extra_env)
        self.env = env
        if launch:
            cmd = [
                str(inst_env.app),
                "--config",
                str(inst_env.config_path),
                "--size",
                f"{LOGICAL_W}x{LOGICAL_H}",
            ]
            if instance != "main" and "--connect" not in extra_args:
                cmd += ["--instance", instance]
            cmd += list(extra_args)
            self.process = subprocess.Popen(
                cmd,
                env=env,
                cwd=str(inst_env.home),
                stdout=subprocess.DEVNULL,
                stderr=self.error_file.open("wb"),
            )
            self.procs.append(self.process)
            self._wait_window()

    def _wait_window(self) -> None:
        assert self.process is not None

        def found() -> str | None:
            if self.process and self.process.poll() is not None:
                err = self.error_file.read_text(encoding="utf-8", errors="replace").strip()[-400:]
                raise Fail(f"window exited ({self.process.returncode}): {err}")
            reply = subprocess.run(
                ["xdotool", "search", "--onlyvisible", "--pid", str(self.process.pid)],
                check=False,
                env=self.env,
                capture_output=True,
                text=True,
            )
            return next(iter(reply.stdout.split()), None)

        self.wid = need(wait(found, 40), "the window did not open within 40 s")
        self.x("windowsize", "--sync", self.wid, str(self.pw), str(self.ph))
        self.x("windowmove", "--sync", self.wid, "0", "0")
        need(wait(lambda: self.screen(SCREEN), 25), "the window did not draw main-window")
        time.sleep(0.8)
        self.focus_window()
        self.away()

    def attach_any_window(self, timeout: float = 30.0) -> None:
        """Waits for any visible window on this Xvfb (used when the window is launched from inside a pane)."""

        def found() -> str | None:
            reply = subprocess.run(
                ["xdotool", "search", "--onlyvisible", "--name", "."],
                check=False,
                env=self.env,
                capture_output=True,
                text=True,
            )
            return next(iter(reply.stdout.split()), None)

        self.wid = need(wait(found, timeout), f"no visible window appeared on {self.display}")
        self.x("windowsize", "--sync", self.wid, str(self.pw), str(self.ph))
        self.x("windowmove", "--sync", self.wid, "0", "0")
        need(wait(lambda: self.screen(SCREEN), 25), "the pane-launched window did not draw main-window")
        time.sleep(0.8)
        self.focus_window()
        self.away()

    def x(self, *args: str) -> str:
        reply = subprocess.run(["xdotool", *args], env=self.env, capture_output=True, text=True, check=False)
        return reply.stdout.strip()

    def window_title(self) -> str:
        return self.x("getwindowname", self.wid)

    def focus_window(self) -> None:
        if self.wid:
            self.x("windowfocus", "--sync", self.wid)

    def away(self) -> None:
        self.x("mousemove", "--sync", str(self.pw - 2), str(self.ph - 2))

    def move(self, x: int, y: int) -> None:
        self.x("mousemove", "--sync", str(int(x)), str(int(y)))

    def click_box(self, box: list[int]) -> None:
        x, y, w, h = box
        self.move(x + w // 2, y + h // 2)
        time.sleep(0.15)
        self.x("click", "1")
        time.sleep(0.45)

    def click_control(self, control: dict[str, Any]) -> None:
        self.click_box(control["box"])

    def key(self, chord: str) -> None:
        self.focus_window()
        self.x("key", "--clearmodifiers", chord)
        time.sleep(0.3)

    def type(self, text: str) -> None:
        self.focus_window()
        self.x("type", "--clearmodifiers", "--delay", "25", text)
        time.sleep(0.3)

    def wheel(self, x: int, y: int, clicks: int = 2, down: bool = True) -> None:
        self.move(x, y)
        button = "5" if down else "4"
        for _ in range(clicks):
            self.x("click", button)
            time.sleep(0.05)

    def records(self) -> list[dict[str, Any]]:
        if not self.record_path.exists():
            return self._parsed
        with self.record_path.open("rb") as stream:
            stream.seek(self._offset)
            chunk = stream.read()
            self._offset = stream.tell()
        if chunk:
            data = self._partial + chunk
            parts = data.split(b"\n")
            self._partial = parts[-1]
            for raw in parts[:-1]:
                if not raw.strip():
                    continue
                try:
                    self._parsed.append(json.loads(raw.decode("utf-8")))
                except ValueError:
                    continue
        return self._parsed

    def screen(self, name: str = SCREEN) -> dict[str, Any] | None:
        for line in reversed(self.records()):
            if line.get("record") == "screen" and line.get("screen") == name:
                return line
        return None

    def controls(
        self,
        screen: str = SCREEN,
        group: str | None = None,
        label: str | None = None,
        kind: str | None = None,
    ) -> list[dict[str, Any]]:
        line = self.screen(screen) or {}
        return [
            c
            for c in line.get("controls", [])
            if (group is None or c.get("group") == group)
            and (label is None or c.get("label") == label)
            and (kind is None or c.get("kind") == kind)
        ]

    def control(
        self,
        label: str,
        screen: str = SCREEN,
        group: str | None = None,
        kind: str | None = None,
    ) -> dict[str, Any] | None:
        return next(iter(self.controls(screen=screen, group=group, label=label, kind=kind)), None)

    def landmark_lines(self, name: str) -> dict[int, dict[str, Any]]:
        found: dict[int, dict[str, Any]] = {}
        for line in self.records():
            if line.get("record") == "landmark" and line.get("name") == name:
                found[int(line.get("index", 0))] = line
        return found

    def line_of(self, name: str, index: int = 0) -> dict[str, Any] | None:
        line = self.landmark_lines(name).get(index)
        return line if shown(line) else None

    def lines_of(self, name: str) -> list[dict[str, Any]]:
        return [line for _, line in sorted(self.landmark_lines(name).items()) if shown(line)]

    def open_settings(self, page: str) -> None:
        if not shown(self.landmark_lines("settings-panel").get(0)):
            self.key("ctrl+comma")
            need(wait(lambda: shown(self.landmark_lines("settings-panel").get(0)), 6), "Ctrl+, did not open Settings")

        def item() -> dict[str, Any] | None:
            return self.control(page, screen="settings", group="settings-pages")

        nav_btn = need(wait(item, 5), f"Settings section list has no {page!r} item")
        self.click_control(nav_btn)
        need(wait(lambda: (self.screen("settings") or {}).get("page") == page, 5), f"Settings page {page!r} did not open")
        time.sleep(0.5)

    def open_palette(self, query: str = "") -> list[dict[str, Any]]:
        mark = len(self.records())
        self.key("ctrl+shift+p")
        need(wait(lambda: any(r.get("screen") == "palette" for r in self.records()[mark:]), 5), "palette did not open")
        time.sleep(0.3)
        if query:
            self.type(query)
            time.sleep(0.6)
        return (self.screen("palette") or {}).get("controls", [])

    def scroll_settings_to_control(
        self, label: str, group: str | None = None, kind: str | None = None
    ) -> dict[str, Any] | None:
        panel = (self.line_of("settings-panel") or {}).get("box") or [0, 0, 780, 600]
        x, y = panel[0] + panel[2] * 2 // 3, panel[1] + panel[3] // 2
        for _ in range(18):
            self.wheel(x, y, 3, down=False)
        for _ in range(45):
            ctl = self.control(label, screen="settings", group=group, kind=kind)
            if ctl and ctl.get("visible", True):
                return ctl
            self.wheel(x, y, 2, down=True)
            time.sleep(0.15)
        return self.control(label, screen="settings", group=group, kind=kind)

    def close(self) -> None:
        for proc in reversed(self.procs):
            if proc.poll() is None:
                try:
                    proc.terminate()
                    proc.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait(timeout=5)
        self.procs.clear()


class InstanceSuite:
    """Runner for one instances gate: pinned binaries, gate_work folder, PASS/FAIL/MANUAL reporting."""

    def __init__(
        self,
        gate: str,
        work_var: str,
        work_name: str,
        app: Path,
        server: Path | None,
        cli: Path | None,
        fault: str | None,
        keep: bool,
    ) -> None:
        self.gate = gate
        self.fault = fault
        self.keep = keep
        self.work = gate_work.work_folder(work_var, work_name)
        self.work.mkdir(parents=True, exist_ok=True)
        pin_dir = self.work / "pin"
        to_pin = [app]
        if server and server != app:
            to_pin.append(server)
        if cli and cli != app and cli != server:
            to_pin.append(cli)
        pinned = pin_binaries(to_pin, pin_dir)
        self.pin_dir = pin_dir
        self.app = pinned[0]
        self.server_bin = pin_dir / "boltty-server" if (pin_dir / "boltty-server").is_file() else self.app
        self.cli_bin = pin_dir / "boltty-cli" if (pin_dir / "boltty-cli").is_file() else self.app
        self.results: dict[str, bool] = {}
        self.manual: list[str] = []
        self.count = 0

    def env(
        self,
        config: dict[str, Any] | None = None,
        instances: list[dict[str, Any]] | None = None,
        ai_models: list[dict[str, Any]] | None = None,
        ask_ai: bool = False,
        extra_env: dict[str, str] | None = None,
        own_bin: bool = False,
        short_runtime: bool = False,
    ) -> InstanceEnv:
        self.count += 1
        folder = private_dir(self.work / str(self.count))
        bin_dir = self.pin_dir
        if own_bin:
            bin_dir = private_dir(folder / "bin")
            for name in ("boltty", "boltty-server", "boltty-cli"):
                src = self.pin_dir / name
                if src.is_file():
                    shutil.copy2(src, bin_dir / name)
        return InstanceEnv(
            folder,
            bin_dir,
            fault=self.fault,
            config=config,
            instances=instances,
            ai_models=ai_models,
            ask_ai=ask_ai,
            extra_env=extra_env,
            short_runtime=short_runtime,
        )

    def run(self, number: str, name: str, check: Callable[[Any, Expect], None]) -> None:
        expect = Expect()
        try:
            check(self, expect)
        except Manual as note:
            self.manual.append(number)
            print(f"MANUAL {number} {name}: {note}", flush=True)
            return
        except Fail as error:
            expect.problems.append(str(error))
        except Exception as error:  # noqa: BLE001
            last = traceback.extract_tb(error.__traceback__)[-1]
            expect.problems.append(f"HARNESS ERROR {error!r} at {Path(last.filename).name}:{last.lineno}")
        self.results[number] = not expect.problems
        if expect.problems:
            print(f"FAIL {number} {name}: {'; '.join(expect.problems)[:900]}", flush=True)
        else:
            print(f"PASS {number} {name}", flush=True)

    def finish(self, manual_ok: bool = False) -> int:
        if not self.keep:
            shutil.rmtree(self.work, ignore_errors=True)
        failed = [number for number, passed in self.results.items() if not passed]
        if failed:
            print(f"{self.gate}: FAIL {' '.join(failed)}", flush=True)
            return 1
        if self.manual and not manual_ok:
            print(f"{self.gate}: FAIL MANUAL {' '.join(self.manual)}", flush=True)
            return 1
        print(f"{self.gate}: PASS", flush=True)
        return 0


__all__ = [
    "CAP_TEXT_CLI",
    "CAP_TEXT_UI",
    "LOGICAL_H",
    "LOGICAL_W",
    "MAX_TERMINALS_ERR",
    "NAME_RULE_CLI",
    "NAME_RULE_UI",
    "OWNER_NOTE_TEXT",
    "REMOTE_LOCAL_REASON",
    "REMOVE_MAIN_FOOTER",
    "REPO",
    "RESET_STOPPED_FOOTER",
    "SCREEN",
    "SCRIPTS",
    "STATE_FORMAT",
    "UNIT_MAIN_REFUSAL",
    "Conn",
    "Expect",
    "Fail",
    "InstanceEnv",
    "InstanceSuite",
    "InstanceWindow",
    "Manual",
    "agents_light_note",
    "ai_help_light_note",
    "alive",
    "dump_config_xml",
    "duplicate_name_ui",
    "error_of",
    "exe_inode",
    "keep_off_restart_hint",
    "light_reason",
    "light_refusal",
    "logs_folder",
    "need",
    "parent_of",
    "parse_instances_xml",
    "parse_top_xml",
    "private_dir",
    "raw_call",
    "reconnect",
    "remove_panes_footer",
    "restart_refusal_hint",
    "shell_pid",
    "short",
    "shown",
    "snapshot_rows",
    "socket_path",
    "stage_fresh_binary",
    "take_lock",
    "until",
    "wait",
]
