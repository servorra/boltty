#!/usr/bin/env python3
"""Remote attach gate: Boltty over the system ssh to a private sshd (designs/gates-ssh-transport.md).

Usage: gate_ssh_transport.py [--server PATH] [--cli PATH] [--fault NAME] [--static DIR] [--only T0,R12] [--keep]

The rig: a private sshd, run by this user (not root), on 127.0.0.1 and a free port, with its own host key, authorized
keys, config, pid file and log in the run's folder under TMPDIR (which the gate environment sets to a short temporary folder).
A wrapper `ssh` first on the client side's PATH adds `-F <the gate's ssh_config>` and records each call's arguments,
so the user's ~/.ssh is never read. sshd runs every remote command through the user's login shell with the real HOME,
so the gate's sshd forces a script (ForceCommand) that replaces the whole environment with folders inside the run (HOME,
XDG_RUNTIME_DIR, the XDG config, state and data folders, and a PATH whose first entry holds the pinned boltty-server)
before it runs the requested command with /bin/sh. Check T0 proves that first; when it fails no other check runs,
since a remote `boltty-server --stdio` could then reach the user's own server.

Checks, expected results fixed before the build:
Setup:
  T0  through `ssh gate`: HOME, XDG_RUNTIME_DIR and `command -v boltty-server` are the run's own; one "Accepted
      publickey" line in the sshd log
  T1  after every check: no process whose environment names the run's folder is connected to the user's own server
      socket ($XDG_RUNTIME_DIR/boltty/server.sock; its other clients are the user's own windows and are left alone)
Limits and builds:
  R12 --static DIR holding the static tarball's files: boltty-server and boltty-cli are "statically linked" by file(1)
      and have no NEEDED entry (readelf -d); neither holds the string "/home/"; LICENSE-MIT, LICENSE-APACHE and NOTICE
      are there, NOTICE names musl; the x86_64 boltty-server started with `env -i` and --socket serves hello within
      10 s and runs `printf hello; exit 3` with output "hello" and exit 3. aarch64 builds are checked by their ELF only
      when qemu-aarch64 is not installed, and the gate says so on a line of its own.

Lanes (designs/ssh-lanes.md, the transport's contract): the gate is the near side itself. It runs `ssh -T gate` with
the plan's remote command, `sh -c 'PATH="$HOME/.local/bin:$PATH" exec boltty-server --stdio --lanes'`, writes and
reads the magic BLTYLNS1, then frames: lane u32, kind u8, reserved u8, payload length u16, little endian; OPEN 1, DATA 2, CLOSE 3, CREDIT 4, ERROR 5 (lane 0); 16384
bytes of payload at most; a window of 262144 bytes per lane and direction. The gate credits what it reads at once.
  R1  over lanes: a shell printing C<k> every 100 ms; the client's ssh killed (SIGKILL) mid-output; a new ssh: hello
      names the same server pid, the tab is listed, history plus screen hold every C<k> once and in order, 20 or more
      after the reconnect
  R7a sshd at MaxSessions 10: 26 lanes over one ssh, each authenticates and answers hello and list_tabs; exactly one
      "Accepted publickey" in the sshd log (the window's own form, R7, comes with the window)
  R8  a `cat` tab; typed characters' echo (seen on another lane's v4 screen) within 100 ms (a) with nothing else
      running (calibration: within 50 ms, else the machine is too busy to judge and the check says so), (b) while a
      third lane waits 1 s in workspace_wait, (c) while a third lane receives a snapshot of 2 MiB or more and the gate
      grants that lane's credit 65536 bytes per 100 ms, (d) while that lane, with full credit, receives eight such
      snapshots asked at once
  R11 broken frames, each on a fresh ssh: payload length 16385, reserved byte 1, kind 9, DATA on lane 7 never opened,
      CREDIT of 2^31 on an open lane: an ERROR frame on lane 0 with exactly "bad frame: payload over 16384", "bad
      frame: reserved byte set", "bad frame: unknown kind 9", "bad frame: lane 7", "bad frame: lane 1 credit", then the
      stream ends; the 257th open lane: CLOSE "too many lanes" while lane 1 still answers; input ending mid-header:
      the stream ends with no ERROR; another magic: remote exit status 2 and stderr ending ": not a lane stream". After
      each, a new bridge's hello names the same server pid.

`boltty-cli connect HOST` (--cli) runs in a client environment of its own (HOME, XDG_RUNTIME_DIR and the XDG
folders inside the run, the wrapper ssh first on PATH), so its ssh control folder is never the user's:
  R4  a key sshd does not know (host gate-stranger): exit 1, stderr holds "Permission denied (publickey)."; the sshd
      log shows exactly one connection
  R7c `boltty-cli connect gate`: exit 0, stdout exactly "Session server on gate: version V, pid P, N panes." with the
      remote server's own pid; exactly one ssh call, whose arguments end with "--", "gate" and the plan's remote command
      with --lanes, and hold the plan's options (ControlMaster=auto, a ControlPath under the client's runtime folder,
      ControlPersist=60, ServerAliveInterval=15, ServerAliveCountMax=3); no TCP port listened on by a Boltty program
  R9  `boltty-cli connect` with "-x", "", "a b", "a\x01b": exit 2 and exactly one stderr line, "boltty-cli: a host
      name cannot start with “-”", "... cannot be empty", "... cannot hold a space", "... cannot hold a control
      character"; the wrapper records no ssh call

  R9b the control folder $XDG_RUNTIME_DIR/boltty/ssh may be at most 49 bytes (107 - "/" - the 40-character %C - ssh's
      17-character temporary name): with exactly 49 bytes `connect gate` works (exit 0, the server line); with 50
      bytes, and with 50 bytes made of 49 characters (one "é"): exit 1 and exactly one stderr line "boltty-cli: <the
      control folder> is too long for ssh's connection sockets (50 bytes, at most 49); set XDG_RUNTIME_DIR to a shorter
      folder", no ssh call and no control folder created
`connect HOST SESSION` without a display attaches in this terminal (designs/gates-connect-attach.md); the client runs
in a pty of 80 x 24 read by the sessions P2b gate's reference terminal:
  CA1 connect gate alpha: drawn, the status row ends with " gate"; typing reaches alpha's pane on HOST; prefix d: exit
      0, "[detached from alpha]", the terminal as before; alpha's shell still runs. A private server on the client's
      own default socket holds its own alpha, so a client that attached locally is seen
  CA2 connect gate nope, in a terminal and without one: exit 1, exactly "boltty-cli: no session named nope on gate";
      nothing drawn
  CA3 connect gate alpha with stdin not a terminal: exit 2, first line attach's "attach needs a terminal" text
  CA4 a key the sshd refuses: exit 1, the same lines `connect gate-stranger` prints; nothing drawn
  CA5 the sshd processes serving the link killed while attached: within 2 s exit 1, "[lost the connection to gate]"
      last, the terminal as before; alpha's shell still runs
  CA6 an old server (BOLTTY_GATE_HELLO {"client_view":false} in the remote environment sets it up): exit 1, exactly
      "boltty-cli: gate runs boltty-server VERSION; attaching from a terminal needs 2.1.0 there"; nothing drawn
  CA7 while attached: one ssh call by the client and one ssh process under it
  CA8 an unknown host key (StrictHostKeyChecking ask): ssh's question comes before any alternate screen and before the
      terminal is changed; yes attaches
  CA9 connect --help, -h, connect gate alpha --help: exit 0 and exactly the two help lines
Mixed versions (the CPU work of 2.2: compact snapshot rows, asked only of a server whose hello offers them):
  R13 (--old-server: a boltty-server from before the compact rows) the rig's remote side runs that server;
      `boltty-cli connect gate mixed` (--cli, the new build) in the pty: drawn (the status row names mixed), then
      `echo r13-$((6*7))` typed: "r13-42" is drawn within 5 s, and the client still runs. With the planted fault
      always-runs the client asks for compact rows anyway, the old server refuses, and nothing of it is drawn

Faults (BOLTTY_CONTROL_FAULT, control-faults builds; the gate puts it in the forced remote environment and in the
client's): bridge-ends-server R1, bridge-serial R8, no-size-check R11, lane-per-channel R7c, connect-attach-local CA1
CA2, connect-attach-second-ssh CA7, connect-attach-raw-first CA8, connect-attach-lost-stays CA5,
connect-attach-old-server CA6. The window checks (R2, R3, R5, R6, R10, R11's window half) live in the remote window
gate.

Prints "PASS Xn name", "FAIL Xn name: why" per check, then "gate-ssh-transport: PASS" (exit 0) or
"gate-ssh-transport: FAIL ..." (exit 1). "HARNESS T0" stops the run.
"""

