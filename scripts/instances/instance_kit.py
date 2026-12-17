"""Shared harness for the server-instance gates under scripts/instances/.

Provides isolated sandboxes (private HOME, XDG folders, runtime socket folder,
config.xml with <instances>, and Xvfb on display numbers 300 to 399), a Unix
socket JSON-lines RPC client, pinned sibling binaries (boltty, boltty-cli,
boltty-server), pane helper runners, and a uniform check runner.

No server, window, or CLI call ever reaches the user's own session server or
desktop display; every process spawned under a Sandbox is cleaned up on exit
using scripts/sessions/gate_processes.end_processes_under.
"""

from __future__ import annotations

import argparse
import contextlib
import fcntl
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import traceback
from collections.abc import Callable, Iterator
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Self
from xml.sax.saxutils import escape

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
for _sub in (
    REPO / "scripts",
    REPO / "scripts/sessions",
    REPO / "scripts/window-chrome",
    REPO / "scripts/side-tabs",
    REPO / "scripts/remote",
    REPO / "scripts/ai-help",
):
    if str(_sub) not in sys.path:
        sys.path.insert(0, str(_sub))

import boltty_config_xml
import boltty_gate_app
from gate_processes import end_processes_under
from gate_work import work_folder

# ------------------------------------------------------------------ contract constants

DISPLAY_MIN = 300
DISPLAY_MAX = 399

MAX_INSTANCES = 16
DEFAULT_MAX_TERMINALS_FULL = 128
DEFAULT_MAX_TERMINALS_LIGHT = 64
AGENT_LIMIT_FULL = 32
AGENT_LIMIT_LIGHT = 8

INVALID_NAME_CLI = (
    "boltty-cli: an instance name has 1 to 32 lower-case letters, digits and '-', "
    "and starts with a letter"
)
INVALID_NAME_UI = (
    "An instance name has 1 to 32 lower-case letters, digits and '-', "
    "and starts with a letter."
)
CONFLICT_FLAGS_CLI = "boltty-cli: give --socket or --instance, not both"
MAIN_TEMPLATE_REFUSED = "main runs as boltty-server.service"
NONE_RUNNING = "No session server is running."
RESTART_HINT_MAIN = "To end the shells and start afresh: boltty-cli server reset"


def light_refusal(name: str) -> str:
    return (
        f"This server is a Light instance ({name}): the agent API and AI help are off. "
        "Settings > Servers changes its profile."
    )


def light_reason(name: str) -> str:
    return f"Off on the Light server {name}"


def restart_hint(instance: str | None = None) -> str:
    if not instance or instance == "main":
        return RESTART_HINT_MAIN
    return f"To end the shells and start afresh: boltty-cli --instance {instance} server reset"


def remove_refused_text(name: str) -> str:
    return f"stop it first: boltty-cli --instance {name} server stop"


def fnv1a_socket_id(socket_path: Path) -> str:
    """FNV-1a 64-bit hash of the socket path bytes, matching boltty-state restore.rs."""
    value = 0xCBF29CE484222325
    for byte in os.fsencode(socket_path):
        value ^= byte
        value = (value * 0x0100000001B3) & 0xFFFFFFFFFFFFFFFF
    return f"{value:016x}"


# ------------------------------------------------------------------ exceptions and polling


class Fail(Exception):
    """A gate check failed its expected result."""


class Manual(Exception):
    """A check requires an environment option (such as --systemd) not active here."""


def until(condition: Callable[[], Any], label: str, timeout: float = 5.0, step: float = 0.05) -> Any:
    """Polls `condition()` until truthy or raises Fail(label) after `timeout` seconds."""
    deadline = time.monotonic() + timeout
    while True:
        value = condition()
        if value:
            return value
        if time.monotonic() >= deadline:
            raise Fail(label)
        time.sleep(step)


def private_dir(path: Path) -> Path:
    """Creates `path` with mode exactly 0700 (stripping any inherited setgid bit)."""
    path.mkdir(parents=True, exist_ok=True)
    subprocess.run(["chmod", "g-s,u=rwx,go=", str(path)], check=True)
    return path


