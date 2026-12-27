#!/usr/bin/env python3
"""Restore after a restart gate: what a session server brings back after it was killed, and what it never does.

Usage: gate_restore.py --server SERVER [--cli CLI] [--fault NAME] [--only V1,V2] [--keep]

A reboot is a SIGKILL of a private server and of every process of its panes, the socket removed, then a new server on
the same socket with the same HOME, XDG_STATE_HOME, XDG_CONFIG_HOME and XDG_RUNTIME_DIR, all inside the check's own
folder under TMPDIR (set short by the gate environment). The user's own server, socket and config are never touched.
"Inspect" is an owner connection that sends no client id, which starts nothing; "a client attaches" is a v3 hello
with a client id. Restored panes get new ids: the gate matches them by tab order and split position.

Checks (expected values fixed before the build; texts from the approved restore mockup):
  V1  two tabs, the second split in three (columns 0.5, then rows 0.5), folders a b c, the first named alpha: after
      a reboot the same groups, axes, ratios (within 0.01), name and focus position; each shell in its folder;
      agent access off everywhere, no grants
  V2  a pane printed L1 to L50: L1..L50 faint in order, then the restored line (faint) exactly once, then a prompt;
      with restore_scrollback_lines 10 only L41..L50
  V2b restore_scrollback_lines 0: no saved text, the restored line, a prompt
  V3  a known token on one row, one wrapped over two rows, and the value of the server's GATE_TOKEN: in no file of
      the run, scanned every 50 ms while saves run, at the kill and after the restore; each shown masked
  V4  umask 022: the state folder 0700, every file in it 0600, temporary files included
  V5  a closed pane's file gone within 1.25 s and not back after a reboot; a planted file with no pane removed at the
      next start; cleared scrollback gone from its file within 1.25 s
  V6  restore_programs ["sleep 3001"], start: of panes running sleep 3001, sleep 3002 and nothing, exactly one sleep
      3001 again, in its pane's folder; no sleep 3002; a state file edited to "sleep 3001; touch PWNED" starts nothing
      and makes no PWNED; an empty list starts nothing
  V7  an agent with resume_command "gate-agent --continue": its log gains exactly one --continue line in the pane's
      folder; without one the log is unchanged; a pane in Blocks gets nothing typed
  V8  connect (default): inspected for 5 s, no sleep 3001; a client attaches: one within 20 s; a second client: still
      one; start: it runs with no client
  V9  save every 600 s: 100 keys and 1,000 lines write no scrollback for 30 s; server stop writes the last line within
      2 s; a client attaching then leaving writes it within 2 s
  V10 restore_scrollback_lines 0 on a running server: every .scrollback gone within 2 s, state.json kept; then
      restore_layout off: every file gone; after a reboot no tab (a server with nothing to restore opens none)
  V11 a truncated state.json: no tab and the notice "The saved tabs could not be read. Boltty started fresh.";
      a scrollback holding OSC 52, CSI, C0 and C1 bytes around kept-text: kept-text shown, no control byte on screen,
      no clipboard event; one over 1 MiB in the tab "api server": its tab back with no text and the notice; a folder
      removed: that pane in HOME with "~/<path> is gone: this pane opened in your home folder." and "Not started
      here: sleep 3001" as pane text, nothing started there; the other panes restore every time
  V12 a planted restoring marker: tabs and text back, nothing started, the notice "Tabs and output are back; no
      program was started. The server stopped while restoring last time."; the next reboot starts normally
  V13 a server on another socket restores nothing of the first; a 2.0 layout.json is restored once by a server on
      the default socket (tabs, no output, no starts) and removed; another socket leaves it alone
  V14 (with --handover) a handover keeping the shells: no restored line, no line twice, one sleep 3001, same pids
  V15 (with --app) Settings > Sessions, group "After a restart": Restore layout, Saved lines per pane, Save every,
      Programs to start again, Start programs and agents (When you first connect | As the server starts), in order;
      none on General; each writes its key; out of range the exact banner text and nothing written; Reset takes the
      key out; Restore layout off disables the rest; Settings > Agents: Resume command writes and an empty field
      takes resume_command out
  V16 a line printed while a save has read the pane's text and not finished (the save is held there through
      BOLTTY_GATE_SAVE_HOLD): in the file within 7 s; the pane then left alone for 11 s: the file not written again;
      the same with a server stop as soon as the held save goes on: in the file when the server has ended
  V17 the last line before the prompt, in the saved file: ending in the first one or four characters of GATE_TOKEN's
      value, whole; holding the whole value, as stars; holding the first line of a secret of two lines, as stars. Text
      that may go on, its program still running, never shows the beginning of the value: at the cursor; filling the
      row up to the pane's edge; wrapped over it; above a prompt mark that the program printed itself, also when
      that is the pane's first process or the shell runs a built-in command
  V18 a folder of the saved tabs that others can write to (mode 0777; the state folder's boltty, then the socket's own):
      (a) at the start: every saved file is there after 3 s with the same bytes, and one notice holds "chmod go-w
      <that folder>"; after that chmod and 3 s more, a reboot brings both tabs back with their text;
      (b) on a running server: the notice comes within 8 s of new output and stays the only one for 11 s; after the
      chmod, with no new output, the text printed meanwhile is in its pane's file within 7 s, and a tab opened
      meanwhile is in state.json; after a reboot all three tabs are back;
      (c) at the start, and a tab opened and used before the chmod: the saved files keep their bytes for 8 s;
      within 8 s of the chmod both old tabs are back beside the new one, each with its text; a reboot 8 s after the
      chmod brings back all three, each with its text;
      (d) at the start, a tab opened, a new build at the server's path: update_server answers update_refused with
      "chmod go-w <that folder>" (and with --cli, `update-server` exits 1 with it on standard error); the open pane and
      the saved files stay as they were. After the chmod, the old tabs back, update_server goes ahead and all three
      panes are there
  V19 saved tabs that cannot be used at the start for another reason. One tab is opened and used at once, and for 8 s no
      saved file is written, moved or removed:
      (a) the disk is full (a file system of 1 MiB of its own, mounted for the check, with no byte left, then with two
      free blocks of 4 KiB: enough for one file of a new save, not for all of them): one notice
      says so ("No space left on device" or "disk is full"); within 8 s of there being room again both old tabs are
      back beside the new one, each with its text, on the same server; a reboot brings back all three;
      (b) state.json may not be read (mode 0000): one notice names the file, with "Permission denied" or a chmod; once
      it is 0600 again, as in (a);
      (c) state.json is damaged: cut in half, then with a version nobody knows. V11's notice comes once, and one more
      names a path that holds the damaged file. The bytes of every file saved before are still in a file (0600) under
      the state folder's boltty, also after a reboot, which brings the new tab back; within 3 s of
      restore_scrollback_lines 0 only those of state.json are, and within 3 s of restore_layout off none

Planted faults (BOLTTY_CONTROL_FAULT on the server) and the checks each must fail, all others passing:
  restored-pane-in-home V1, restored-line-missing V2 V2b, restored-not-dimmed V2, unmasked-save V3,
  rows-masked-one-by-one V3, world-readable V4, files-kept V5, any-command-run V6, state-line-typed V6,
  resume-guessed V7, started-before-client V8, written-on-output V9, files-left V10 V19, raw-bytes-shown V11,
  all-or-nothing V11, programs-restarted V12, socket-ignored V13, handover-as-restart V14; in the window:
  restore-row-not-written V15, restore-layout-in-general V15; saved-time-after-text V16,
  last-line-undecided V17, open-text-finished V17, any-mark-finishes V17; open-state-files-removed V18,
  open-state-folder-unsaid V18 V19, unsaved-output-forgotten V18 (text a save could not write counts as written),
  update-drops-held-tabs V18; failed-restore-goes-on V19 (a start that cannot read or write goes on as if nothing was
  saved), saved-files-swapped-singly V19 (a new save replaces the old files one by one), damaged-state-dropped V19,
  held-tabs-wait-for-restart V18 V19 (they come back only at the next start)

Prints "PASS Vn name" or "FAIL Vn name: why" per check, then "gate-restore: PASS" (exit 0) or "gate-restore: FAIL
Vn ..." (exit 1).
"""

from __future__ import annotations

import argparse
import base64
import contextlib
import datetime
import json
import os
import pwd
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "window-chrome"))
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
from boltty_gate_app import pin_binaries
from gate_processes import end_processes_under
from gate_sessions_p1 import Sessions, error_of, raw_call
from pane_gate_kit import Conn, Expect, Fail, need, take_lock, until, wait

GATE = "gate-restore"
RESTORED = re.compile(
    r"── Restored after restart · saved (today \d\d:\d\d|yesterday \d\d:\d\d|on \d{4}-\d\d-\d\d \d\d:\d\d) ──"
)
FRESH = "The saved tabs could not be read. Boltty started fresh."
INTERRUPTED = "Tabs and output are back; no program was started. The server stopped while restoring last time."
TOO_LARGE = "Saved output of 1 pane was not restored: \u201capi server\u201d (larger than 1 MiB). Its tab is back."
TOKEN_ROW = "ghp_" + "Rq7XoP2mN8vL4kT9wZ3yB6cD1fH5jG0aS2eU"
TOKEN_WRAP = "ghp_" + "Wd4Kp8Nq2Lx6Mz0Vb3Jc7Hf1Gt5Ys9Ra2Ue"
GATE_TOKEN = "gate-secret-" + "a7f3c9e1b5d2f8a4c6e0b9d3"
STYLE_FAINT = 2
AGENT_SCRIPT = """#!/bin/sh
printf '%s\\t%s\\n' "$*" "$PWD" >> "$GATE_AGENT_LOG"
exec sleep 3003
"""