from __future__ import annotations

import argparse
import base64
import itertools
import json
import os
import re
import shutil
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import termios
import threading
import time
from collections.abc import Callable
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE.parent / "window-chrome"))
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE.parent / "sessions"))
from boltty_gate_app import pin_binaries
from gate_processes import end_processes_under
from gate_sessions_p2b import RESTORED_MODES, Attached
from pane_gate_kit import Conn, Expect, Fail, need, take_lock, until, wait

MAGIC = b"BLTYLNS1"
OPEN, DATA, CLOSE, CREDIT, ERROR = 1, 2, 3, 4, 5
MAX_PAYLOAD = 16384
WINDOW = 262144

GATE = "gate-ssh-transport"
SSHD = "/usr/bin/sshd"
SSH = "/usr/bin/ssh"


def free_port() -> int:
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        return int(probe.getsockname()[1])


def keygen(path: Path, passphrase: str = "") -> None:
    subprocess.run(
        ["ssh-keygen", "-q", "-t", "ed25519", "-N", passphrase, "-C", "gate", "-f", str(path)],
        check=True,
        capture_output=True,
    )


class Rig:
    """A private sshd and the client-side files that reach it, all inside `work`."""

    def __init__(
        self, work: Path, server: Path | None, fault: str | None = None, remote_env: dict[str, str] | None = None
    ) -> None:
        self.work = work
        self.fault = fault
        work.mkdir(mode=0o700, parents=True, exist_ok=True)
        work.chmod(0o700)
        self.remote = work / "remote"
        self.home = self.remote / "home"
        self.run = self.remote / "run"
        self.rbin = self.remote / "bin"
        for folder in (self.home, self.run, self.rbin, work / "client/bin", work / "keys"):
            folder.mkdir(parents=True, mode=0o700, exist_ok=True)
        if server is not None:
            shutil.copy2(server, self.rbin / "boltty-server")
        self.remote_command = "sh -c 'PATH=\"$HOME/.local/bin:$PATH\" exec boltty-server --stdio --lanes'"
        keys = work / "keys"
        for name in ("host", "user", "stranger"):
            keygen(keys / name)
        self.client_home = work / "client/home"
        self.client_home.mkdir(parents=True, mode=0o700, exist_ok=True)
        # A runtime folder as short as a real one (/run/user/UID): ssh's control socket path must stay under 107
        # bytes, and the run's own folders are too deep for that.
        self.client_run = Path(tempfile.mkdtemp(prefix="c", dir=os.environ.get("TMPDIR", "/tmp")))
        (keys / "authorized_keys").write_text((keys / "user.pub").read_text(), encoding="utf-8")
        self.port = free_port()
        forced = work / "forced.sh"
        # Values are fixed here, in the script, never taken from the client: the run's folders only.
        environment = {
            "HOME": self.home,
            "XDG_RUNTIME_DIR": self.run,
            "XDG_CONFIG_HOME": self.home / ".config",
            "XDG_STATE_HOME": self.home / ".local/state",
            "XDG_DATA_HOME": self.home / ".local/share",
            "PATH": f"{self.rbin}:/usr/bin:/bin",
            "LANG": "C.UTF-8",
        }
        if fault:
            environment["BOLTTY_CONTROL_FAULT"] = fault
        environment.update(remote_env or {})
        assignments = " ".join(f"'{key}={value}'" for key, value in environment.items())
        forced.write_text(
            "#!/bin/sh\n"
            "# The run's environment only; the requested command runs under /bin/sh.\n"
            'command="${SSH_ORIGINAL_COMMAND:-/bin/sh}"\n'
            f'exec /usr/bin/env -i {assignments} /bin/sh -c "$command"\n',
            encoding="utf-8",
        )
        forced.chmod(0o700)
        self.log = work / "sshd.log"
        config = work / "sshd_config"
        config.write_text(
            "\n".join(
                [
                    "ListenAddress 127.0.0.1",
                    f"Port {self.port}",
                    f"HostKey {keys / 'host'}",
                    f"PidFile {work / 'sshd.pid'}",
                    f"AuthorizedKeysFile {keys / 'authorized_keys'}",
                    "PasswordAuthentication no",
                    "KbdInteractiveAuthentication no",
                    "UsePAM no",
                    "StrictModes no",
                    "PermitUserRC no",
                    "MaxSessions 10",
                    "LogLevel VERBOSE",
                    f"ForceCommand {forced}",
                    "",
                ]
            ),
            encoding="utf-8",
        )
        subprocess.run([SSHD, "-f", str(config), "-E", str(self.log)], check=True)
        until(lambda: (work / "sshd.pid").exists(), "sshd starts", 10)
        self.sshd_pid = int((work / "sshd.pid").read_text().strip())
        host = (keys / "host.pub").read_text().split()
        self.known = work / "client/known_hosts"
        self.known.write_text(f"[127.0.0.1]:{self.port} {host[0]} {host[1]}\n", encoding="utf-8")
        self.ssh_config = work / "client/ssh_config"
        user = (
            os.environ.get("USER")
            or subprocess.run(["id", "-un"], check=False, capture_output=True, text=True).stdout.strip()
        )
        self.ssh_config.write_text(
            "\n".join(
                [
                    "Host gate",
                    "  HostName 127.0.0.1",
                    f"  Port {self.port}",
                    f"  User {user}",
                    f"  IdentityFile {keys / 'user'}",
                    "  IdentitiesOnly yes",
                    f"  UserKnownHostsFile {self.known}",
                    "  StrictHostKeyChecking yes",
                    "Host gate-ask",
                    "  HostName 127.0.0.1",
                    f"  Port {self.port}",
                    f"  User {user}",
                    f"  IdentityFile {keys / 'user'}",
                    "  IdentitiesOnly yes",
                    f"  UserKnownHostsFile {work / 'client/known_hosts_empty'}",
                    "  StrictHostKeyChecking ask",
                    "Host gate-stranger",
                    "  HostName 127.0.0.1",
                    f"  Port {self.port}",
                    f"  User {user}",
                    f"  IdentityFile {keys / 'stranger'}",
                    "  IdentitiesOnly yes",
                    f"  UserKnownHostsFile {self.known}",
                    "  StrictHostKeyChecking yes",
                    "",
                ]
            ),
            encoding="utf-8",
        )
        self.calls = work / "client/ssh-calls.jsonl"
        wrapper = work / "client/bin/ssh"
        wrapper.write_text(
            "#!/usr/bin/env python3\n"
            '"""Records its arguments, then runs the real ssh with the gate\'s config."""\n'
            "import json, os, sys\n"
            f"open({str(self.calls)!r}, 'a').write(json.dumps(sys.argv[1:]) + '\\n')\n"
            f"os.execv({SSH!r}, [{SSH!r}, '-F', {str(self.ssh_config)!r}] + sys.argv[1:])\n",
            encoding="utf-8",
        )
        wrapper.chmod(0o700)
        self.client_path = f"{work / 'client/bin'}:{os.environ.get('PATH', '/usr/bin:/bin')}"

    def ssh(self, command: str, timeout: float = 30) -> subprocess.CompletedProcess[str]:
        """`ssh -T gate COMMAND` through the wrapper, in batch mode."""
        return subprocess.run(
            ["ssh", "-T", "-o", "BatchMode=yes", "gate", command],
            env=dict(os.environ, PATH=self.client_path),
            capture_output=True,
            text=True,
            timeout=timeout,
            check=False,
        )

    def client_env(self) -> dict[str, str]:
        """The environment boltty-cli runs in: the run's folders only, the wrapper ssh first on PATH."""
        env = {
            "PATH": self.client_path,
            "HOME": str(self.client_home),
            "XDG_RUNTIME_DIR": str(self.client_run),
            "XDG_CONFIG_HOME": str(self.client_home / ".config"),
            "XDG_STATE_HOME": str(self.client_home / ".local/state"),
            "XDG_DATA_HOME": str(self.client_home / ".local/share"),
            "LANG": "C.UTF-8",
        }
        if self.fault:
            env["BOLTTY_CONTROL_FAULT"] = self.fault
        return env

    def cli(self, cli: Path, *arguments: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [str(cli), *arguments], env=self.client_env(), capture_output=True, text=True, timeout=60, check=False
        )

    def ssh_calls(self) -> list[list[str]]:
        if not self.calls.exists():
            return []
        return [json.loads(line) for line in self.calls.read_text().splitlines() if line.strip()]

    def connections(self) -> int:
        return self.log.read_text(errors="replace").count("Connection from 127.0.0.1")

    def accepted(self) -> int:
        return self.log.read_text(errors="replace").count("Accepted publickey")

    def close(self) -> None:
        """Stops sshd and every process the rig started, including the remote server that outlives its bridge."""
        try:
            os.kill(self.sshd_pid, 15)
        except ProcessLookupError:
            pass
        end_processes_under([self.work, self.client_run])
        shutil.rmtree(self.client_run, ignore_errors=True)