def mode_bits(path: Path) -> int:
    """Permission bits (0o7777) of `path` without following a trailing symlink."""
    return os.lstat(path).st_mode & 0o7777


# ------------------------------------------------------------------ display & gate lock


def configure_displays() -> None:
    """Pins boltty_gate_app's Xvfb display range to 300..399."""
    boltty_gate_app.DISPLAY_FIRST = DISPLAY_MIN
    boltty_gate_app.DISPLAY_LAST = DISPLAY_MAX


def start_xvfb_300(screen: str = "1400x1000x24", *extra: str) -> tuple[subprocess.Popen[bytes], str]:
    """Starts a private Xvfb strictly on display number 300 or higher."""
    configure_displays()
    proc, display = boltty_gate_app.start_xvfb(screen, *extra)
    num = int(display.lstrip(":"))
    if num < DISPLAY_MIN:
        proc.terminate()
        proc.wait(timeout=5)
        raise Fail(f"Xvfb started on display {display} below :{DISPLAY_MIN}")
    return proc, display


@contextlib.contextmanager
def gate_lock() -> Iterator[None]:
    """Acquires the window-gate lock unless BOLTTY_GATE_LOCK_HELD=1 says the caller holds it."""
    if os.environ.get("BOLTTY_GATE_LOCK_HELD") == "1":
        yield
        return
    lock_env = os.environ.get("BOLTTY_GATE_LOCK")
    if lock_env:
        lock_path = Path(lock_env)
    else:
        base = Path(os.environ.get("BOLTTY_GATE_TMP") or tempfile.gettempdir())
        lock_path = base / "boltty-gate.lock"
    lock_path.parent.mkdir(parents=True, exist_ok=True)
    with lock_path.open("a+") as handle:
        fcntl.flock(handle.fileno(), fcntl.LOCK_EX)
        try:
            yield
        finally:
            fcntl.flock(handle.fileno(), fcntl.LOCK_UN)


# ------------------------------------------------------------------ pinned binaries


@dataclass(frozen=True)
class Bins:
    """The three sibling Boltty programs copied into one pin folder."""

    folder: Path
    boltty: Path
    cli: Path
    server: Path

    @classmethod
    def pin(cls, app: Path | None, bin_dir: Path | None, dest: Path) -> Bins:
        if bin_dir is not None:
            src_boltty = bin_dir / "boltty"
            src_cli = bin_dir / "boltty-cli"
            src_server = bin_dir / "boltty-server"
        else:
            chosen = app or boltty_gate_app.override() or (REPO / "target/release/boltty")
            src_boltty = chosen.resolve()
            src_cli = src_boltty.with_name("boltty-cli")
            src_server = src_boltty.with_name("boltty-server")
        missing = [str(p) for p in (src_boltty, src_cli, src_server) if not p.is_file()]
        if missing:
            raise RuntimeError(f"missing Boltty binaries: {', '.join(missing)}")
        private_dir(dest)
        copies: dict[str, Path] = {}
        for name, src in (("boltty", src_boltty), ("boltty-cli", src_cli), ("boltty-server", src_server)):
            target = (dest / name).resolve()
            shutil.copy2(src, target)
            copies[name] = target
        return cls(
            folder=dest.resolve(),
            boltty=copies["boltty"],
            cli=copies["boltty-cli"],
            server=copies["boltty-server"],
        )


# ------------------------------------------------------------------ RPC client