def socket_id(path: str) -> str:
    """FNV-1a 64 of the socket path's bytes, as the state folder's name."""
    value = 0xCBF29CE484222325
    for byte in path.encode():
        value = ((value ^ byte) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return f"{value:016x}"


def split_word(word: str) -> str:
    """`word` as the shell reads it but never written whole in the typed line (so the shell's own history file does
    not hold it): two quoted halves."""
    half = len(word) // 2
    return f"'{word[:half]}''{word[half:]}'"


def b64(text: str | bytes) -> str:
    return base64.b64encode(text if isinstance(text, bytes) else text.encode()).decode()


def processes(argv: list[str]) -> list[int]:
    """Pids whose command line is exactly `argv` (this user's)."""
    want = [a.encode() for a in argv]
    found = []
    for entry in Path("/proc").iterdir():
        if not entry.name.isdigit():
            continue
        try:
            if entry.stat().st_uid != os.getuid():
                continue
            if (entry / "cmdline").read_bytes().split(b"\0")[: len(want) + 1] == [*want, b""]:
                found.append(int(entry.name))
        except OSError:
            continue
    return found


def processes_of(home: Path) -> list[int]:
    """This user's processes whose HOME is `home`: everything a run's server and panes started."""
    mark = f"HOME={home}\0".encode()
    found = []
    for entry in Path("/proc").iterdir():
        if entry.name.isdigit() and int(entry.name) != os.getpid():
            try:
                if mark in (entry / "environ").read_bytes():
                    found.append(int(entry.name))
            except OSError:
                pass
    return found


class Server:
    """One private session server and the folders a reboot keeps."""

    def __init__(self, program: Path, folder: Path, fault: str | None, settings: dict[str, Any], **options: Any):
        self.program, self.folder, self.fault = program, folder, fault
        self.home = folder / "home"
        self.state = folder / "state"
        self.config_home = folder / "config"
        self.runtime = folder / "run"
        for path in (self.home, self.state, self.config_home, self.runtime):
            path.mkdir(parents=True, exist_ok=True)
        self.runtime.chmod(0o700)
        # A visible prompt, so the gate can see one (Boltty's shell integration reads the user's own rc file).
        (self.home / ".bashrc").write_text("PS1='gate$ '\n", encoding="utf-8")
        self.config = self.config_home / "boltty" / "config.json"
        self.config.parent.mkdir(parents=True, exist_ok=True)
        self.write_settings(settings)
        self.default_socket = options.get("default_socket", False)
        self.sock = (
            self.runtime / "boltty/server.sock" if self.default_socket else folder / options.get("name", "s.sock")
        )
        self.umask = options.get("umask")
        self.more_env: dict[str, str] = options.get("env", {})
        self.process: subprocess.Popen | None = None
        self.owner: Conn | None = None
        self.pid = 0
        # The state folder as this program sees it, and the process that holds its file system when it has its own.
        self.state_seen = self.state
        self.disk: subprocess.Popen | None = None
        if options.get("small_disk"):
            self.mount_small_disk()

    def mount_small_disk(self) -> None:
        """Gives the state folder a file system of 1 MiB, in a user and mount namespace that a process of its own
        holds, so that it outlives the server and needs no root. That process has the user's own HOME, so the reboot,
        which ends whatever names the run's folder, spares it; `close` ends it."""
        mount = 'mount -t tmpfs -o size=1m,mode=0700 none "$1" && echo mounted && exec sleep 3600'
        own_namespace = ["unshare", "--user", "--mount", "--map-current-user", "--keep-caps"]
        self.disk = subprocess.Popen(
            [*own_namespace, "sh", "-c", mount, "sh", str(self.state)],
            env={"PATH": "/usr/bin:/bin", "HOME": pwd.getpwuid(os.getuid()).pw_dir},
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            text=True,
        )
        assert self.disk.stdout
        need(self.disk.stdout.readline() == "mounted\n", "no file system of its own for the state folder")
        self.state_seen = Path(f"/proc/{self.disk.pid}/root{self.state}")

    @property
    def restore_folder(self) -> Path:
        return self.state_seen / "boltty/restore" / socket_id(str(self.sock))

    def write_settings(self, settings: dict[str, Any]) -> None:
        self.config.write_text(json.dumps(settings), encoding="utf-8")
        later = time.time() + 1
        os.utime(self.config, (later, later))

    def env(self) -> dict[str, str]:
        env = {
            "HOME": str(self.home),
            "XDG_STATE_HOME": str(self.state),
            "XDG_CONFIG_HOME": str(self.config_home),
            "XDG_RUNTIME_DIR": str(self.runtime),
            "TMPDIR": os.environ.get("TMPDIR", "/tmp"),
            "PATH": f"{self.folder / 'bin'}:/usr/bin:/bin",
            "SHELL": "/bin/bash",
            "LANG": "C.UTF-8",
            "TERM": "xterm-256color",
            "GATE_TOKEN": GATE_TOKEN,
            "GATE_AGENT_LOG": str(self.folder / "agent.log"),
            "BOLTTY_GATE_SAVE_HOLD": str(self.folder / "save"),
        }
        if self.fault:
            env["BOLTTY_CONTROL_FAULT"] = self.fault
        return env | self.more_env

    def start(self) -> Server:
        arguments = [str(self.program), "--server", "--config", str(self.config)]
        if not self.default_socket:
            arguments[2:2] = ["--socket", str(self.sock)]
        if self.umask is not None:
            # The umask is set by a shell that then becomes the server (no preexec_fn while threads run).
            arguments = ["sh", "-c", f'umask {self.umask:03o}; exec "$@"', "sh", *arguments]
        if self.disk:
            enter = ["nsenter", "--user", "--mount", "--preserve-credentials", "--target", str(self.disk.pid)]
            arguments = [*enter, "env", "-C", str(self.home), *arguments]
        self.process = subprocess.Popen(
            arguments,
            env=self.env(),
            cwd=self.home,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=(self.folder / "server.err").open("ab"),
        )
        token = Path(str(self.sock) + ".owner")
        need(wait(lambda: self.sock.exists() and token.exists(), 20), "the server did not open its socket")
        self.owner = Conn(self.sock)
        self.owner.call(3, "auth", token=token.read_text().strip())
        # The spawned process is the server's reaper; the server itself is the one hello names.
        self.pid = int(self.owner.call(3, "hello")["server_pid"])
        return self

    def attach(self, client: str) -> Conn:
        """A client view: a v3 hello carrying a client id."""
        conn = Conn(self.sock)
        conn.call(3, "auth", token=Path(str(self.sock) + ".owner").read_text().strip())
        conn.call(3, "hello", client=client)
        return conn

    def kill(self) -> None:
        """The reboot's first half: the server and every process of its panes killed, the socket gone."""
        if self.process and self.process.poll() is None:
            # SIGKILL to the reaper would reach the server as a SIGTERM (a clean stop), so the server is killed
            # itself first, and the reaper, which may hold orphans, after it.
            with contextlib.suppress(ProcessLookupError):
                os.kill(self.pid, signal.SIGKILL)
            need(wait(lambda: not running(self.pid), 10), f"the server {self.pid} outlived SIGKILL")
            self.process.kill()
            self.process.wait(10)
        for pid in processes(["sleep", "3001"]) + processes(["sleep", "3002"]) + processes(["sleep", "3003"]):
            try:
                # The whole HOME, as in `started`: a short folder name would match other runs' processes too.
                if f"HOME={self.home}\0".encode() in Path(f"/proc/{pid}/environ").read_bytes():
                    os.kill(pid, signal.SIGKILL)
            except OSError:
                pass
        end_processes_under([self.folder], grace=0.5)
        left = [pid for pid in processes_of(self.home)]
        need(not left, f"the reboot left processes of the run alive: {left}")
        self.sock.unlink(missing_ok=True)
        self.owner = None

    def reboot(self) -> Server:
        self.kill()
        return self.start()

    def stop(self) -> None:
        """A clean stop (SIGTERM, as at logout)."""
        if self.process and self.process.poll() is None:
            self.process.send_signal(signal.SIGTERM)
            self.process.wait(15)

    def close(self) -> None:
        try:
            self.kill()
        finally:
            if self.disk:
                self.disk.kill()
                self.disk.wait(10)

    # ------------------------------------------------------------ panes

    def shell(self, cwd: Path, rows: int = 24, cols: int = 80) -> str:
        """A new tab running the server's own shell (with its shell integration) in `cwd`."""
        assert self.owner
        argv = self.owner.call(3, "shell_defaults")["argv"]
        tab = self.owner.call(1, "open_tab", rows=rows, cols=cols, allow_agent=False)["tab_id"]
        self.owner.call(1, "run", tab_id=tab, argv=argv, cwd=str(cwd))
        self.live(tab)
        return tab

    def live(self, tab: str, timeout: float = 15) -> int:
        """Proves a shell reads input in `tab`: a typed probe's output (built by the shell, so the echoed command line
        never matches) appears; the screen row it is on."""
        self.probes = getattr(self, "probes", 0) + 1
        mark = f"live-{self.probes}-{self.probes * 7}"
        self.type(tab, f"echo live-{self.probes}-$(({self.probes}*7))\r")
        until(lambda: any(row.strip() == mark for row in self.screen(tab)[0]), f"a shell answering in {tab}", timeout)
        return next(i for i, row in enumerate(self.screen(tab)[0]) if row.strip() == mark)

    def type(self, tab: str, text: str) -> None:
        assert self.owner
        self.owner.call(3, "input", tab_id=tab, data=b64(text))

    def screen(self, tab: str) -> tuple[list[str], list[list[int]]]:
        """The screen rows' text, and each row's cell styles."""
        assert self.owner
        snap = self.owner.call(3, "snapshot", tab_id=tab)["snapshot"]
        cols, cells = snap["cols"], snap["cells"]
        rows = [cells[r * cols : (r + 1) * cols] for r in range(snap["rows"])]
        return (
            ["".join(c.get("ch", " ") for c in row).rstrip() for row in rows],
            [[int(c.get("style", 0)) if c.get("ch", " ").strip() else -1 for c in row] for row in rows],
        )

    def history(self, tab: str) -> list[str]:
        assert self.owner
        lines: list[str] = []
        offset = 0
        while True:
            page = self.owner.call(3, "history", tab_id=tab, offset=offset, limit=64)
            lines += page["lines"]
            if page["next_offset"] >= page["total"] or not page["lines"]:
                return lines
            offset = page["next_offset"]

    def text(self, tab: str) -> list[str]:
        return [*self.history(tab), *self.screen(tab)[0]]

    def workspace(self) -> dict[str, Any]:
        assert self.owner
        return self.owner.call(3, "workspace_get")

    def panes(self) -> list[str]:
        """Every pane, in tab order and, within a tab, in layout order."""

        def leaves(node: dict) -> list[str]:
            if "Leaf" in node:
                return [node["Leaf"]]
            split = node["Split"]
            return leaves(split["first"]) + leaves(split["second"])

        return [pane for group in self.workspace()["groups"] for pane in leaves(group["layout"])]

    def cwd(self, tab: str) -> str | None:
        assert self.owner
        return self.owner.call(3, "terminal_cwd", tab_id=tab).get("cwd")

    def notices(self) -> list[str]:
        assert self.owner
        recent = self.owner.call(3, "look_state").get("recent") or []
        return [str(item.get("message")) for item in recent if item.get("kind") == "notice"]

    def stderr(self) -> str:
        return (self.folder / "server.err").read_text(errors="replace")

    def files(self) -> dict[str, int]:
        """The state folder's files and their modes."""
        if not self.restore_folder.is_dir():
            return {}
        return {p.name: p.stat().st_mode & 0o777 for p in self.restore_folder.iterdir() if p.is_file()}

    def scrollbacks(self) -> list[str]:
        return sorted(name for name in self.files() if name.endswith(".scrollback"))


class Suite:
    def __init__(
        self, server: Path, cli: Path | None, fault: str | None, keep: bool, handover: bool, app: Path | None = None
    ) -> None:
        self.work = Path(tempfile.mkdtemp(prefix="rs-"))
        self.work.chmod(0o700)
        self.server_program = pin_binaries([server], self.work / "pin")[0]
        self.cli = pin_binaries([cli], self.work / "pin")[0] if cli else None
        self.fault, self.keep, self.handover = fault, keep, handover
        self.count = 0
        self.results: dict[str, bool] = {}
        # V15's windows: the sessions gates' window harness, its server pinned beside the window.
        self.window_suite = Sessions(app, server, fault, keep, "rv") if app else None

    @contextmanager
    def server(self, settings: dict[str, Any] | None = None, **options: Any) -> Iterator[Server]:
        self.count += 1
        folder = self.work / str(self.count)
        folder.mkdir(mode=0o700)
        folder.chmod(0o700)  # the socket's folder must be private
        server = Server(self.server_program, folder, self.fault, settings or {}, **options)
        (folder / "bin").mkdir()
        agent = folder / "bin/gate-agent"
        agent.write_text(AGENT_SCRIPT, encoding="utf-8")
        agent.chmod(0o755)
        try:
            yield server.start()
        finally:
            server.close()

    def run(self, number: str, name: str, check: Callable[[Suite, Expect], None]) -> None:
        expect = Expect()
        try:
            check(self, expect)
        except Fail as error:
            expect.problems.append(str(error))
        except Exception as error:  # noqa: BLE001  (a harness fault must show as such)
            expect.problems.append(f"HARNESS ERROR {error!r}")
        end_processes_under([self.work])
        self.results[number] = not expect.problems
        if expect.problems:
            print(f"FAIL {number} {name}: {'; '.join(expect.problems)[:1200]}", flush=True)
        else:
            print(f"PASS {number} {name}", flush=True)

    def finish(self) -> int:
        if not self.keep:
            shutil.rmtree(self.work, ignore_errors=True)
        failed = [number for number, passed in self.results.items() if not passed]
        print(f"{GATE}: " + (f"FAIL {' '.join(failed)}" if failed else "PASS"))
        return 1 if failed else 0


# ---------------------------------------------------------------- helpers shared by the checks


def saved(server: Server, timeout: float = 8.0) -> None:
    """Waits until state.json and every pane's scrollback file exist (the first saves after the panes' output)."""
    until(lambda: "state.json" in server.files(), "state.json written", timeout)


def restored_lines(lines: list[str]) -> list[str]:
    return [line for line in lines if RESTORED.search(line)]


def saved_minute(server: Server) -> str:
    """'today HH:MM' of state.json's last write, the time the restored line must show."""
    stamp = datetime.datetime.fromtimestamp((server.restore_folder / "state.json").stat().st_mtime)
    return f"today {stamp:%H:%M}"


def running(pid: int) -> bool:
    """Whether `pid` is a live process (a zombie counts as gone)."""
    try:
        status = Path(f"/proc/{pid}/status").read_text()
    except OSError:
        return False
    return "State:\tZ" not in status


def started(argv: list[str], server: Server) -> list[int]:
    """Processes running exactly `argv` that belong to `server`'s run (their HOME is its home)."""
    found = []
    for pid in processes(argv):
        try:
            if f"HOME={server.home}\0".encode() in Path(f"/proc/{pid}/environ").read_bytes():
                found.append(pid)
        except OSError:
            pass
    return found


def split(axis: str, first: dict, second: dict, ratio: float = 0.5) -> dict:
    return {"Split": {"axis": axis, "ratio": ratio, "first": first, "second": second}}


def set_layout(server: Server, groups: list[dict], active: int = 0) -> None:
    assert server.owner
    space = server.workspace()
    server.owner.call(3, "workspace_set", revision=space["revision"], groups=groups, active=active)


def shape(node: dict) -> Any:
    """A layout tree with its pane ids left out: axes and ratios (rounded) only."""
    if "Leaf" in node:
        return "pane"
    s = node["Split"]
    ratio = s.get("ratio")
    return [s["axis"], None if ratio is None else round(float(ratio), 2), shape(s["first"]), shape(s["second"])]


def print_lines(server: Server, tab: str, lines: list[str]) -> None:
    script = " ; ".join(f"echo {line}" for line in lines)
    server.type(tab, f"clear; {script}\r")


def type_and_wait(server: Server, tab: str, command: str, mark: str) -> None:
    """Types `command`, which must print `mark` built by the shell (so the typed line never shows it)."""
    server.type(tab, command + "\r")
    until(lambda: any(line.strip() == mark for line in server.text(tab)), f"{mark} in {tab}", 15)


# ---------------------------------------------------------------- checks


def v1(suite: Suite, expect: Expect) -> None:
    with suite.server({"restore_save_seconds": 5}) as h:
        for name in ("a", "b", "c", "d"):
            (h.home / name).mkdir()
        t1 = h.shell(h.home / "a")
        t2, t3, t4 = h.shell(h.home / "b"), h.shell(h.home / "c"), h.shell(h.home / "d")
        # The outer split at 0.3, so a ratio that is not the default must come back too.
        tree = split("Columns", {"Leaf": t2}, split("Rows", {"Leaf": t3}, {"Leaf": t4}), 0.3)
        set_layout(h, [{"layout": {"Leaf": t1}, "focus": t1, "name": "alpha"}, {"layout": tree, "focus": t3}])
        before = h.workspace()["groups"]
        need(len(before) == 2, f"the gate's layout was not taken: {before}")
        need(shape(before[1]["layout"])[1] == 0.3, f"the 0.3 split was not taken: {before[1]['layout']}")
        time.sleep(2)
        saved(h)
        h.reboot()
        time.sleep(1.5)
        after = h.workspace()["groups"]
        expect.equal("groups", len(after), 2)
        expect.equal("names", [g.get("name") for g in after], ["alpha", None])
        expect.equal("shapes", [shape(g["layout"]) for g in after], [shape(g["layout"]) for g in before])
        panes = h.panes()
        expect.equal("focus position", [panes.index(g["focus"]) for g in after if g["focus"] in panes], [0, 2])
        for pane, folder in zip(panes, ("a", "b", "c", "d"), strict=False):
            mark = f"pwd-{folder}"
            h.type(pane, 'echo pwd-$(basename "$PWD")\r')
            got = wait(lambda pane=pane, mark=mark: any(line.strip() == mark for line in h.text(pane)), 5)
            expect.that(got, f"{pane}: the shell is not in {folder} (cwd {h.cwd(pane)})")
        assert h.owner
        access = {p: h.owner.call(3, "permission_get", tab_id=p).get("allow_agent") for p in panes}
        expect.equal("agent access", set(access.values()), {False})
        try:
            grants = h.owner.call(3, "session_access_list").get("panes")
        except Fail as error:
            # A build without pane grants (before sessions P2a) has none to restore.
            need("unknown_operation" in str(error), str(error))
            grants = []
        expect.equal("grants", grants, [])


def fifty(h: Server, rows: int = 60) -> str:
    tab = h.shell(h.home, rows=rows)
    # L50 is built by the shell, so the typed line never shows it; nothing is printed after it.
    type_and_wait(h, tab, "clear; for i in $(seq 1 50); do echo L$i; done", "L50")
    return tab


def v2(suite: Suite, expect: Expect) -> None:
    for lines, want in ((2000, [f"L{i}" for i in range(1, 51)]), (10, [f"L{i}" for i in range(41, 51)])):
        with suite.server({"restore_save_seconds": 5, "restore_scrollback_lines": lines}) as h:
            fifty(h)
            time.sleep(6.5)
            saved(h)
            # Read before the restart: the new server writes the file again, perhaps in the next minute.
            minute = saved_minute(h)
            h.reboot()
            pane = h.panes()[0]
            until(lambda pane=pane: restored_lines(h.text(pane)), "the restored line", 10)
            text = h.text(pane)
            got = [line.strip() for line in text if re.fullmatch(r"L\d+", line.strip())]
            expect.equal(f"{lines} lines: saved text", got, want)
            restored = restored_lines(text)
            expect.equal(f"{lines} lines: restored lines", [RESTORED.search(r).group(1) for r in restored], [minute])
            rows, styles = h.screen(pane)
            index = next((i for i, row in enumerate(rows) if RESTORED.search(row)), None)
            if index is not None:
                lasts = [i for i, row in enumerate(rows) if re.fullmatch(r"L\d+", row.strip())]
                expect.that(lasts and max(lasts) < index, f"{lines} lines: the line is not after the saved text")
                faint = all(s >= 0 and s & STYLE_FAINT for i in [*lasts, index] for s in styles[i] if s != -1)
                expect.that(faint, f"{lines} lines: saved text or the restored line not faint")
                expect.that(h.live(pane) > index, "no shell answering below the restored line")


def v2b(suite: Suite, expect: Expect) -> None:
    with suite.server({"restore_save_seconds": 5, "restore_scrollback_lines": 0}) as h:
        fifty(h)
        time.sleep(6.5)
        saved(h)
        h.reboot()
        pane = h.panes()[0]
        until(lambda: restored_lines(h.text(pane)), "the restored line", 10)
        text = h.text(pane)
        expect.equal("saved text", [line for line in text if re.fullmatch(r"L\d+", line.strip())], [])
        expect.equal("restored lines", len(restored_lines(text)), 1)


def v3(suite: Suite, expect: Expect) -> None:
    secrets = [TOKEN_ROW.encode(), TOKEN_WRAP.encode(), GATE_TOKEN.encode()]
    with suite.server({"restore_save_seconds": 5}) as h:
        found: list[str] = []
        stop = threading.Event()

        def scan() -> None:
            while not stop.is_set():
                for path in h.folder.rglob("*"):
                    try:
                        if path.is_file() and path.suffix != ".err":
                            data = path.read_bytes()
                            found.extend(f"{path.name}: {s[:8].decode()}" for s in secrets if s in data)
                    except OSError:
                        pass
                time.sleep(0.05)

        scanner = threading.Thread(target=scan, daemon=True)
        scanner.start()
        try:
            tab = h.shell(h.home)
            # The second token starts at column 71 of an 80-column row, so it wraps over two rows.
            type_and_wait(
                h,
                tab,
                f"echo {split_word(TOKEN_ROW)}; printf '%70s%s\\n' x {split_word(TOKEN_WRAP)}; echo \"$GATE_TOKEN\";"
                " echo done-$((5+5))",
                "done-10",
            )
            time.sleep(20)
            h.reboot()
            pane = h.panes()[0]
            until(lambda: restored_lines(h.text(pane)), "the restored line", 10)
            time.sleep(1)
        finally:
            stop.set()
            scanner.join(2)
        expect.equal("files holding a secret", sorted(set(found)), [])
        shown = "\n".join(h.text(h.panes()[0]))
        for secret in secrets:
            expect.that(secret.decode() not in shown, f"{secret[:8].decode()} shown unmasked after the restore")
        # Each secret's output row comes back as a run of stars (the masker replaces the whole value); the wrapped
        # token's row starts with the x printed before it.
        starred = [x.strip().lstrip("x") for x in shown.splitlines()]
        runs = [x for x in starred if len(x) >= 20 and set(x) == {"*"}]
        expect.that(len(runs) >= 3, f"the three secrets' rows are not shown masked: {runs}")


def v4(suite: Suite, expect: Expect) -> None:
    with suite.server({"restore_save_seconds": 5}, umask=0o022) as h:
        modes: dict[str, int] = {}
        stop = threading.Event()

        def watch() -> None:
            while not stop.is_set():
                for name, mode in h.files().items():
                    modes[name] = mode
                time.sleep(0.02)

        watcher = threading.Thread(target=watch, daemon=True)
        watcher.start()
        try:
            tab = h.shell(h.home)
            type_and_wait(h, tab, "echo out-$((1+1))", "out-2")
            time.sleep(7)
        finally:
            stop.set()
            watcher.join(2)
        expect.equal("folder mode", oct(h.restore_folder.stat().st_mode & 0o777), "0o700")
        expect.that(any(n.endswith(".scrollback") for n in modes), f"no scrollback written: {sorted(modes)}")
        expect.equal("file modes", {n: oct(m) for n, m in modes.items() if m != 0o600}, {})


def v5(suite: Suite, expect: Expect) -> None:
    with suite.server({"restore_save_seconds": 5}) as h:
        keep, gone = h.shell(h.home), h.shell(h.home)
        for tab in (keep, gone):
            type_and_wait(h, tab, f"echo text-{tab}-$((2+2))", f"text-{tab}-4")
        until(lambda: len(h.scrollbacks()) == 2, "two scrollback files", 8)
        assert h.owner
        h.owner.call(1, "close_tab", tab_id=gone)
        expect.that(wait(lambda: f"{gone}.scrollback" not in h.files(), 1.25), "the closed pane's file stayed")
        # before-6 is scrolled into the history, where clearing the scrollback takes it from.
        type_and_wait(h, keep, "echo before-$((3+3)); seq 1 60", "60")
        time.sleep(6)
        need(b"before-6" in (h.restore_folder / f"{keep}.scrollback").read_bytes(), "the saved text lacks before-6")
        h.type(keep, "clear; printf '\\033[3J'\r")
        expect.that(
            wait(lambda: b"before-6" not in (h.restore_folder / f"{keep}.scrollback").read_bytes(), 1.25),
            "cleared scrollback still in its file",
        )
        h.kill()
        planted = h.restore_folder / "t99.scrollback"
        planted.write_text("planted\n", encoding="utf-8")
        planted.chmod(0o600)
        h.start()
        time.sleep(1.5)
        expect.equal("panes after the reboot", len(h.panes()), 1)
        expect.that(not planted.exists(), "the file with no pane stayed")
        expect.equal("scrollback files", len(h.scrollbacks()), 1)


def three_panes(h: Server) -> list[str]:
    for name in ("p1", "p2", "p3"):
        (h.home / name).mkdir(exist_ok=True)
    tabs = [h.shell(h.home / name) for name in ("p1", "p2", "p3")]
    h.type(tabs[0], "sleep 3001\r")
    h.type(tabs[1], "sleep 3002\r")
    until(lambda: started(["sleep", "3001"], h) and started(["sleep", "3002"], h), "the sleeps run", 10)
    return tabs


def v6(suite: Suite, expect: Expect) -> None:
    settings = {"restore_save_seconds": 5, "restore_programs": ["sleep 3001"], "restore_when": "start"}
    with suite.server(settings) as h:
        three_panes(h)
        time.sleep(2.5)
        saved(h)
        h.reboot()
        until(lambda: started(["sleep", "3001"], h), "sleep 3001 started again", 25)
        time.sleep(2)
        runs = started(["sleep", "3001"], h)
        expect.equal("sleep 3001 running", len(runs), 1)
        if runs:
            expect.equal("its folder", os.readlink(f"/proc/{runs[0]}/cwd"), str(h.home / "p1"))
        expect.equal("sleep 3002 running", started(["sleep", "3002"], h), [])
        # A state file whose command line carries more than the entry: nothing starts, nothing of it runs.
        h.kill()
        state = h.restore_folder / "state.json"
        data = json.loads(state.read_text())
        for terminal in data["terminals"].values():
            if terminal.get("command") == "sleep 3001":
                terminal["command"] = "sleep 3001; touch PWNED"
        state.write_text(json.dumps(data), encoding="utf-8")
        state.chmod(0o600)
        h.start()
        time.sleep(8)
        expect.equal("edited state: sleep 3001 running", started(["sleep", "3001"], h), [])
        expect.equal("PWNED files", [str(p) for p in h.folder.rglob("PWNED")], [])
    with suite.server({**settings, "restore_programs": []}) as h:
        three_panes(h)
        time.sleep(2.5)
        saved(h)
        h.reboot()
        time.sleep(8)
        expect.equal("empty list: sleeps running", started(["sleep", "3001"], h) + started(["sleep", "3002"], h), [])


def v7(suite: Suite, expect: Expect) -> None:
    for resume in ("gate-agent --continue", None):
        agent = {"name": "gate-agent", "command": "gate-agent"}
        if resume:
            agent["resume_command"] = resume
        settings = {"restore_save_seconds": 5, "restore_when": "start", "agents": [agent]}
        with suite.server(settings) as h:
            (h.home / "work").mkdir()
            tab = h.shell(h.home / "work")
            assert h.owner
            h.owner.call(3, "agent_tool_set", tab_id=tab, name="gate-agent")
            h.type(tab, "gate-agent first\r")
            log = h.folder / "agent.log"
            until(lambda log=log: log.exists() and log.read_text(), "the agent ran", 10)
            time.sleep(2.5)
            saved(h)
            h.reboot()
            time.sleep(10)
            lines = log.read_text().splitlines()
            if resume:
                expect.equal(
                    "the agent's log", lines, ["first\t" + str(h.home / "work"), "--continue\t" + str(h.home / "work")]
                )
            else:
                expect.equal("no resume command: the agent's log", lines, ["first\t" + str(h.home / "work")])


def v8(suite: Suite, expect: Expect) -> None:
    settings = {"restore_save_seconds": 5, "restore_programs": ["sleep 3001"]}
    with suite.server(settings) as h:
        three_panes(h)
        time.sleep(2.5)
        saved(h)
        h.reboot()
        time.sleep(5)
        expect.equal("inspected for 5 s: sleep 3001", started(["sleep", "3001"], h), [])
        first = h.attach("gate-one")
        expect.that(wait(lambda: started(["sleep", "3001"], h), 20), "no sleep 3001 after a client attached")
        second = h.attach("gate-two")
        time.sleep(3)
        expect.equal("two clients: sleep 3001", len(started(["sleep", "3001"], h)), 1)
        del first, second
    with suite.server({**settings, "restore_when": "start"}) as h:
        three_panes(h)
        time.sleep(2.5)
        saved(h)
        h.reboot()
        expect.that(wait(lambda: started(["sleep", "3001"], h), 20), "start: no sleep 3001 with no client")


def v9(suite: Suite, expect: Expect) -> None:
    with suite.server({"restore_save_seconds": 600}) as h:
        tab = h.shell(h.home)
        time.sleep(2)
        snapshot = {n: (h.restore_folder / n).stat().st_mtime_ns for n in h.scrollbacks()}
        for _ in range(100):
            h.type(tab, "x")
        h.type(tab, "\x15")
        type_and_wait(h, tab, "seq 1 1000; echo last-$((9*9))", "last-81")
        time.sleep(30)
        now = {n: (h.restore_folder / n).stat().st_mtime_ns for n in h.scrollbacks()}
        expect.equal("scrollback files written in 30 s", now, snapshot)
        client = h.attach("gate-v9")
        type_and_wait(h, tab, "echo leave-$((4*4))", "leave-16")
        client.reader.close()
        client.stream.close()
        file = h.restore_folder / f"{tab}.scrollback"
        expect.that(
            wait(lambda: file.exists() and b"leave-16" in file.read_bytes(), 2), "the last client leaving saved nothing"
        )
        type_and_wait(h, tab, "echo stop-$((8*8))", "stop-64")
        stopped = time.monotonic()
        h.stop()
        expect.that(time.monotonic() - stopped <= 2.5, "the stop took longer than 2 s")
        expect.that(file.exists() and b"stop-64" in file.read_bytes(), "server stop did not save the last line")


def v10(suite: Suite, expect: Expect) -> None:
    settings: dict[str, Any] = {"restore_save_seconds": 5}
    with suite.server(settings) as h:
        tab = h.shell(h.home)
        type_and_wait(h, tab, "echo ten-$((5*2))", "ten-10")
        until(lambda: h.scrollbacks(), "a scrollback file", 8)
        h.write_settings({**settings, "restore_scrollback_lines": 0})
        expect.that(wait(lambda: not h.scrollbacks(), 2), "0 lines: scrollback files stayed")
        expect.that("state.json" in h.files(), "0 lines: state.json removed")
        h.write_settings({**settings, "restore_scrollback_lines": 0, "restore_layout": False})
        expect.that(wait(lambda: not h.files(), 2), f"layout off: files stayed {sorted(h.files())}")
        h.shell(h.home)
        time.sleep(2)
        h.reboot()
        time.sleep(1.5)
        expect.equal("layout off: panes after the reboot", len(h.panes()), 0)


def good_two(h: Server) -> list[str]:
    for name in ("x", "y"):
        (h.home / name).mkdir(exist_ok=True)
    tabs = [h.shell(h.home / "x"), h.shell(h.home / "y")]
    for tab in tabs:
        type_and_wait(h, tab, f"echo kept-{tab}-$((1+0))", f"kept-{tab}-1")
    time.sleep(6.5)
    saved(h)
    return tabs


def v11(suite: Suite, expect: Expect) -> None:
    base = {"restore_save_seconds": 5}
    # (a) a truncated state file
    with suite.server(base) as h:
        good_two(h)
        h.kill()
        state = h.restore_folder / "state.json"
        state.write_bytes(state.read_bytes()[: len(state.read_bytes()) // 2])
        h.start()
        time.sleep(1.5)
        expect.equal("a: panes", len(h.panes()), 0)
        expect.that(FRESH in h.notices() and f"boltty: {FRESH}" in h.stderr(), f"a: notices {h.notices()}")
    # (b) control bytes in a saved file
    with suite.server(base) as h:
        tabs = good_two(h)
        h.kill()
        bad = h.restore_folder / f"{tabs[0]}.scrollback"
        bad.write_bytes(b"\x1b]52;c;cHduZWQ=\x07\x1b[2J\x1b[31mkept-text\x07\x08\x9b2J\x7f\n")
        bad.chmod(0o600)
        h.start()
        pane = h.panes()[0]
        until(lambda: restored_lines(h.text(pane)), "b: the restored line", 10)
        text = "\n".join(h.text(pane))
        expect.that("kept-text" in text, "b: kept-text not shown")
        # Loading strips control characters, so what is left of a sequence is plain text: no control byte reaches
        # the screen (no ESC, C0 or C1 in the pane's text).
        controls = sorted({f"{ord(c):02x}" for c in text if ord(c) < 0x20 and c != "\n" or 0x7F <= ord(c) < 0xA0})
        expect.equal("b: control bytes on screen", controls, [])
        assert h.owner
        events = h.owner.call(3, "clipboard_events", tab_id=pane, write=True, read=True)
        expect.equal("b: clipboard events", [v for v in events.values() if v], [])
        expect.that(any("kept-" in line for line in h.text(h.panes()[1])), "b: the other pane did not restore")
    # (c) a saved output over 1 MiB, in the tab named "api server"
    with suite.server(base) as h:
        tabs = good_two(h)
        set_layout(
            h, [{**g, "name": "api server" if i == 0 else g.get("name")} for i, g in enumerate(h.workspace()["groups"])]
        )
        time.sleep(2)
        h.kill()
        big = h.restore_folder / f"{tabs[0]}.scrollback"
        big.write_bytes(b"0123456789abcdef\n" * 70000)
        big.chmod(0o600)
        h.start()
        time.sleep(2)
        expect.equal("c: panes", len(h.panes()), 2)
        expect.that(TOO_LARGE in h.notices(), f"c: notices {h.notices()}")
        expect.that(not any("0123456789abcdef" in line for line in h.text(h.panes()[0])), "c: its text shown")
        expect.that(any("kept-" in line for line in h.text(h.panes()[1])), "c: the other pane did not restore")
    # (d) a folder that is gone, its pane running a listed program
    with suite.server({**base, "restore_programs": ["sleep 3001"], "restore_when": "start"}) as h:
        (h.home / "proj").mkdir()
        tabs = good_two(h)
        tab = h.shell(h.home / "proj")
        h.type(tab, "sleep 3001\r")
        until(lambda: started(["sleep", "3001"], h), "d: sleep 3001 runs", 10)
        time.sleep(2.5)
        h.kill()
        (h.home / "proj").rmdir()
        h.start()
        pane = h.panes()[2]
        time.sleep(8)
        text = [line.strip() for line in h.text(pane)]
        expect.that("~/proj is gone: this pane opened in your home folder." in text, f"d: pane text {text[-8:]}")
        expect.that("Not started here: sleep 3001" in text, "d: no Not started here line")
        expect.equal("d: its cwd", h.cwd(pane), str(h.home))
        expect.equal("d: sleep 3001", started(["sleep", "3001"], h), [])
        expect.that(not any("is gone" in n for n in h.notices()), "d: the gone folder came as a notice")
        expect.that(any("kept-" in line for line in h.text(h.panes()[0])), "d: the other panes did not restore")
        del tabs


def v12(suite: Suite, expect: Expect) -> None:
    settings = {"restore_save_seconds": 5, "restore_programs": ["sleep 3001"], "restore_when": "start"}
    with suite.server(settings) as h:
        three_panes(h)
        time.sleep(2.5)
        saved(h)
        h.kill()
        marker = h.restore_folder / "restoring"
        marker.write_text("", encoding="utf-8")
        marker.chmod(0o600)
        h.start()
        time.sleep(8)
        expect.equal("panes", len(h.panes()), 3)
        expect.that(restored_lines(h.text(h.panes()[0])), "no restored text")
        expect.equal("sleep 3001", started(["sleep", "3001"], h), [])
        expect.that(INTERRUPTED in h.notices(), f"notices {h.notices()}")
        h.type(h.panes()[0], "sleep 3001\r")
        until(lambda: started(["sleep", "3001"], h), "sleep 3001 typed again", 10)
        time.sleep(2.5)
        h.reboot()
        expect.that(wait(lambda: len(started(["sleep", "3001"], h)) == 1, 20), "the next reboot started nothing")


def v13(suite: Suite, expect: Expect) -> None:
    with suite.server({"restore_save_seconds": 5}) as h:
        good_two(h)
        other = Server(h.program, h.folder, h.fault, {"restore_save_seconds": 5}, name="other.sock")
        other.start()
        try:
            time.sleep(1.5)
            expect.equal("another socket: panes", len(other.panes()), 0)
            expect.that(
                not any("kept-" in line for p in other.panes() for line in other.text(p)),
                "another socket restored text",
            )
            expect.that(other.restore_folder != h.restore_folder, "the two sockets share a state folder")
        finally:
            other.close()
    layout = {
        "version": 1,
        "active": 0,
        "groups": [{"layout": {"Leaf": "t1"}, "focus": "t1", "name": "old"}, {"layout": {"Leaf": "t2"}, "focus": "t2"}],
        "terminals": {},
    }
    for default in (True, False):
        with suite.server({"restore_save_seconds": 5}, default_socket=default) as h:
            h.kill()
            for name in ("o1", "o2"):
                (h.home / name).mkdir()
            layout["terminals"] = {
                "t1": {"cwd": str(h.home / "o1"), "rows": 24, "cols": 80},
                "t2": {"cwd": str(h.home / "o2"), "rows": 24, "cols": 80},
            }
            old = h.config_home / "boltty/layout.json"
            old.write_text(json.dumps(layout), encoding="utf-8")
            old.chmod(0o600)
            shutil.rmtree(h.restore_folder, ignore_errors=True)
            h.start()
            time.sleep(2)
            names = [g.get("name") for g in h.workspace()["groups"]]
            if default:
                expect.equal("default socket: tabs from layout.json", names, ["old", None])
                expect.that(not old.exists(), "default socket: layout.json kept")
            else:
                expect.that("old" not in names, "another socket restored layout.json")
                expect.that(old.exists(), "another socket removed layout.json")


def v14(suite: Suite, expect: Expect) -> None:
    if not suite.handover:
        raise Fail("needs a build with the handover (--handover)")
    settings = {"restore_save_seconds": 5, "restore_programs": ["sleep 3001"], "restore_when": "start"}
    with suite.server(settings) as h:
        tab = fifty(h, rows=60)
        h.type(tab, "sleep 3001\r")
        until(lambda: started(["sleep", "3001"], h), "sleep 3001 runs", 10)
        time.sleep(6.5)
        assert h.owner
        before = started(["sleep", "3001"], h)
        panes_before = len(h.panes())
        err_before = len(h.stderr())
        # A new build at the server's path (a fresh copy, a new inode), as a package upgrade leaves it.
        staged = h.program.with_name(".staged")
        shutil.copy2(h.program, staged)
        os.replace(staged, h.program)
        reply = h.owner.call(3, "update_server")
        need(reply.get("updating") is True, f"update_server: {reply}")
        time.sleep(3)
        h.owner = Conn(h.sock)
        h.owner.call(3, "auth", token=Path(str(h.sock) + ".owner").read_text().strip())
        # Long enough for a restore on top of the live panes to have shown its line and typed its program.
        time.sleep(10)
        panes = h.panes()
        expect.equal("panes after the update", len(panes), panes_before)
        text = [line.strip() for pane in panes for line in h.text(pane)]
        expect.equal("restored lines", restored_lines(text), [])
        expect.equal(
            "L lines twice", [line for line in set(text) if re.fullmatch(r"L\d+", line) and text.count(line) > 1], []
        )
        expect.equal("sleep 3001", started(["sleep", "3001"], h), before)
        # A handover reads none of the restore files: no restore notice from the new build, on stderr or for the owner.
        said = [line for line in h.stderr()[err_before:].splitlines() if line.startswith("boltty: ")]
        expect.equal("server notices after the update", said, [])
        expect.equal("notices after the update", h.notices(), [])


GROUP_ROWS = [
    ("restore_layout", "Restore layout"),
    ("restore_scrollback_lines", "Saved lines per pane"),
    ("restore_save_seconds", "Save every"),
    ("restore_programs.add", "Programs to start again"),
    ("restore_when", "Start programs and agents"),
]
LINES_RANGE = "Saved lines takes a number from 0 to 10,000."
SECONDS_RANGE = "Save every takes a number from 5 to 600."


def type_into(win: Any, field: dict, text: str) -> None:
    """Replaces a Settings field's text and presses Enter."""
    win.click_control(field)
    win.key("ctrl+a")
    win.type(text) if text else win.key("BackSpace")
    win.key("Return")
    time.sleep(0.8)


def field_of(controls: list[dict]) -> dict:
    return need(next((c for c in controls if c.get("kind") == "field"), None), "the row has no field")


def banner(win: Any) -> str:
    line = win.landmark_lines("error-banner").get(0) or {}
    return str(line.get("text") or "") if any(line.get("box", [0, 0, 0, 0])[2:]) else ""


def v15(suite: Suite, expect: Expect) -> None:
    sessions = need(suite.window_suite, "V15 needs the window program (--app)")
    agents = {"agents": [{"name": "Gate agent", "command": "gate-agent"}]}
    # The window harness's base config turns restore_layout off; this check starts from Boltty's default (on).
    with sessions.window({"tab_style": "vertical", "restore_layout": True, **agents}) as win:
        config = Path(win.config_path)
        win.open_settings("General")
        expect.that(win.settings_row("restore_layout") is None, "General still has Restore layout")
        win.open_settings("Sessions")
        places = {}
        for key, title in GROUP_ROWS:
            row = win.settings_row(key)
            if not expect.that(row is not None, f"no {key} row on Sessions"):
                continue
            line, _ = row
            places[key] = line.get("index")
            drawn = (win.landmark_lines("settings-row-title").get(line.get("index")) or {}).get("text")
            expect.equal(f"{key}: title", drawn, title)
        expect.equal("row order", sorted(places, key=lambda k: places[k]), [k for k, _ in GROUP_ROWS if k in places])
        labels = json.dumps(list(win.landmark_lines("settings-group-label").values()), ensure_ascii=False)
        expect.that("After a restart" in labels, "no group label After a restart")
        # Writes, each read back from the file.
        type_into(win, field_of(need(win.settings_row("restore_scrollback_lines"), "no lines row")[1]), "500")
        expect.that(wait(lambda: win.config_values().get("restore_scrollback_lines") == 500, 3), "500 not written")
        type_into(win, field_of(need(win.settings_row("restore_save_seconds"), "no seconds row")[1]), "60")
        expect.that(wait(lambda: win.config_values().get("restore_save_seconds") == 60, 3), "60 not written")
        type_into(win, field_of(need(win.settings_row("restore_programs.add"), "no add row")[1]), "sleep 3001")
        expect.that(
            wait(lambda: win.config_values().get("restore_programs") == ["sleep 3001"], 3), "the program not written"
        )
        segments = need(win.settings_row("restore_when"), "no restore_when row")[1]
        expect.equal(
            "restore_when segments",
            sorted(str(c.get("label")) for c in segments if c.get("label") != "Reset to default"),
            ["As the server starts", "When you first connect"],
        )
        start = next((c for c in segments if c.get("label") == "As the server starts"), None)
        if start:
            win.click_control(start)
            expect.that(wait(lambda: win.config_values().get("restore_when") == "start", 3), "start not written")
        # Out of range: the banner's exact text, nothing written.
        type_into(win, field_of(need(win.settings_row("restore_scrollback_lines"), "no lines row")[1]), "20000")
        expect.equal("lines out of range", banner(win), LINES_RANGE)
        expect.equal("lines kept", win.config_values().get("restore_scrollback_lines"), 500)
        type_into(win, field_of(need(win.settings_row("restore_save_seconds"), "no seconds row")[1]), "2")
        expect.equal("seconds out of range", banner(win), SECONDS_RANGE)
        expect.equal("seconds kept", win.config_values().get("restore_save_seconds"), 60)
        # Reset to default takes the key out.
        reset = next(
            (
                c
                for c in need(win.settings_row("restore_scrollback_lines"), "no lines row")[1]
                if c.get("label") == "Reset to default"
            ),
            None,
        )
        if expect.that(reset is not None, "no Reset to default on a changed row"):
            win.click_control(reset)
            expect.that(wait(lambda: "restore_scrollback_lines" not in win.config_values(), 3), "Reset left the key")
        # Restore layout off: the group's other rows are disabled and take nothing.
        switch = next(
            (c for c in need(win.settings_row("restore_layout"), "no layout row")[1] if c.get("checked") is not None),
            None,
        )
        need(switch, "Restore layout has no switch")
        win.click_control(switch)
        expect.that(wait(lambda: win.config_values().get("restore_layout") is False, 3), "off not written")
        for key, _ in GROUP_ROWS[1:]:
            row = win.settings_row(key)
            controls = [c for c in (row[1] if row else []) if c.get("label") != "Reset to default"]
            expect.that(
                controls and all(c.get("enabled") is False for c in controls), f"{key} not disabled with layout off"
            )
        before = win.config_values().get("restore_save_seconds")
        field = field_of(need(win.settings_row("restore_save_seconds"), "no seconds row")[1])
        type_into(win, field, "90")
        expect.equal("a disabled row took a change", win.config_values().get("restore_save_seconds"), before)
        # Settings > Agents: the agent's Resume command field.
        win.open_settings("Agents")
        resume = need(win.settings_row("agents.0.resume_command"), "no Resume command row")
        drawn = (win.landmark_lines("settings-row-title").get(resume[0].get("index")) or {}).get("text")
        expect.equal("resume title", drawn, "Resume command")
        type_into(win, field_of(resume[1]), "gate-agent --continue")
        expect.that(
            wait(
                lambda: (win.config_values().get("agents") or [{}])[0].get("resume_command") == "gate-agent --continue",
                3,
            ),
            "the resume command not written",
        )
        type_into(win, field_of(need(win.settings_row("agents.0.resume_command"), "no Resume row")[1]), "")
        expect.that(
            wait(lambda: "resume_command" not in (win.config_values().get("agents") or [{}])[0], 3),
            "an emptied field left resume_command",
        )
        del config


def print_during_save(h: Server, tab: str, word: str) -> None:
    """Prints `word` in `tab` while a save has read the pane's text and not finished, then lets the save go on."""
    hold, held = h.folder / "save", h.folder / "save.held"
    hold.touch()
    type_and_wait(h, tab, f"echo before-{word}", f"before-{word}")
    until(held.exists, "a save held after reading the text", 8)
    # The word is built by the shell; the prompt is back once a second line of it shows.
    type_and_wait(h, tab, f"echo {word}-$((6*7)).", f"{word}-42.")
    time.sleep(0.3)
    held.unlink()


def v16(suite: Suite, expect: Expect) -> None:
    with suite.server({"restore_save_seconds": 5}) as h:
        tab = h.shell(h.home)
        file = h.restore_folder / f"{tab}.scrollback"
        print_during_save(h, tab, "late")
        kept = wait(lambda: file.exists() and b"late-42." in file.read_bytes(), 7)
        expect.that(kept, "a line printed during a save is not in the file after the next one")
        if kept:
            written = file.stat().st_mtime_ns
            time.sleep(11)
            expect.equal("a quiet pane's file written again", file.stat().st_mtime_ns, written)
        print_during_save(h, tab, "last")
        h.stop()
        expect.that(b"last-42." in file.read_bytes(), "a line printed during a save is not in the file after a stop")


def v17(suite: Suite, expect: Expect) -> None:
    first, second = "pair-secret-" + "c4e8a1f7b3d9", "second-" + "e2b6d0a4c8f1"
    start = GATE_TOKEN[:4]
    marks = r"\033]133;D\007\033]133;A\007\033]133;B\007"
    # No typed command line holds what is looked for. The last value is the whole last line wanted in the file.
    finished = {
        "one character": (f"printf 'one%s\\n' '-{start[:1]}'", f"one-{start[:1]}"),
        "four characters": (f"printf 'four%s\\n' '-{start}'", f"four-{start}"),
        "the whole secret": ("printf 'whole%s%s\\n' - \"$GATE_TOKEN\"", "whole-" + "*" * len(GATE_TOKEN)),
        "one line of two": ("printf 'pair%s%s\\n' : \"${GATE_PAIR_KEY%%$'\\n'*}\"", "pair:" + "*" * len(first)),
    }
    # The last value is text the file must hold, right before the secret's characters.
    edge = 80 - len("edge-") - len(start)
    printed = f"clear; printf 'mark%s\\033[B\\r{marks}' '-{start}'"
    still_open = {
        "at the cursor": (f"clear; printf 'open%s' '-{start}'; sleep 60", "open-"),
        "up to the edge": (f"clear; printf '%{edge}sedge%s' '' '-{start}'; sleep 60", "edge-"),
        "over the edge": (f"clear; printf '%{edge}swrap%s' '' \"-${{GATE_TOKEN:0:14}}\"; sleep 60", "wrap-"),
        "above a printed mark": (f"{printed}; sleep 60", "mark-"),
        "above a mark of the first process": (f'exec bash -c "{printed}; sleep 60; :"', "mark-"),
        "above a mark, a built-in running": (f"{printed}; read -t 60 -r", "mark-"),
    }
    with suite.server({"restore_save_seconds": 5}, env={"GATE_PAIR_KEY": f"{first}\n{second}"}) as h:
        tabs = {name: h.shell(h.home) for name in [*finished, *still_open]}
        for name, (command, _) in finished.items():
            h.type(tabs[name], f"{command}\r")
        for name, (command, _) in still_open.items():
            h.type(tabs[name], f"{command}\r")
        time.sleep(12)
        files = {name: (h.restore_folder / f"{tab}.scrollback").read_text("utf-8") for name, tab in tabs.items()}
    for name, (_, want) in finished.items():
        expect.equal(f"finished, {name}: the last saved line", files[name].splitlines()[-1:], [want])
    for name, (_, before) in still_open.items():
        expect.that(before in files[name], f"open, {name}: {before!r} was not saved")
        expect.that(f"{before}{start}" not in files[name], f"open, {name}: the beginning of the secret is in the file")


def folder_notices(h: Server, folder: Path) -> int:
    """How many notices give the command that closes `folder` to others."""
    return sum(f"chmod go-w {folder}" in notice for notice in h.notices())


def open_at_start(h: Server, expect: Expect, folder: Path) -> None:
    good_two(h)
    h.kill()
    before = {name: (h.restore_folder / name).read_bytes() for name in h.files()}
    need(len(h.scrollbacks()) == 2 and "state.json" in before, f"saved before the start: {sorted(before)}")
    folder.chmod(0o777)
    h.start()
    time.sleep(3)
    after = {name: (h.restore_folder / name).read_bytes() for name in h.files()}
    lost = [name for name, data in before.items() if after.get(name) != data]
    expect.equal("(a) saved files gone or changed", sorted(lost), [])
    expect.equal("(a) notices with the chmod line", folder_notices(h, folder), 1)
    folder.chmod(0o755)
    time.sleep(3)
    h.reboot()
    time.sleep(1.5)
    panes = h.panes()
    if expect.equal("(a) tabs back after the chmod and a reboot", len(panes), 2):
        for place, pane in enumerate(panes):
            back = wait(lambda pane=pane: any("kept-" in line for line in h.text(pane)), 10)
            expect.that(back, f"(a) tab {place}: its text is not back")


def open_while_running(h: Server, expect: Expect, folder: Path) -> None:
    tabs = good_two(h)
    folder.chmod(0o777)
    type_and_wait(h, tabs[0], "echo meanwhile-$((40+2))", "meanwhile-42")
    added = h.shell(h.home)
    expect.that(wait(lambda: folder_notices(h, folder), 8), "(b) no notice with the chmod line in 8 s")
    time.sleep(11)
    expect.equal("(b) notices with the chmod line", folder_notices(h, folder), 1)
    folder.chmod(0o755)
    file = h.restore_folder / f"{tabs[0]}.scrollback"
    expect.that(wait(lambda: b"meanwhile-42" in file.read_bytes(), 7), "(b) the text printed meanwhile was not saved")
    state = h.restore_folder / "state.json"
    expect.that(wait(lambda: added in json.loads(state.read_bytes())["terminals"], 7), "(b) the new tab was not saved")
    h.reboot()
    time.sleep(1.5)
    expect.equal("(b) tabs back after a reboot", len(h.panes()), 3)


def panes_showing(h: Server, words: list[str]) -> list[int]:
    """In how many panes each of `words` is a line of the text."""
    texts = [{line.strip() for line in h.text(pane)} for pane in h.panes()]
    return [sum(word in lines for lines in texts) for word in words]


def marks(h: Server) -> dict[str, tuple[int, int, int]]:
    """Each saved file's inode, time of its last write and size: another file, or a write, changes them."""
    stats = {name: (h.restore_folder / name).stat() for name in h.files()}
    return {name: (stat.st_ino, stat.st_mtime_ns, stat.st_size) for name, stat in stats.items()}


def held_back(
    h: Server,
    expect: Expect,
    label: str,
    spoil: Callable[[], None],
    mend: Callable[[], None],
    said: Callable[[str], bool],
) -> None:
    """The saved tabs cannot be used at the start, for what `spoil` does, until `mend`; meanwhile a tab is opened."""
    tabs = good_two(h)
    h.kill()
    before = marks(h)
    need(len(h.scrollbacks()) == 2 and "state.json" in before, f"saved before the start: {sorted(before)}")
    spoil()
    h.start()
    pid = h.pid
    # The new server counts its panes from the start again, so this one may bear an old pane's id.
    type_and_wait(h, h.shell(h.home), "echo new-tab-$((40+2))", "new-tab-42")
    time.sleep(8)
    after = marks(h)
    lost = sorted(name for name, mark in before.items() if after.get(name) != mark)
    expect.equal(f"{label} saved files gone or written", lost, [])
    notices = h.notices()
    expect.that(sum(map(said, notices)) == 1, f"{label} want one notice with the reason, got {notices}")
    mend()
    words = [*(f"kept-{tab}-1" for tab in tabs), "new-tab-42"]
    end = time.monotonic() + 8
    wait(lambda: panes_showing(h, words) == [1, 1, 1], 8)
    expect.equal(f"{label} panes showing {words} without a restart", panes_showing(h, words), [1, 1, 1])
    expect.that(h.pid == pid and running(pid), f"{label} the server is not the same one")
    time.sleep(max(0.0, end - time.monotonic()))
    h.reboot()
    wait(lambda: panes_showing(h, words) == [1, 1, 1], 10)
    expect.equal(f"{label} panes showing {words} after the reboot", panes_showing(h, words), [1, 1, 1])


def used_before_chmod(h: Server, expect: Expect, folder: Path) -> None:
    close = f"chmod go-w {folder}"
    spoil, mend = (lambda: folder.chmod(0o777)), (lambda: folder.chmod(0o755))
    held_back(h, expect, "(c)", spoil, mend, lambda notice: close in notice)


def update_while_held(suite: Suite, h: Server, expect: Expect) -> None:
    good_two(h)
    h.kill()
    before = {name: (h.restore_folder / name).read_bytes() for name in h.files()}
    folder = h.state / "boltty"
    folder.chmod(0o777)
    h.start()
    pane = h.shell(h.home)
    # A new build at the server's path (a fresh copy, a new inode), as a package upgrade leaves it.
    staged = h.program.with_name(".staged")
    shutil.copy2(h.program, staged)
    os.replace(staged, h.program)
    assert h.owner
    close = f"chmod go-w {folder}"
    code, message = error_of(raw_call(h.owner, 3, "update_server")) or ("", "the update went ahead")
    if not expect.that(code == "update_refused" and close in message, f"(d) update_server: {code!r} {message!r}"):
        return
    if suite.cli:
        command = [str(suite.cli), "update-server", "--socket", str(h.sock)]
        done = subprocess.run(command, env=h.env(), capture_output=True, text=True, timeout=60, check=False)
        told = done.returncode == 1 and close in done.stderr
        expect.that(told, f"(d) update-server: exit {done.returncode}, {done.stderr[-300:]!r}")
    expect.equal("(d) panes after the refusal", h.panes(), [pane])
    h.live(pane)
    after = {name: (h.restore_folder / name).read_bytes() for name in h.files()}
    expect.equal("(d) saved files gone or changed", sorted(n for n, data in before.items() if after.get(n) != data), [])
    folder.chmod(0o755)
    until(lambda: len(h.panes()) == 3, "(d) the old tabs back after the chmod", 8)
    time.sleep(2)
    reply = raw_call(h.owner, 3, "update_server")
    need(reply.get("ok") is True and reply["result"].get("updating") is True, f"(d) after the chmod: {reply}")
    time.sleep(3)
    h.owner = Conn(h.sock)
    h.owner.call(3, "auth", token=Path(str(h.sock) + ".owner").read_text().strip())
    expect.equal("(d) panes after the update", len(h.panes()), 3)


def v18(suite: Suite, expect: Expect) -> None:
    with suite.server({"restore_save_seconds": 5}) as h:
        try:
            update_while_held(suite, h, expect)
        except Fail as error:
            expect.problems.append(f"update_while_held: {error}")
    for story in (open_at_start, open_while_running, used_before_chmod):
        for place in ("boltty", "the socket's"):
            with suite.server({"restore_save_seconds": 5}) as h:
                try:
                    story(h, expect, h.state / "boltty" if place == "boltty" else h.restore_folder)
                except Fail as error:
                    expect.problems.append(f"{story.__name__}, {place} folder: {error}")


def disk_full(suite: Suite, expect: Expect) -> None:
    for blocks in (0, 2):
        fill_disk(suite, expect, blocks)


def fill_disk(suite: Suite, expect: Expect, blocks: int) -> None:
    with suite.server({"restore_save_seconds": 5}, small_disk=True) as h:
        ballast = h.state_seen / "ballast"

        def fill() -> None:
            with ballast.open("wb", buffering=0) as file, contextlib.suppress(OSError):
                while file.write(b"\0" * 4096):
                    pass
            os.truncate(ballast, ballast.stat().st_size - blocks * 4096)
            left = os.statvfs(h.state_seen).f_bavail
            need(left == blocks, f"the small file system has {left} blocks left, want {blocks}")

        def said(notice: str) -> bool:
            return bool(re.search(r"no space left on device|disk is full", notice, re.IGNORECASE))

        held_back(h, expect, f"(a) {blocks} blocks left:", fill, ballast.unlink, said)


def state_unreadable(suite: Suite, expect: Expect) -> None:
    with suite.server({"restore_save_seconds": 5}) as h:
        state = h.restore_folder / "state.json"

        def said(notice: str) -> bool:
            return str(state) in notice and bool(re.search(r"permission denied|chmod", notice, re.IGNORECASE))

        held_back(h, expect, "(b)", lambda: state.chmod(0), lambda: state.chmod(0o600), said)


def state_damaged(suite: Suite, expect: Expect) -> None:
    def cut_short(data: bytes) -> bytes:
        return data[: len(data) // 2]

    def unknown_version(data: bytes) -> bytes:
        return json.dumps({**json.loads(data), "version": 99}).encode()

    for label, damage in (("(c) cut in half:", cut_short), ("(c) version 99:", unknown_version)):
        with suite.server({"restore_save_seconds": 5}) as h:
            good_two(h)
            h.kill()
            state = h.restore_folder / "state.json"
            damaged = damage(state.read_bytes())
            state.write_bytes(damaged)
            saved_before = {name: (h.restore_folder / name).read_bytes() for name in h.files()}

            def kept(h: Server = h, wanted: dict[str, bytes] = saved_before) -> list[str]:
                """The files of before whose bytes are in a file under the state folder now."""
                files = [path for path in (h.state / "boltty").rglob("*") if path.is_file()]
                private = {path.read_bytes() for path in files if path.stat().st_mode & 0o777 == 0o600}
                return sorted(name for name, data in wanted.items() if data in private)

            h.start()
            type_and_wait(h, h.shell(h.home), "echo new-tab-$((40+2))", "new-tab-42")
            time.sleep(8)
            expect.equal(f"{label} files of before still kept", kept(), sorted(saved_before))
            expect.equal(f"{label} V11's notice", h.notices().count(FRESH), 1)

            def names_it(notice: str, damaged: bytes = damaged) -> bool:
                """Whether the notice names the damaged file, or a folder that holds it."""
                paths = [Path(word.strip("\"'\u201c\u201d.,;:()")) for word in notice.split() if "/" in word]
                found = [file for path in paths for file in (path, *path.rglob("*")) if file.is_file()]
                return any(file.read_bytes() == damaged for file in found)

            named = sum(map(names_it, h.notices()))
            expect.that(named == 1, f"{label} {named} notices name where the damaged file is, want 1: {h.notices()}")
            h.reboot()
            wait(lambda h=h: panes_showing(h, ["new-tab-42"]) == [1], 10)
            shown = panes_showing(h, ["new-tab-42"])
            expect.equal(f"{label} panes showing the new tab's text after the reboot", shown, [1])
            expect.equal(f"{label} files of before kept after the reboot", kept(), sorted(saved_before))
            h.write_settings({"restore_save_seconds": 5, "restore_scrollback_lines": 0})
            wait(lambda kept=kept: kept() == ["state.json"], 3)
            expect.equal(f"{label} files of before kept with no saved lines", kept(), ["state.json"])
            h.write_settings({"restore_layout": False})
            wait(lambda kept=kept: not kept(), 3)
            expect.equal(f"{label} files of before kept with restore_layout off", kept(), [])


def v19(suite: Suite, expect: Expect) -> None:
    for story in (disk_full, state_unreadable, state_damaged):
        try:
            story(suite, expect)
        except Fail as error:
            expect.problems.append(f"{story.__name__}: {error}")


CHECKS: dict[str, tuple[str, Callable[[Suite, Expect], None]]] = {
    "V1": ("layout-back", v1),
    "V2": ("text-back", v2),
    "V2b": ("no-lines", v2b),
    "V3": ("masked-on-disk", v3),
    "V4": ("private-files", v4),
    "V5": ("files-follow-panes", v5),
    "V6": ("programs-from-the-list", v6),
    "V7": ("agents-by-resume", v7),
    "V8": ("starts-on-connect", v8),
    "V9": ("writes-not-per-output", v9),
    "V10": ("off-removes", v10),
    "V11": ("bad-files", v11),
    "V12": ("interrupted", v12),
    "V13": ("per-socket", v13),
    "V14": ("handover-is-not-restart", v14),
    "V15": ("settings-group", v15),
    "V16": ("output-during-a-save", v16),
    "V17": ("last-line-whole", v17),
    "V18": ("folder-open-to-others", v18),
    "V19": ("saved-tabs-unusable", v19),
}
# Each planted fault (BOLTTY_CONTROL_FAULT) and the checks it must fail; every other check passes under it.
FAULTS: dict[str, list[str]] = {
    "restored-pane-in-home": ["V1"],
    "restored-line-missing": ["V2", "V2b"],
    "restored-not-dimmed": ["V2"],
    "unmasked-save": ["V3"],
    "rows-masked-one-by-one": ["V3"],
    "world-readable": ["V4"],
    "files-kept": ["V5"],
    "any-command-run": ["V6"],
    "state-line-typed": ["V6"],
    "resume-guessed": ["V7"],
    "started-before-client": ["V8"],
    "written-on-output": ["V9"],
    "files-left": ["V10", "V19"],
    "raw-bytes-shown": ["V11"],
    "all-or-nothing": ["V11"],
    "programs-restarted": ["V12"],
    "socket-ignored": ["V13"],
    "handover-as-restart": ["V14"],
    "restore-row-not-written": ["V15"],
    "restore-layout-in-general": ["V15"],
    "saved-time-after-text": ["V16"],
    "last-line-undecided": ["V17"],
    "open-text-finished": ["V17"],
    "any-mark-finishes": ["V17"],
    "open-state-files-removed": ["V18"],
    "open-state-folder-unsaid": ["V18", "V19"],
    "unsaved-output-forgotten": ["V18"],
    "update-drops-held-tabs": ["V18"],
    "failed-restore-goes-on": ["V19"],
    "saved-files-swapped-singly": ["V19"],
    "damaged-state-dropped": ["V19"],
    "held-tabs-wait-for-restart": ["V18", "V19"],
}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--server", required=True, help="the boltty-server program")
    parser.add_argument("--cli", help="the boltty-cli program")
    parser.add_argument("--app", help="the window program (V15)")
    parser.add_argument("--fault", choices=FAULTS)
    parser.add_argument("--only", help="comma-separated check numbers")
    parser.add_argument("--handover", action="store_true", help="the build carries the handover (V14)")
    parser.add_argument("--keep", action="store_true")
    arguments = parser.parse_args()
    wanted = (
        arguments.only.split(",")
        if arguments.only
        else [n for n in CHECKS if (n != "V14" or arguments.handover) and (n != "V15" or arguments.app)]
    )
    if unknown := [number for number in wanted if number not in CHECKS]:
        parser.error(f"unknown checks: {unknown}")
    take_lock(Path(__file__).resolve(), sys.argv[1:])
    server = Path(arguments.server).resolve()
    cli = Path(arguments.cli).resolve() if arguments.cli else None
    app = Path(arguments.app).resolve() if arguments.app else None
    suite = Suite(server, cli, arguments.fault, arguments.keep, arguments.handover, app)
    for number in wanted:
        name, check = CHECKS[number]
        suite.run(number, name, check)
    code = suite.finish()
    if suite.window_suite and not arguments.keep:
        shutil.rmtree(suite.window_suite.work, ignore_errors=True)
    return code


if __name__ == "__main__":
    sys.exit(main())