# ---------------------------------------------------------------- the user's own server stays untouched


def owner_socket() -> Path:
    runtime = os.environ.get("XDG_RUNTIME_DIR") or f"/run/user/{os.getuid()}"
    return Path(runtime) / "boltty/server.sock"


def clients_of(path: Path) -> set[int]:
    """Pids of the processes holding the client end of a connection to the Unix socket bound at `path`."""
    lines = subprocess.run(["ss", "-xpH"], capture_output=True, text=True, check=False).stdout.splitlines()
    rows = [line.split() for line in lines]
    peers = {row[7] for row in rows if len(row) >= 8 and row[4] == str(path)}
    pids: set[int] = set()
    for row in rows:
        if len(row) >= 9 and row[5] in peers:
            for part in " ".join(row[8:]).split("pid=")[1:]:
                pids.add(int(part.split(",")[0]))
    return pids


def names_folder(pid: int, folder: Path) -> bool:
    try:
        return str(folder).encode() in Path(f"/proc/{pid}/environ").read_bytes()
    except OSError:
        return False


# ---------------------------------------------------------------- the suite


class Suite:
    def __init__(self, server: Path | None, keep: bool, fault: str | None = None) -> None:
        self.keep = keep
        self.fault = fault
        self.cli: Path | None = None
        self.old_server: Path | None = None
        self.work = Path(tempfile.mkdtemp(prefix="ssh-"))
        self.server = pin_binaries([server], self.work / "pin")[0] if server else None
        self.results: dict[str, bool] = {}
        self.static: Path | None = None
        self.trespass: list[str] = []
        self.count = 0

    def rig(self, remote_env: dict[str, str] | None = None) -> Rig:
        self.count += 1
        return Rig(self.work / f"rig{self.count}", self.server, self.fault, remote_env)

    def guard(self) -> None:
        """T1's evidence: a process of this run connected to the user's own server."""
        for pid in clients_of(owner_socket()):
            if names_folder(pid, self.work):
                self.trespass.append(f"pid {pid}: {Path(f'/proc/{pid}/cmdline').read_bytes()[:120]!r}")

    def run(self, number: str, name: str, check: Callable[[Suite, Expect], None]) -> None:
        expect = Expect()
        try:
            check(self, expect)
        except Fail as error:
            expect.problems.append(str(error))
        except Exception as error:  # noqa: BLE001  (a harness fault must show as such)
            expect.problems.append(f"HARNESS ERROR {error!r}")
        self.guard()
        self.results[number] = not expect.problems
        if expect.problems:
            print(f"FAIL {number} {name}: {'; '.join(expect.problems)[:900]}", flush=True)
        else:
            print(f"PASS {number} {name}", flush=True)


def t0(suite: Suite, expect: Expect) -> None:
    rig = suite.rig()
    try:
        done = rig.ssh('echo "$HOME"; echo "$XDG_RUNTIME_DIR"; command -v boltty-server || echo none')
        lines = done.stdout.splitlines()
        expect.equal("exit status", done.returncode, 0)
        expect.equal(
            "HOME, XDG_RUNTIME_DIR, boltty-server",
            lines[-3:],
            [str(rig.home), str(rig.run), str(rig.rbin / "boltty-server") if suite.server else "none"],
        )
        expect.equal("logins in the sshd log", rig.accepted(), 1)
    finally:
        rig.close()


def t1(suite: Suite, expect: Expect) -> None:
    expect.equal("this run's processes connected to the user's own server", suite.trespass, [])


def r12(suite: Suite, expect: Expect) -> None:
    folder = need(suite.static, "no static build given (--static DIR)")
    assert folder is not None
    programs = [folder / name for name in ("boltty-server", "boltty-cli")]
    for program in programs:
        if not program.is_file():
            expect.that(False, f"no {program.name} in {folder}")
            continue
        kind = subprocess.run(["file", "-b", str(program)], capture_output=True, text=True, check=False).stdout
        expect.that("statically linked" in kind, f"{program.name}: {kind.strip()}")
        dynamic = subprocess.run(["readelf", "-d", str(program)], capture_output=True, text=True, check=False).stdout
        expect.that("(NEEDED)" not in dynamic, f"{program.name} names libraries it needs")
        expect.that(b"/home/" not in program.read_bytes(), f"{program.name} holds /home/")
    for name in ("LICENSE-MIT", "LICENSE-APACHE", "NOTICE"):
        expect.that((folder / name).is_file(), f"no {name}")
    notice = folder / "NOTICE"
    expect.that(notice.is_file() and "musl" in notice.read_text(errors="replace"), "NOTICE does not name musl")
    server = programs[0]
    machine = subprocess.run(["file", "-b", str(server)], capture_output=True, text=True, check=False).stdout
    if "aarch64" in machine:
        if shutil.which("qemu-aarch64") is None:
            print("note R12: aarch64 build checked by its ELF only (no qemu-aarch64 here)", flush=True)
        return
    if server.is_file():
        served_hello(suite, server, expect)