class RpcConn:
    """JSON-lines client for a Boltty Unix domain socket."""

    def __init__(self, path: Path, timeout: float = 15.0) -> None:
        self.path = Path(path)
        self.stream = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.stream.settimeout(timeout)
        self.stream.connect(str(self.path))
        self.reader = self.stream.makefile("rb")
        self.seq = 0

    def close(self) -> None:
        with contextlib.suppress(OSError):
            self.reader.close()
        with contextlib.suppress(OSError):
            self.stream.close()

    def __enter__(self) -> Self:
        return self

    def __exit__(self, *_exc: object) -> None:
        self.close()

    def raw_call(self, version: int, op: str, **arguments: Any) -> dict[str, Any]:
        """Sends one JSON-lines request and returns the raw decoded reply dict."""
        self.seq += 1
        payload = {"v": version, "id": str(self.seq), "op": op, **arguments}
        self.stream.sendall((json.dumps(payload) + "\n").encode("utf-8"))
        line = self.reader.readline(8 << 20)
        if not line:
            raise Fail(f"socket closed with no reply to {op} on {self.path}")
        return json.loads(line.decode("utf-8"))

    def call(self, version: int, op: str, **arguments: Any) -> Any:
        """Calls `op` and returns `result`, raising Fail on any error reply."""
        reply = self.raw_call(version, op, **arguments)
        if reply.get("ok") is not True:
            raise Fail(f"RPC {op} failed on {self.path}: {reply.get('error')}")
        return reply.get("result")

    def auth_owner(self, token: str | None = None) -> dict[str, Any]:
        """Authenticates as owner using `token` or `<socket>.owner`; returns raw reply."""
        if token is None:
            owner_file = Path(f"{self.path}.owner")
            token = owner_file.read_text(encoding="utf-8").strip()
        return self.raw_call(3, "auth", token=token)

    @classmethod
    def connect_owner(cls, path: Path, timeout: float = 15.0) -> RpcConn:
        conn = cls(path, timeout=timeout)
        try:
            reply = conn.auth_owner()
            if reply.get("ok") is not True:
                raise Fail(f"owner auth failed on {path}: {reply.get('error')}")
            return conn
        except BaseException:
            conn.close()
            raise

    @classmethod
    def connect_agent(cls, path: Path, timeout: float = 15.0) -> RpcConn:
        return cls(path, timeout=timeout)


# ------------------------------------------------------------------ config.xml helper


def format_instances_xml(instances: list[dict[str, Any]]) -> str:
    """Formats an <instances> XML block from a list of instance specs.

    Each spec supports: name (required), profile (optional), log, max_terminals,
    driven_from (list of instance names).
    """
    lines = ["  <instances>"]
    for spec in instances:
        attrs = [f'name="{escape(str(spec["name"]))}"']
        if "profile" in spec and spec["profile"] is not None:
            attrs.append(f'profile="{escape(str(spec["profile"]))}"')
        inner: list[str] = []
        for key in ("log", "max_terminals"):
            if key in spec and spec[key] is not None:
                inner.append(f"      <{key}>{escape(str(spec[key]))}</{key}>")
        if "driven_from" in spec and spec["driven_from"] is not None:
            drivers = "".join(f"<instance>{escape(str(d))}</instance>" for d in spec["driven_from"])
            inner.append(f"      <driven_from>{drivers}</driven_from>")
        if inner:
            lines.append(f"    <instance {' '.join(attrs)}>")
            lines.extend(inner)
            lines.append("    </instance>")
        else:
            lines.append(f"    <instance {' '.join(attrs)} />")
    lines.append("  </instances>")
    return "\n".join(lines) + "\n"


def dump_config_xml(
    cfg: dict[str, Any] | None = None,
    instances: list[dict[str, Any]] | None = None,
    *,
    ask_ai: bool = False,
    extra_xml: str = "",
) -> str:
    """Renders a config.xml string with optional <instances> and extra raw XML."""
    base = dict(cfg or {})
    if not ask_ai:
        base = boltty_config_xml.with_ai_choice(base)
    text = boltty_config_xml.dump(base)
    insert = ""
    if instances is not None:
        insert += format_instances_xml(instances)
    if extra_xml:
        insert += extra_xml if extra_xml.endswith("\n") else extra_xml + "\n"
    if insert:
        end = text.rindex("</boltty>")
        text = text[:end] + insert + text[end:]
    return text


# ------------------------------------------------------------------ Window & Server wrappers