def served_hello(suite: Suite, server: Path, expect: Expect) -> None:
    """The static server with an empty environment: hello within 10 s, then a command's output and exit code."""
    work = suite.work / "static-run"
    work.mkdir(mode=0o700)
    sock = work / "s"
    process = subprocess.Popen(
        ["/usr/bin/env", "-i", f"HOME={work}", str(server), "--socket", str(sock)],
        cwd=work,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        stderr=(work / "server.err").open("wb"),
        start_new_session=True,
    )
    try:
        ready = wait(lambda: sock.exists() and Path(str(sock) + ".owner").exists(), 10)
        expect.that(ready, "no socket within 10 s")
        if not ready:
            return
        owner = Conn(sock)
        owner.call(3, "auth", token=Path(str(sock) + ".owner").read_text().strip())
        owner.call(3, "hello")
        tab = owner.call(1, "open_tab", rows=24, cols=80, allow_agent=False)["tab_id"]
        command = owner.call(1, "run", tab_id=tab, argv=["/bin/sh", "-c", "printf hello; exit 3"], cwd=str(work))
        done = owner.call(1, "wait", tab_id=tab, command_id=command["command_id"], timeout_ms=10000)
        output = owner.call(1, "get_output", tab_id=tab, command_id=command["command_id"], encoding="utf8")
        text = output.get("text") if isinstance(output.get("text"), str) else output.get("data", "")
        if output.get("encoding") == "base64":
            text = base64.b64decode(text).decode(errors="replace")
        expect.equal("exit code", done.get("exit_code"), 3)
        expect.equal("output", text, "hello")
    finally:
        os.killpg(process.pid, 15)
        process.wait(10)


# ---------------------------------------------------------------- lanes