class WindowProc:
    """A boltty GUI window running under a private Xvfb (display >= 300) with control record."""

    def __init__(
        self,
        proc: subprocess.Popen[bytes],
        xvfb: subprocess.Popen[bytes],
        display: str,
        record_path: Path,
        err_path: Path,
        env: dict[str, str],
    ) -> None:
        self.proc = proc
        self.xvfb = xvfb
        self.display = display
        self.record_path = record_path
        self.err_path = err_path
        self.env = env

    def records(self, path: Path | None = None) -> list[dict[str, Any]]:
        target = path or self.record_path
        if not target.exists():
            return []
        out: list[dict[str, Any]] = []
        for raw in target.read_text(encoding="utf-8", errors="replace").splitlines():
            line = raw.strip()
            if not line:
                continue
            with contextlib.suppress(json.JSONDecodeError):
                out.append(json.loads(line))
        return out

    def wait_record(
        self,
        predicate: Callable[[list[dict[str, Any]]], Any],
        label: str,
        timeout: float = 15.0,
        path: Path | None = None,
    ) -> Any:
        def _check() -> Any:
            if path is None and self.proc.poll() is not None:
                err = self.err_path.read_text(errors="replace")[-400:] if self.err_path.exists() else ""
                raise Fail(f"window exited early ({self.proc.returncode}) waiting for {label}: {err}")
            return predicate(self.records(path))

        return until(_check, label, timeout=timeout)

    def xdotool(self, *args: str) -> None:
        env = dict(self.env, DISPLAY=self.display)
        subprocess.run(["xdotool", *args], env=env, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    def close(self) -> None:
        for proc in (self.proc, self.xvfb):
            if proc.poll() is None:
                with contextlib.suppress(OSError):
                    proc.terminate()
                try:
                    proc.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    with contextlib.suppress(OSError):
                        proc.kill()
                    with contextlib.suppress(subprocess.TimeoutExpired):
                        proc.wait(timeout=3)


class ServerProc:
    """A managed boltty-server child process."""

    def __init__(self, proc: subprocess.Popen[bytes], sock: Path, err_path: Path) -> None:
        self.proc = proc
        self.sock = sock
        self.err_path = err_path

    def pid(self) -> int:
        return self.proc.pid

    def stderr_text(self) -> str:
        return self.err_path.read_text(encoding="utf-8", errors="replace") if self.err_path.exists() else ""

    def stop(self) -> None:
        if self.proc.poll() is None:
            with contextlib.suppress(OSError):
                self.proc.terminate()
            try:
                self.proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                with contextlib.suppress(OSError):
                    self.proc.kill()
                with contextlib.suppress(subprocess.TimeoutExpired):
                    self.proc.wait(timeout=3)


# ------------------------------------------------------------------ Sandbox


class Sandbox:
    """Isolated per-check folder with private HOME, XDG dirs, config.xml, and cleanup."""

    def __init__(self, work: Path, bins: Bins, fault: str | None = None, *, keep: bool = False) -> None:
        self.work = private_dir(work)
        self.bins = bins
        self.fault = fault
        self.keep = keep
        self.home = private_dir(self.work / "home")
        self.config_home = private_dir(self.work / "config")
        self.data_home = private_dir(self.work / "data")
        self.state_home = private_dir(self.work / "state")
        self.cache_home = private_dir(self.work / "cache")
        # Short runtime dir under work so Unix socket paths stay well below 107 bytes.
        self.runtime_dir = private_dir(self.work / "run")
        (self.home / ".bashrc").write_text("unset PROMPT_COMMAND\nPS1='$ '\n", encoding="utf-8")
        boltty_config_xml.mark_logo_shown(str(self.state_home))
        self._servers: list[ServerProc] = []
        self._windows: list[WindowProc] = []
        self._counter = 0

    def __enter__(self) -> Self:
        return self

    def __exit__(self, *_exc: object) -> None:
        self.cleanup()

    def cleanup(self) -> None:
        for win in reversed(self._windows):
            win.close()
        self._windows.clear()
        for srv in reversed(self._servers):
            srv.stop()
        self._servers.clear()
        end_processes_under([self.work], grace=2.0)

    def boltty_runtime_dir(self) -> Path:
        return self.runtime_dir / "boltty"

    def socket_path(self, instance: str = "main") -> Path:
        if instance == "main":
            return self.boltty_runtime_dir() / "server.sock"
        return self.boltty_runtime_dir() / f"instance-{instance}.sock"

    def restore_folder(self, sock: Path) -> Path:
        return self.state_home / "boltty" / "restore" / fnv1a_socket_id(sock)

    def ai_folder(self, instance: str = "main") -> Path:
        base = self.state_home / "boltty" / "ai"
        return base if instance == "main" else base / instance

    def logs_folder(self, instance: str) -> Path:
        return self.state_home / "boltty" / "logs" / instance

    def history_db(self) -> Path:
        return self.data_home / "boltty" / "history.sqlite3"

    def config_path(self) -> Path:
        folder = private_dir(self.config_home / "boltty")
        return folder / "config.xml"

    def write_config(
        self,
        cfg: dict[str, Any] | None = None,
        instances: list[dict[str, Any]] | None = None,
        *,
        ask_ai: bool = False,
        extra_xml: str = "",
    ) -> Path:
        path = self.config_path()
        path.write_text(
            dump_config_xml(cfg, instances, ask_ai=ask_ai, extra_xml=extra_xml),
            encoding="utf-8",
        )
        return path

    def env(
        self,
        extra: dict[str, str | None] | None = None,
        *,
        fault: str | None = None,
        include_bins_on_path: bool = True,
    ) -> dict[str, str]:
        base = boltty_gate_app.isolated_env(os.environ)
        for key in list(base):
            if key.startswith(("XDG_", "BOLTTY", "WAYLAND", "DBUS", "GNOME", "GSETTINGS", "VTE", "DISPLAY")):
                base.pop(key, None)
        sys_path = base.get("PATH", "/usr/bin:/bin")
        path_val = f"{self.bins.folder}:{sys_path}" if include_bins_on_path else sys_path
        base.update(
            {
                "HOME": str(self.home),
                "XDG_CONFIG_HOME": str(self.config_home),
                "XDG_DATA_HOME": str(self.data_home),
                "XDG_STATE_HOME": str(self.state_home),
                "XDG_CACHE_HOME": str(self.cache_home),
                "XDG_RUNTIME_DIR": str(self.runtime_dir),
                "PATH": path_val,
                "SHELL": "/bin/bash",
                "TZ": "UTC",
                "LANG": "C.UTF-8",
                "GSETTINGS_BACKEND": "memory",
            }
        )
        active_fault = self.fault if fault is None else fault
        if active_fault:
            base["BOLTTY_CONTROL_FAULT"] = active_fault
        if extra:
            for k, v in extra.items():
                if v is None:
                    base.pop(k, None)
                else:
                    base[k] = v
        return base

    def cli(
        self,
        *args: str,
        stdin: str | None = None,
        env_extra: dict[str, str | None] | None = None,
        timeout: float = 20.0,
        cwd: Path | None = None,
        binary: Path | None = None,
    ) -> subprocess.CompletedProcess[str]:
        exe = binary or self.bins.cli
        return subprocess.run(
            [str(exe), *args],
            input=stdin,
            env=self.env(env_extra),
            cwd=str(cwd or self.home),
            capture_output=True,
            text=True,
            timeout=timeout,
            check=False,
        )

    def start_server(
        self,
        *,
        instance: str | None = None,
        socket_path: Path | None = None,
        extra_args: tuple[str, ...] = (),
        env_extra: dict[str, str | None] | None = None,
        wait_ready: bool = True,
        timeout: float = 10.0,
        binary: Path | None = None,
    ) -> ServerProc:
        self._counter += 1
        exe = binary or self.bins.server
        argv = [str(exe)]
        if socket_path is not None:
            argv.extend(["--socket", str(socket_path)])
            sock = socket_path
        elif instance is not None:
            argv.extend(["--instance", instance])
            sock = self.socket_path(instance)
        else:
            sock = self.socket_path("main")
        argv.extend(extra_args)
        err_path = self.work / f"server-{self._counter}.err"
        err_handle = err_path.open("wb")
        proc = subprocess.Popen(
            argv,
            env=self.env(env_extra),
            cwd=str(self.home),
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=err_handle,
        )
        err_handle.close()
        srv = ServerProc(proc, sock, err_path)
        self._servers.append(srv)
        if wait_ready:
            def _ready() -> bool:
                if proc.poll() is not None:
                    raise Fail(
                        f"boltty-server exited ({proc.returncode}) before serving {sock}: "
                        f"{srv.stderr_text().strip()[-400:]}"
                    )
                if not sock.exists():
                    return False
                try:
                    with RpcConn.connect_owner(sock, timeout=2.0) as conn:
                        hello = conn.call(3, "hello")
                        return bool(hello.get("server_pid"))
                except (OSError, Fail):
                    return False

            until(_ready, f"server on {sock} did not answer hello within {timeout}s", timeout=timeout)
        return srv

    def open_window(
        self,
        *,
        instance: str | None = None,
        socket_path: Path | None = None,
        extra_args: tuple[str, ...] = (),
        env_extra: dict[str, str | None] | None = None,
        wait_ready: bool = True,
        timeout: float = 20.0,
        screen: str = "1400x1000x24",
    ) -> WindowProc:
        self._counter += 1
        xvfb, display = start_xvfb_300(screen)
        record_path = self.work / f"window-{self._counter}.jsonl"
        err_path = self.work / f"window-{self._counter}.err"
        env = self.env(env_extra)
        env["DISPLAY"] = display
        env["GPUI_X11_SCALE_FACTOR"] = "1"
        env["LP_NUM_THREADS"] = os.environ.get("LP_NUM_THREADS", "8")
        env["BOLTTY_CONTROL_RECORD"] = str(record_path)
        boltty_gate_app.render_env(env)
        argv = [str(self.bins.boltty), "--size", "1200x800"]
        if socket_path is not None:
            argv.extend(["--socket", str(socket_path)])
        elif instance is not None:
            argv.extend(["--instance", instance])
        argv.extend(extra_args)
        err_handle = err_path.open("wb")
        proc = subprocess.Popen(
            argv,
            env=env,
            cwd=str(self.home),
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=err_handle,
        )
        err_handle.close()
        win = WindowProc(proc, xvfb, display, record_path, err_path, env)
        self._windows.append(win)
        if wait_ready:
            win.wait_record(
                lambda recs: any(r.get("record") == "screen" and r.get("screen") == "main-window" for r in recs),
                "window did not draw main-window",
                timeout=timeout,
            )
        return win


# ------------------------------------------------------------------ pane helper runner


def run_python_in_pane(
    sock: Path,
    script: str,
    out_file: Path,
    *,
    args: list[str] | None = None,
    timeout: float = 15.0,
    keep_tab: bool = False,
) -> tuple[Any, str]:
    """Opens a tab on `sock`, runs `script` via python3 inside that pane, and waits for `out_file`.

    Returns `(json.loads(out_file), tab_id)`. The script runs as a real pane process
    descended from the server's PTY child, so the server classifies it as a pane program.
    """
    script_path = out_file.with_suffix(".py")
    script_path.write_text(script, encoding="utf-8")
    argv = [sys.executable, str(script_path), str(out_file), *(args or [])]
    with RpcConn.connect_owner(sock) as conn:
        opened = conn.call(1, "open_tab", rows=24, cols=80)
        tab_id = str(opened["tab_id"])
        conn.call(1, "run", tab_id=tab_id, argv=argv, cwd=str(out_file.parent))

    def _done() -> Any:
        if not out_file.exists():
            return None
        text = out_file.read_text(encoding="utf-8", errors="replace").strip()
        if not text:
            return None
        try:
            return json.loads(text)
        except json.JSONDecodeError:
            return None

    data = until(_done, f"pane helper {script_path.name} did not write {out_file.name}", timeout=timeout)
    if not keep_tab:
        with contextlib.suppress(OSError, Fail), RpcConn.connect_owner(sock) as conn:
            conn.call(1, "close_tab", tab_id=tab_id)
    return data, tab_id


def wait_for_file_json(path: Path, label: str, timeout: float = 15.0) -> Any:
    def _read() -> Any:
        if not path.exists():
            return None
        raw = path.read_text(encoding="utf-8", errors="replace").strip()
        if not raw:
            return None
        try:
            return json.loads(raw)
        except json.JSONDecodeError:
            return None

    return until(_read, label, timeout=timeout)


def server_pid_of(sock: Path) -> int:
    with RpcConn.connect_owner(sock) as conn:
        hello = conn.call(3, "hello")
        return int(hello["server_pid"])


def process_alive(pid: int) -> bool:
    stat_path = Path(f"/proc/{pid}/stat")
    if not stat_path.exists():
        return False
    try:
        state = stat_path.read_text().rsplit(")", 1)[1].split()[0]
        return state != "Z"
    except (OSError, IndexError):
        return False


# ------------------------------------------------------------------ gate runner


def make_arg_parser(description: str, *, extra: Callable[[argparse.ArgumentParser], None] | None = None) -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description=description)
    parser.add_argument("--app", type=Path, help="Path to boltty window binary (sibling cli/server next to it)")
    parser.add_argument("--bin", dest="bin_dir", type=Path, help="Folder holding boltty, boltty-cli and boltty-server")
    parser.add_argument("--only", default="", help="Comma-separated check ids to run (e.g. I1,I3)")
    parser.add_argument("--fault", default=None, help="BOLTTY_CONTROL_FAULT name to pass to tested programs")
    parser.add_argument("--keep", action="store_true", help="Keep the temporary work folder after the run")
    parser.add_argument("--systemd", action="store_true", help="Run systemd user-unit checks (private manager only)")
    parser.add_argument("--manual-ok", action="store_true", help="Do not fail the gate on MANUAL lines")
    if extra is not None:
        extra(parser)
    return parser


def run_suite(
    gate_name: str,
    work_var: str,
    work_prefix: str,
    checks: list[tuple[str, str, Callable[[Path, Bins, argparse.Namespace], None]]],
    ns: argparse.Namespace,
) -> int:
    """Runs `checks` under the gate lock and prints PASS/FAIL/MANUAL lines plus summary."""
    selected = {item.strip() for item in ns.only.split(",") if item.strip()}
    known = {cid for cid, _, _ in checks}
    unknown = selected - known
    if unknown:
        print(f"{gate_name}: unknown check ids: {', '.join(sorted(unknown))}", file=sys.stderr)
        return 2

    root = work_folder(work_var, work_prefix)
    private_dir(root)
    try:
        bins = Bins.pin(ns.app, ns.bin_dir, root / "bin")
    except (OSError, RuntimeError) as exc:
        print(f"{gate_name}: HARNESS ERROR: {exc}", file=sys.stderr)
        return 2

    failed: list[str] = []
    manual: list[str] = []
    try:
        with gate_lock():
            for cid, name, fn in checks:
                if selected and cid not in selected:
                    continue
                check_dir = private_dir(root / f"c-{cid.lower()}")
                try:
                    fn(check_dir, bins, ns)
                    print(f"PASS {cid} {name}", flush=True)
                except Manual as exc:
                    manual.append(cid)
                    print(f"MANUAL {cid} {name}: {exc}", flush=True)
                except Fail as exc:
                    failed.append(cid)
                    print(f"FAIL {cid} {name}: {exc}", flush=True)
                except Exception as exc:  # noqa: BLE001
                    failed.append(cid)
                    tb = traceback.format_exc().strip().splitlines()[-1]
                    print(f"FAIL {cid} {name}: {exc} ({tb})", flush=True)
                finally:
                    end_processes_under([check_dir], grace=1.5)
    finally:
        end_processes_under([root], grace=1.5)
        if not ns.keep:
            shutil.rmtree(root, ignore_errors=True)
        else:
            print(f"kept work folder: {root}", file=sys.stderr, flush=True)

    bad = list(failed)
    if manual and not ns.manual_ok:
        bad.extend(manual)
    if bad:
        print(f"{gate_name}: FAIL {' '.join(bad)}", flush=True)
        return 1
    print(f"{gate_name}: PASS", flush=True)
    return 0