class Bridge:
    """The gate as the near side of a lane stream over one `ssh -T gate`."""

    def __init__(self, rig: Rig, magic: bytes = MAGIC) -> None:
        self.rig = rig
        self.process = subprocess.Popen(
            ["ssh", "-T", "-o", "BatchMode=yes", "gate", rig.remote_command],
            env=dict(os.environ, PATH=rig.client_path),
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
        assert self.process.stdin and self.process.stdout
        self.out = self.process.stdin
        self.lock = threading.Lock()
        self.data: dict[int, bytearray] = {}
        self.closed: dict[int, str] = {}
        self.error: str | None = None
        self.ended = threading.Event()
        self.magic_seen: bytes | None = None
        self.slow: dict[int, int] = {}  # lane -> bytes of credit to grant per 100 ms (R8)
        self.owed: dict[int, int] = {}
        self.next_lane = 1
        self.raw(magic)
        threading.Thread(target=self._read, daemon=True).start()
        threading.Thread(target=self._credit_slowly, daemon=True).start()

    def raw(self, data: bytes) -> None:
        with self.lock:
            self.out.write(data)
            self.out.flush()

    def frame(self, lane: int, kind: int, payload: bytes = b"", reserved: int = 0, length: int | None = None) -> None:
        size = len(payload) if length is None else length
        self.raw(struct.pack("<IBBH", lane, kind, reserved, size) + payload)

    def _read_exact(self, count: int) -> bytes | None:
        assert self.process.stdout
        chunks = b""
        while len(chunks) < count:
            got = self.process.stdout.read(count - len(chunks))
            if not got:
                return None
            chunks += got
        return chunks

    def _read(self) -> None:
        try:
            self.magic_seen = self._read_exact(8)
            if self.magic_seen != MAGIC:
                return
            while True:
                header = self._read_exact(8)
                if header is None:
                    return
                lane, kind, _, length = struct.unpack("<IBBH", header)
                payload = self._read_exact(length) if length else b""
                if payload is None:
                    return
                if kind == DATA:
                    self.data.setdefault(lane, bytearray()).extend(payload)
                    if lane in self.slow:
                        self.owed[lane] = self.owed.get(lane, 0) + len(payload)
                    else:
                        self.frame(lane, CREDIT, struct.pack("<I", len(payload)))
                elif kind == CLOSE:
                    self.closed[lane] = payload.decode(errors="replace")
                elif kind == ERROR:
                    self.error = payload.decode(errors="replace")
        except (OSError, ValueError):
            return
        finally:
            self.ended.set()

    def _credit_slowly(self) -> None:
        while not self.ended.is_set():
            time.sleep(0.1)
            for lane, step in list(self.slow.items()):
                grant = min(step, self.owed.get(lane, 0))
                if grant:
                    self.owed[lane] -= grant
                    try:
                        self.frame(lane, CREDIT, struct.pack("<I", grant))
                    except OSError:
                        return

    def open(self) -> int:
        lane = self.next_lane
        self.next_lane += 1
        self.frame(lane, OPEN)
        return lane

    def send(self, lane: int, message: dict) -> None:
        line = (json.dumps(message) + "\n").encode()
        for start in range(0, len(line), MAX_PAYLOAD):
            self.frame(lane, DATA, line[start : start + MAX_PAYLOAD])

    def line(self, lane: int, timeout: float = 10) -> dict:
        """The lane's next reply line."""
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            buffer = self.data.get(lane, bytearray())
            if b"\n" in buffer:
                end = buffer.index(b"\n")
                text = bytes(buffer[:end])
                del buffer[: end + 1]
                return json.loads(text)
            if lane in self.closed or self.ended.is_set():
                need(False, f"lane {lane} ended: {self.closed.get(lane)!r} {self.error!r}")
            time.sleep(0.002)
        need(False, f"lane {lane}: no reply within {timeout} s")
        raise AssertionError

    def call(self, lane: int, version: int, op: str, timeout: float = 10, **arguments: object) -> dict:
        self.seq = getattr(self, "seq", 0) + 1
        self.send(lane, dict(v=version, id=str(self.seq), op=op, **arguments))
        reply = self.line(lane, timeout)
        need(reply.get("ok") is True, f"lane {lane} {op}: {reply.get('error')}")
        return reply.get("result") or {}

    def owner(self) -> int:
        """A new lane authenticated as the owner (the token lies in the remote side's runtime folder)."""
        lane = self.open()
        token_file = self.rig.run / "boltty/server.sock.owner"
        until(token_file.exists, "the remote server's token", 20)
        self.call(lane, 3, "auth", token=token_file.read_text().strip())
        return lane

    def kill(self) -> None:
        self.process.send_signal(signal.SIGKILL)
        self.process.wait(10)

    def close(self) -> None:
        if self.process.poll() is None:
            try:
                assert self.process.stdin
                self.process.stdin.close()
            except OSError:
                pass
            try:
                self.process.wait(5)
            except subprocess.TimeoutExpired:
                self.kill()


def lane_rows(bridge: Bridge, lane: int, tab: str) -> list[str]:
    return [str(line) for line in bridge.call(lane, 4, "screen", tab_id=tab).get("lines", [])]


def counted(bridge: Bridge, lane: int, tab: str) -> list[int]:
    lines: list[str] = []
    offset = 0
    while True:
        page = bridge.call(lane, 3, "history", tab_id=tab, offset=offset, limit=64)
        got = page.get("lines") or []
        lines += [line if isinstance(line, str) else str(line.get("text", "")) for line in got]
        offset += len(got)
        if len(got) < 64:
            break
    lines += lane_rows(bridge, lane, tab)
    return [int(m.group(1)) for line in lines if (m := re.fullmatch(r"\s*C(\d+)\s*", line))]


def r1(suite: Suite, expect: Expect) -> None:
    rig = suite.rig()
    first = Bridge(rig)
    try:
        lane = first.owner()
        pid = int(first.call(lane, 3, "hello")["server_pid"])
        tab = first.call(lane, 1, "open_tab", rows=24, cols=80, allow_agent=False)["tab_id"]
        first.call(lane, 1, "run", tab_id=tab, argv=["bash", "--norc", "-i"], cwd=str(rig.home))
        time.sleep(1)
        counter = "i=0; while :; do echo C$i; i=$((i+1)); sleep 0.1; done\r"
        first.call(lane, 3, "input", tab_id=tab, data=base64.b64encode(counter.encode()).decode())
        time.sleep(1.5)
        before = max(counted(first, lane, tab) or [-1])
        first.kill()
        time.sleep(1)
        expect.that(Path(f"/proc/{pid}").exists(), "the server ended with the bridge")
        second = Bridge(rig)
        try:
            lane = second.owner()
            expect.equal("server pid", int(second.call(lane, 3, "hello")["server_pid"]), pid)
            tabs = [t.get("tab_id") for t in second.call(lane, 1, "list_tabs").get("tabs", [])]
            expect.that(tab in tabs, f"tab {tab} not listed: {tabs}")
            time.sleep(2.5)
            # Stop the counter and let the pane go quiet first: read while it prints, a line can scroll from the
            # screen into the history between the history read and the screen read, a gap the gate would make.
            second.call(lane, 3, "input", tab_id=tab, data=base64.b64encode(b"\x03").decode())
            time.sleep(1.0)
            numbers = counted(second, lane, tab)
            expect.that(
                bool(numbers) and numbers == list(range(numbers[0], numbers[0] + len(numbers))),
                f"counter not whole: {numbers[:4]}...{numbers[-4:]}, gaps or repeats "
                f"{[(x, y) for x, y in itertools.pairwise(numbers) if y != x + 1][:6]}",
            )
            expect.that(bool(numbers) and numbers[-1] >= before + 20, f"{before} before, last {numbers[-1:]}")
        finally:
            second.close()
    finally:
        first.close()
        rig.close()


def r7a(suite: Suite, expect: Expect) -> None:
    rig = suite.rig()
    bridge = Bridge(rig)
    try:
        answered = 0
        for _ in range(26):
            lane = bridge.owner()
            bridge.call(lane, 3, "hello")
            bridge.call(lane, 1, "list_tabs")
            answered += 1
        expect.equal("lanes answering", answered, 26)
        expect.equal("logins in the sshd log", rig.accepted(), 1)
    finally:
        bridge.close()
        rig.close()


def echo_ms(bridge: Bridge, typer: int, watcher: int, tab: str, word: str) -> float:
    """Milliseconds from sending `word` into the cat tab to seeing it on the watcher lane's screen."""
    started = time.monotonic()
    # Owner request ids rise on each connection; one counter for every lane keeps them rising.
    bridge.seq = getattr(bridge, "seq", 0) + 1
    bridge.send(
        typer,
        {"v": 3, "id": str(bridge.seq), "op": "input", "tab_id": tab, "data": base64.b64encode(word.encode()).decode()},
    )
    # The screen read may mask a word's last character (as the sessions gate's X5 notes): match the rest.
    while time.monotonic() - started < 5:
        if any(word[:-1] in row for row in lane_rows(bridge, watcher, tab)):
            return (time.monotonic() - started) * 1000
        time.sleep(0.003)
    return 5000.0


def r8(suite: Suite, expect: Expect) -> None:
    rig = suite.rig()
    bridge = Bridge(rig)
    try:
        # The loaded lane gets the lowest id, so a writer that serves lanes in id order meets it first.
        busy = bridge.owner()
        typer, watcher = bridge.owner(), bridge.owner()
        tab = bridge.call(typer, 1, "open_tab", rows=24, cols=80, allow_agent=False)["tab_id"]
        bridge.call(typer, 1, "run", tab_id=tab, argv=["cat"], cwd=str(rig.home))
        # The typer's input replies are read off its lane as they come, so they never fill its window.
        threading.Thread(target=lambda: drain(bridge, typer), daemon=True).start()
        time.sleep(1)
        calm = echo_ms(bridge, typer, watcher, tab, "calmecho")
        need(calm <= 50, f"calibration: echo {calm:.0f} ms with nothing else running; the machine is too busy")
        revision = bridge.call(busy, 3, "workspace_get").get("revision")
        bridge.seq += 1
        bridge.send(
            busy, {"v": 3, "id": str(bridge.seq), "op": "workspace_wait", "after": revision, "timeout_ms": 1000}
        )
        time.sleep(0.1)
        waiting = echo_ms(bridge, typer, watcher, tab, "waitecho")
        expect.that(waiting <= 100, f"echo {waiting:.0f} ms while a lane waits 1 s")
        bridge.line(busy, 5)
        big = bridge.call(busy, 1, "open_tab", rows=100, cols=500, allow_agent=False)["tab_id"]
        bridge.slow[busy] = 65536
        bridge.seq += 1
        bridge.send(busy, {"v": 3, "id": str(bridge.seq), "op": "snapshot", "tab_id": big})
        time.sleep(0.2)
        loaded = echo_ms(bridge, typer, watcher, tab, "bigecho")
        expect.that(loaded <= 100, f"echo {loaded:.0f} ms while a lane receives a large snapshot")
        bridge.slow.pop(busy)
        grant = bridge.owed.pop(busy, 0)
        if grant:
            bridge.frame(busy, CREDIT, struct.pack("<I", grant))
        until(lambda: bridge.data.get(busy, b"").count(b"\n") >= 1, "the slowed snapshot arrives", 60)
        bridge.data[busy] = bytearray()
        # (d) A backlog with full credit: eight large snapshots asked at once, so a writer that sends one lane's whole
        # pending data before the next lane's holds the echo behind megabytes.
        for _ in range(8):
            bridge.seq += 1
            bridge.send(busy, {"v": 3, "id": str(bridge.seq), "op": "snapshot", "tab_id": big})
        time.sleep(0.05)
        flooded = echo_ms(bridge, typer, watcher, tab, "floodecho")
        expect.that(flooded <= 100, f"echo {flooded:.0f} ms while a lane receives eight large snapshots")
        until(lambda: bridge.data.get(busy, b"").count(b"\n") >= 8, "the eight snapshots arrive", 120)
        size = len(bridge.data.get(busy, b"")) // 8
        print(
            f"measured R8: calm {calm:.0f} ms, waiting {waiting:.0f} ms, loaded {loaded:.0f} ms, "
            f"flooded {flooded:.0f} ms; one snapshot {size} bytes",
            flush=True,
        )
        need(size >= 2 << 20, f"a snapshot of {size} bytes is under the 2 MiB the check needs")
    finally:
        bridge.close()
        rig.close()


def drain(bridge: Bridge, lane: int) -> None:
    while not bridge.ended.is_set():
        buffer = bridge.data.get(lane, bytearray())
        if b"\n" in buffer:
            del buffer[: buffer.index(b"\n") + 1]
        time.sleep(0.005)


def ended_with(bridge: Bridge) -> str | None:
    """Waits for the stream to end; the ERROR text it carried, if any."""
    need(bridge.ended.wait(10), "the stream did not end")
    return bridge.error


def same_server(rig: Rig, pid: int, expect: Expect, label: str) -> None:
    bridge = Bridge(rig)
    try:
        lane = bridge.owner()
        expect.equal(f"{label}: server pid", int(bridge.call(lane, 3, "hello")["server_pid"]), pid)
    finally:
        bridge.close()


def r11(suite: Suite, expect: Expect) -> None:
    rig = suite.rig()
    try:
        first = Bridge(rig)
        try:
            lane = first.owner()
            pid = int(first.call(lane, 3, "hello")["server_pid"])
        finally:
            first.close()
        cases: list[tuple[str, Callable[[Bridge], None], str]] = [
            ("payload", lambda b: b.frame(1, DATA, b"x" * 16385), "bad frame: payload over 16384"),
            (
                "reserved",
                lambda b: (b.frame(1, OPEN), b.frame(1, DATA, b"{}\n", reserved=1)),
                "bad frame: reserved byte set",
            ),
            ("kind", lambda b: b.frame(1, 9), "bad frame: unknown kind 9"),
            ("unopened", lambda b: b.frame(7, DATA, b"{}\n"), "bad frame: lane 7"),
            (
                "credit",
                lambda b: (b.frame(1, OPEN), b.frame(1, CREDIT, struct.pack("<I", 1 << 31))),
                "bad frame: lane 1 credit",
            ),
        ]
        for label, plant, text in cases:
            bridge = Bridge(rig)
            try:
                until(lambda bridge=bridge: bridge.magic_seen is not None, f"{label}: the far side's magic", 10)
                plant(bridge)
                expect.equal(label, ended_with(bridge), text)
            finally:
                bridge.close()
            same_server(rig, pid, expect, label)
        bridge = Bridge(rig)
        try:
            first_lane = bridge.owner()
            for _ in range(255):
                bridge.open()
            extra = bridge.open()
            got = wait(lambda: bridge.closed.get(extra), 10)
            expect.equal("the 257th lane", got, "too many lanes")
            expect.that("server_pid" in bridge.call(first_lane, 3, "hello"), "lane 1 stopped answering")
        finally:
            bridge.close()
        bridge = Bridge(rig)
        try:
            until(lambda: bridge.magic_seen is not None, "half header: the far side's magic", 10)
            bridge.raw(b"\x01\x00\x00")
            assert bridge.process.stdin
            bridge.process.stdin.close()
            expect.equal("input ending mid-header", ended_with(bridge), None)
        finally:
            bridge.close()
        bridge = Bridge(rig, magic=b"NOTLANES")
        try:
            bridge.process.wait(10)
            assert bridge.process.stderr
            err = bridge.process.stderr.read().decode(errors="replace").strip()
            expect.equal("another magic: exit status", bridge.process.returncode, 2)
            expect.that(err.endswith(": not a lane stream"), f"another magic: stderr {err!r}")
        finally:
            bridge.close()
        same_server(rig, pid, expect, "at the end")
    finally:
        rig.close()


def cli_of(suite: Suite) -> Path:
    cli = need(suite.cli, "no boltty-cli given (--cli)")
    assert cli is not None
    return cli


def r4(suite: Suite, expect: Expect) -> None:
    cli = cli_of(suite)
    rig = suite.rig()
    try:
        done = rig.cli(cli, "connect", "gate-stranger")
        expect.equal("exit status", done.returncode, 1)
        expect.that("Permission denied (publickey)." in done.stderr, f"stderr {done.stderr.strip()[-300:]!r}")
        time.sleep(0.5)
        expect.equal("connections in the sshd log", rig.connections(), 1)
    finally:
        rig.close()


PLAN_OPTIONS = ("ControlMaster=auto", "ControlPersist=60", "ServerAliveInterval=15", "ServerAliveCountMax=3")


def r7c(suite: Suite, expect: Expect) -> None:
    cli = cli_of(suite)
    rig = suite.rig()
    try:
        done = rig.cli(cli, "connect", "gate")
        expect.equal("exit status", done.returncode, 0)
        expect.equal("stderr", done.stderr.strip()[-400:], "")
        token = rig.run / "boltty/server.sock.owner"
        pid = None
        if token.exists():
            owner = Conn(rig.run / "boltty/server.sock")
            owner.call(3, "auth", token=token.read_text().strip())
            pid = int(owner.call(3, "hello")["server_pid"])
        expect.that(
            re.fullmatch(rf"Session server on gate: version \S+, pid {pid}, \d+ panes?\.", done.stdout.strip())
            is not None,
            f"stdout {done.stdout.strip()!r} (server pid {pid})",
        )
        calls = rig.ssh_calls()
        expect.equal("ssh calls", len(calls), 1)
        argv = calls[0] if calls else []
        expect.equal("the end of the ssh call", argv[-3:], ["--", "gate", rig.remote_command])
        joined = " ".join(argv)
        for option in PLAN_OPTIONS:
            expect.that(option in joined, f"no {option} in {argv}")
        control = next((a.split("=", 1)[1] for a in argv if a.startswith("ControlPath=")), "")
        expect.that(control.startswith(str(rig.client_run)), f"ControlPath {control!r} not in the client's runtime")
        listening = subprocess.run(["ss", "-ltnpH"], capture_output=True, text=True, check=False).stdout
        expect.that("boltty" not in listening, "a Boltty program listens on a TCP port")
    finally:
        rig.close()


def r9(suite: Suite, expect: Expect) -> None:
    cli = cli_of(suite)
    rig = suite.rig()
    try:
        cases = {
            "-x": "boltty-cli: a host name cannot start with “-”",
            "": "boltty-cli: a host name cannot be empty",
            "a b": "boltty-cli: a host name cannot hold a space",
            "a\x01b": "boltty-cli: a host name cannot hold a control character",
        }
        for host, text in cases.items():
            done = rig.cli(cli, "connect", host)
            expect.equal(f"{host!r}", (done.returncode, done.stderr.splitlines()), (2, [text]))
        expect.equal("ssh calls", rig.ssh_calls(), [])
    finally:
        rig.close()


def runtime_of(control_bytes: int, letter: str = "x") -> Path:
    """A new, empty runtime folder whose control folder (<it>/boltty/ssh) is `control_bytes` long in UTF-8 bytes;
    `letter` pads the name (a two-byte letter counts twice)."""
    base = Path(os.environ.get("TMPDIR", "/tmp"))
    stem = f"{base}/r{os.getpid() % 10000:04d}"
    pad = control_bytes - len(f"{stem}/boltty/ssh".encode())
    need(pad >= 2, f"TMPDIR {base} is too long to build a {control_bytes}-byte control folder")
    width = len(letter.encode())
    name = letter * (pad // width) + "x" * (pad % width)
    folder = Path(f"{stem}{name}")
    folder.mkdir(mode=0o700)
    need(len(str(folder / "boltty/ssh").encode()) == control_bytes, f"built {folder} wrong")
    return folder


def r9b(suite: Suite, expect: Expect) -> None:
    cli = cli_of(suite)
    rig = suite.rig()
    own = rig.client_run
    try:
        for label, size, letter in (("49 bytes", 49, "x"), ("50 bytes", 50, "x"), ("50 bytes with é", 50, "é")):
            runtime = runtime_of(size, letter)
            try:
                rig.client_run = runtime
                before = len(rig.ssh_calls())
                done = rig.cli(cli, "connect", "gate")
                control = runtime / "boltty/ssh"
                if size <= 49:
                    expect.equal(f"{label}: exit status", done.returncode, 0)
                    expect.that(done.stdout.startswith("Session server on gate: "), f"{label}: {done.stdout!r}")
                    continue
                text = (
                    f"boltty-cli: {control} is too long for ssh's connection sockets ({size} bytes, at most 49); "
                    "set XDG_RUNTIME_DIR to a shorter folder"
                )
                expect.equal(f"{label}", (done.returncode, done.stderr.splitlines()), (1, [text]))
                expect.equal(f"{label}: ssh calls", len(rig.ssh_calls()) - before, 0)
                expect.that(not control.exists(), f"{label}: the control folder was made")
            finally:
                shutil.rmtree(runtime, ignore_errors=True)
    finally:
        rig.client_run = own
        rig.close()


# ---------------------------------------------------------------- connect HOST SESSION in this terminal


HELP = [
    "usage: boltty-cli COMMAND",
    (
        "  connect HOST [SESSION]: a window for the session server on HOST, over ssh (SESSION shown first); without a "
        "display, its version, pid and pane count, or SESSION attached in this terminal"
    ),
]


class Remote:
    """The rig's remote server, started through one `connect gate`, and the gate's owner connection to it."""

    def __init__(self, rig: Rig, cli: Path) -> None:
        done = rig.cli(cli, "connect", "gate")
        need(done.returncode == 0, f"connect gate (status): {done.returncode} {done.stderr.strip()[-200:]!r}")
        token = rig.run / "boltty/server.sock.owner"
        need(wait(token.exists, 10), "the remote server has no owner token")
        self.owner = Conn(rig.run / "boltty/server.sock")
        self.owner.call(3, "auth", token=token.read_text().strip())
        self.hello = self.owner.call(3, "hello")

    def session(self, name: str) -> str:
        reply = self.owner.call(3, "session_new", name=name, argv=["bash", "-i"], cwd="/")
        time.sleep(0.8)
        return str(reply["tab_id"])

    def rows(self, tab: str) -> list[str]:
        return [str(line) for line in self.owner.call(4, "screen", tab_id=tab).get("lines", [])]

    def alive(self, tab: str) -> bool:
        return tab not in (self.owner.call(3, "finished_shells").get("tab_ids") or [])


class LocalServer:
    """A private server on the client's default socket (its own runtime folder), with its own `alpha`: what a client
    that wrongly attaches locally would reach."""

    def __init__(self, rig: Rig, server: Path) -> None:
        folder = rig.client_run / "boltty"
        folder.mkdir(mode=0o700, exist_ok=True)
        self.sock = folder / "server.sock"
        self.process = subprocess.Popen(
            [str(server), "--socket", str(self.sock)],
            env={**rig.client_env(), "BOLTTY_CONTROL_FAULT": ""},
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            start_new_session=True,
        )
        token = Path(str(self.sock) + ".owner")
        need(wait(token.exists, 10), "the local server did not start")
        self.owner = Conn(self.sock)
        self.owner.call(3, "auth", token=token.read_text().strip())
        self.owner.call(3, "session_new", name="alpha", argv=["bash", "-i"], cwd="/")


def attach(rig: Rig, cli: Path, host: str, name: str) -> Attached:
    return Attached(cli, ["connect", host, name], rig.client_env())


def terminal_left(a: Attached, expect: Expect, label: str, last: str, code: int, within: float = 8) -> None:
    """P2b's leaving checks: exit status, termios, main screen, modes off, cursor shown, the last line."""
    got = a.exited(within)
    expect.equal(f"{label}: exit", got, code)
    time.sleep(0.3)
    vt = a.screen()
    expect.that(termios.tcgetattr(a.slave) == a.before, f"{label}: terminal settings not restored")
    expect.that(not vt.alt, f"{label}: still on the alternate screen")
    expect.equal(f"{label}: modes left on", sorted(vt.modes & RESTORED_MODES), [])
    expect.that(vt.cursor_shown, f"{label}: cursor hidden")
    lines = [line for line in vt.lines() if line.strip()]
    if not expect.equal(f"{label}: last line", lines[-1] if lines else None, last):
        expect.problems.append(f"{label}: the output's end {a.text()[-160:]!r}")


def said(a: Attached) -> list[str]:
    """The pty's non-empty lines, a row that filled the whole width joined with the next (the terminal wrapped it)."""
    vt = a.screen()
    out: list[str] = []
    carry = ""
    for row in range(vt.rows):
        text = vt.text(row)
        if len(text.rstrip()) >= vt.cols:
            carry += text
            continue
        line = (carry + text).rstrip()
        carry = ""
        if line.strip():
            out.append(line)
    return out


def nothing_drawn(a: Attached) -> bool:
    return "\x1b[?1049h" not in a.text() and termios.tcgetattr(a.slave) == a.before


def r13(suite: Suite, expect: Expect) -> None:
    cli = cli_of(suite)
    old = need(suite.old_server, "no older boltty-server given (--old-server)")
    suite.count += 1
    rig = Rig(suite.work / f"rig{suite.count}", old, suite.fault, None)
    try:
        Remote(rig, cli).session("mixed")
        a = attach(rig, cli, "gate", "mixed")
        try:
            need(a.shows("mixed", 10), f"nothing drawn: {a.text()[-200:]!r}")
            a.write("echo r13-$((6*7))\r")
            drawn = wait(lambda: any(line.strip() == "r13-42" for line in said(a)), 5)
            expect.that(drawn, f"r13-42 not drawn: {said(a)[-4:]!r}")
            expect.that(a.process.poll() is None, "the client ended")
        finally:
            a.close()
    finally:
        rig.close()


def ca1(suite: Suite, expect: Expect) -> None:
    cli = cli_of(suite)
    rig = suite.rig()
    try:
        remote = Remote(rig, cli)
        tab = remote.session("alpha")
        local = LocalServer(rig, need(suite.server, "no server (--server)"))
        a = attach(rig, cli, "gate", "alpha")
        try:
            need(a.shows("alpha", 10), f"nothing drawn: {a.text()[-200:]!r}")
            status = a.screen().text(0)
            expect.that(status.rstrip().endswith(" gate"), f"status row {status!r}")
            a.write("echo ca-$((2+2))\r")
            expect.that(
                wait(lambda: any(row.strip() == "ca-4" for row in remote.rows(tab)), 5), "ca-4 not in HOST's pane"
            )
            a.write("\x00d")
            terminal_left(a, expect, "prefix d", "[detached from alpha]", 0)
            expect.that(remote.alive(tab), "alpha's shell on HOST ended")
        finally:
            a.close()
            local.process.kill()
    finally:
        rig.close()


def ca2(suite: Suite, expect: Expect) -> None:
    cli = cli_of(suite)
    rig = suite.rig()
    try:
        Remote(rig, cli).session("alpha")
        local = LocalServer(rig, need(suite.server, "no server (--server)"))
        try:
            text = "boltty-cli: no session named nope on gate"
            a = attach(rig, cli, "gate", "nope")
            try:
                expect.equal("in a terminal: exit", a.exited(15), 1)
                lines = said(a)
                expect.equal("in a terminal: output", lines, [text])
                expect.that(nothing_drawn(a), "in a terminal: something was drawn")
            finally:
                a.close()
            done = subprocess.run(
                [str(cli), "connect", "gate", "nope"],
                env=rig.client_env(),
                stdin=subprocess.DEVNULL,
                capture_output=True,
                text=True,
                timeout=60,
                check=False,
            )
            expect.equal("without a terminal", (done.returncode, done.stderr.strip()), (1, text))
        finally:
            local.process.kill()
    finally:
        rig.close()


def ca3(suite: Suite, expect: Expect) -> None:
    cli = cli_of(suite)
    rig = suite.rig()
    try:
        Remote(rig, cli).session("alpha")
        done = subprocess.run(
            [str(cli), "connect", "gate", "alpha"],
            env=rig.client_env(),
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            timeout=60,
            check=False,
        )
        expect.equal(
            "not a terminal",
            (done.returncode, done.stderr.splitlines()[:1]),
            (2, ["boltty-cli: attach needs a terminal for its input and output"]),
        )
    finally:
        rig.close()


def ca4(suite: Suite, expect: Expect) -> None:
    cli = cli_of(suite)
    rig = suite.rig()
    try:
        status = Attached(cli, ["connect", "gate-stranger"], rig.client_env())
        try:
            expect.equal("connect gate-stranger: exit", status.exited(30), 1)
            want = said(status)
        finally:
            status.close()
        need(want, "connect gate-stranger printed nothing")
        a = attach(rig, cli, "gate-stranger", "alpha")
        try:
            expect.equal("exit", a.exited(30), 1)
            expect.equal("output", said(a), want)
            expect.that(nothing_drawn(a), "something was drawn")
        finally:
            a.close()
    finally:
        rig.close()


def ca5(suite: Suite, expect: Expect) -> None:
    cli = cli_of(suite)
    rig = suite.rig()
    try:
        remote = Remote(rig, cli)
        tab = remote.session("alpha")
        a = attach(rig, cli, "gate", "alpha")
        try:
            need(a.shows("alpha", 10), "nothing drawn")
            serving = descendants(rig.sshd_pid)
            need(serving, "no sshd process serves the connection")
            for pid in serving:
                try:
                    os.kill(pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
            terminal_left(a, expect, "lost link", "[lost the connection to gate]", 1, within=2)
        finally:
            a.close()
        expect.that(remote.alive(tab), "alpha's shell on HOST ended with the link")
    finally:
        rig.close()


def ca6(suite: Suite, expect: Expect) -> None:
    cli = cli_of(suite)
    rig = suite.rig({"BOLTTY_GATE_HELLO": '{"client_view":false}'})
    try:
        remote = Remote(rig, cli)
        remote.session("alpha")
        version = (remote.hello.get("build") or {}).get("version") or remote.hello.get("version")
        need(version, f"the remote hello names no version: {remote.hello}")
        need(remote.hello.get("client_view") is not True, f"the old server's hello: {remote.hello}")
        a = attach(rig, cli, "gate", "alpha")
        try:
            expect.equal("exit", a.exited(15), 1)
            want = f"boltty-cli: gate runs boltty-server {version}; attaching from a terminal needs 2.1.0 there"
            expect.equal("output", said(a), [want])
            expect.that(nothing_drawn(a), "something was drawn")
        finally:
            a.close()
    finally:
        rig.close()


def descendants(pid: int) -> list[int]:
    found, queue = [], [pid]
    while queue:
        parent = queue.pop()
        kids = subprocess.run(["pgrep", "-P", str(parent)], capture_output=True, text=True, check=False).stdout.split()
        for kid in map(int, kids):
            found.append(kid)
            queue.append(kid)
    return found


def ca7(suite: Suite, expect: Expect) -> None:
    cli = cli_of(suite)
    rig = suite.rig()
    try:
        Remote(rig, cli).session("alpha")
        before = len(rig.ssh_calls())
        a = attach(rig, cli, "gate", "alpha")
        try:
            need(a.shows("alpha", 10), "nothing drawn")
            time.sleep(1)
            expect.equal("ssh calls by the client", len(rig.ssh_calls()) - before, 1)
            ssh = [p for p in descendants(a.process.pid) if Path(f"/proc/{p}/comm").read_text().strip() == "ssh"]
            expect.equal("ssh processes under the client", len(ssh), 1)
            a.write("\x00d")
            a.exited(5)
        finally:
            a.close()
    finally:
        rig.close()


def ca8(suite: Suite, expect: Expect) -> None:
    cli = cli_of(suite)
    rig = suite.rig()
    try:
        Remote(rig, cli).session("alpha")
        # The setup's `connect gate` left an ssh master (ControlPersist) that a client with the same runtime folder
        # would share, and a shared master asks nothing: this client gets a runtime folder of its own.
        own = rig.client_run
        rig.client_run = Path(tempfile.mkdtemp(prefix="c", dir=os.environ.get("TMPDIR", "/tmp")))
        end_processes_under([own])
        shutil.rmtree(own, ignore_errors=True)
        a = attach(rig, cli, "gate-ask", "alpha")
        try:
            question = "Are you sure you want to continue connecting"
            need(wait(lambda: question in a.text(), 15), f"no host key question: {a.text()[-300:]!r}")
            text = a.text()
            expect.that("\x1b[?1049h" not in text[: text.index(question)], "the alternate screen came before")
            expect.that(termios.tcgetattr(a.slave) == a.before, "the terminal was set up before the question")
            a.write("yes\r")
            expect.that(a.shows("alpha", 15), "answering yes did not attach")
            a.write("\x00d")
            a.exited(5)
        finally:
            a.close()
    finally:
        rig.close()


def ca9(suite: Suite, expect: Expect) -> None:
    cli = cli_of(suite)
    rig = suite.rig()
    try:
        for arguments in (["connect", "--help"], ["connect", "-h"], ["connect", "gate", "alpha", "--help"]):
            done = rig.cli(cli, *arguments)
            expect.equal(" ".join(arguments), (done.returncode, done.stdout.splitlines()), (0, HELP))
        expect.equal("ssh calls", rig.ssh_calls(), [])
    finally:
        rig.close()


CHECKS: dict[str, tuple[str, Callable[[Suite, Expect], None]]] = {
    "T0": ("private-remote", t0),
    "R1": ("reconnect-same-shells", r1),
    "R7a": ("lanes-one-login", r7a),
    "R8": ("typing-not-held", r8),
    "R11": ("broken-frames", r11),
    "R4": ("refused-key-once", r4),
    "R7c": ("connect-one-ssh", r7c),
    "R9": ("bad-hosts", r9),
    "R9b": ("runtime-too-long", r9b),
    "R12": ("static-builds", r12),
    "CA1": ("connect-attaches", ca1),
    "CA2": ("connect-no-session", ca2),
    "CA3": ("connect-no-terminal", ca3),
    "CA4": ("connect-refused", ca4),
    "CA5": ("connect-lost-link", ca5),
    "CA6": ("connect-old-server", ca6),
    "CA7": ("connect-one-ssh", ca7),
    "CA8": ("connect-ssh-asks-first", ca8),
    "CA9": ("connect-help", ca9),
    "R13": ("connect-mixed-rows", r13),
    "T1": ("owner-server-untouched", t1),
}


# Each planted fault (BOLTTY_CONTROL_FAULT) and the checks it must fail; every other check passes under it.
FAULTS: dict[str, list[str]] = {
    "bridge-ends-server": ["R1"],
    "bridge-serial": ["R8"],
    "no-size-check": ["R11"],
    "lane-per-channel": ["R7c"],
    "connect-attach-local": ["CA1", "CA2"],
    "connect-attach-second-ssh": ["CA7"],
    "connect-attach-raw-first": ["CA8"],
    "connect-attach-lost-stays": ["CA5"],
    "connect-attach-old-server": ["CA6"],
    "always-runs": ["R13"],
}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--server", help="the boltty-server program the remote side runs")
    parser.add_argument("--static", help="a folder holding the static tarball's files (R12)")
    parser.add_argument("--cli", help="the boltty-cli program (R4, R7c, R9)")
    parser.add_argument("--old-server", help="a boltty-server from before the compact snapshot rows (R13)")
    parser.add_argument("--fault", choices=FAULTS)
    parser.add_argument("--only", help="comma-separated check numbers (T0 and T1 always run)")
    parser.add_argument("--keep", action="store_true")
    arguments = parser.parse_args()
    wanted = arguments.only.split(",") if arguments.only else list(CHECKS)
    if unknown := [number for number in wanted if number not in CHECKS]:
        parser.error(f"unknown checks: {unknown}")
    wanted = ["T0"] + [n for n in wanted if n not in ("T0", "T1")] + ["T1"]
    take_lock(Path(__file__).resolve(), sys.argv[1:])
    server = Path(arguments.server).resolve() if arguments.server else None
    if server is not None and not server.is_file():
        print(f"{GATE}: FAIL no server binary at {server}")
        return 1
    suite = Suite(server, arguments.keep, arguments.fault)
    suite.cli = Path(arguments.cli).resolve() if arguments.cli else None
    suite.static = Path(arguments.static).resolve() if arguments.static else None
    if arguments.old_server:
        # A folder of its own: the pin keeps the file name, and the new boltty-server has the same one.
        suite.old_server = pin_binaries([arguments.old_server], suite.work / "pin-old")[0]
    try:
        for number in wanted:
            name, check = CHECKS[number]
            suite.run(number, name, check)
            if number == "T0" and not suite.results["T0"]:
                print(f"HARNESS T0: the remote side is not private; nothing else runs\n{GATE}: FAIL T0", flush=True)
                return 1
    finally:
        if not arguments.keep:
            shutil.rmtree(suite.work, ignore_errors=True)
    failed = [number for number, passed in suite.results.items() if not passed]
    print(f"{GATE}: " + (f"FAIL {' '.join(failed)}" if failed else "PASS"))
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
