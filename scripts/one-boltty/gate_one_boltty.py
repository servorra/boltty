#!/usr/bin/env python3
"""Gate for 2.1 part 1: three programs, the old names gone, a server free of graphics code.

Built to the one-boltty plan, part 1, and its build contract, with the choice of three programs and no links (Y216 A):
`boltty` is the window only, `boltty-cli` takes every command,
`boltty-server` serves. Each finds the others only beside its own executable, never through PATH.

Usage: gate_one_boltty.py --bin DIR [--tree DIR] [--package FILE ...] [--old-server PATH] [--older-server PATH]
                          [--systemd] [--only P1,S2,...] [--fault NAME] [--keep]

--bin is the folder holding boltty, boltty-cli and boltty-server (a pin, built with control-faults for the faults
that live in the programs). --tree is the source tree they were built from (default: this checkout); P2, P3, P6, P7
and S1's cargo tree read it. --package names the built Arch packages (boltty, boltty-cli, boltty-server, or their
-git names) for P5. --old-server is a 2.0.2 or later `boltty-gui`, --older-server one from before the server stop
command (v2.0.0-dev.52 is used), for S5; without the options they are taken from the folder $BOLTTY_GATE_PINS names
(pkg/v2.0.2/pkg/boltty-git/usr/bin/boltty-gui and tmp/pins/dev52-server/boltty-gpui under it), and S5 fails saying so
when neither is given. S6 changes units in the user manager it talks to, so it runs only with --systemd, on a machine
whose user manager is not someone's own desktop session (a container or a gate server); without it S6 prints FAIL "not run". The window checks use side_window.SideWindow under
the gate lock (BOLTTY_GATE_LOCK_HELD=1 when the caller holds it); every server runs on a private socket.

Expected results, fixed before the build:
  P1 parity     every command in parity.py's COMMANDS, run on its 2.1 program from --bin, gives the exit status,
                stdout and stderr recorded from the 2.0 programs (parity-2.0.json), after the same normalising, except
                that `--print-defaults` is compared as JSON: the 2.0 keys keep their values and their order among
                themselves, less parity.RETIRED_DEFAULTS, which must be gone (2026-12-09: ai_history_turns and
                ai_history_kib retired), and the other keys are exactly parity.ADDED_DEFAULTS (the settings 2.1 adds, by name;
                their values are their own features' gates' to check; a decision changed 2026-12-06, since a
                whole-text match failed on every new setting); every command in EXCEPTIONS gives its fixed result; `boltty-cli --help` exits 0 and names every HELP_WORDS
                entry; `boltty-server --stdio --socket S`, with a server on S and {"v":3,"id":"1","op":"hello"} on
                stdin, answers within 5 s one JSON line with "ok": true and result.server_pid that server's process
                ID; and scripts/gate-m9.py passes on --bin's boltty-cli (edit in a PTY).
  P2 names      no tracked file's path or text holds boltty-gui, boltty_gui, boltty-gpui, boltty_gpui or BOLTTY_GPUI,
                except: CHANGELOG.md's released sections (headings for versions below 2.1.0) and the lines of its
                2.1 section under a "Breaking changes" heading; packaging/*/boltty.install; scripts/one-boltty/.
                Each of these exceptions must match at least one line, or the stale exception is a failure.
  P3 crates     the workspace members are exactly MEMBERS; Cargo.lock has no package winit or cosmic-text.
  P4 focus      a window with notify_after_seconds 1 and a fake notify-send first in PATH: `sleep 2` in the shown,
                focused tab's pane gives no call within 4 s; `sleep 2` in the other tab's pane gives exactly one.
  P5 package    the --package files: usr/bin holds exactly boltty in package boltty, boltty-cli in boltty-cli,
                boltty-server in boltty-server; boltty's desktop file has Exec=boltty (first word) and its metainfo
                names <binary>boltty</binary> and no other binary; boltty depends on boltty-cli and boltty-server;
                boltty-server holds usr/lib/systemd/user/boltty-server.service with ExecStart=/usr/bin/boltty-server,
                Restart=on-failure, KillMode=process and WantedBy=default.target; no package holds a path with
                ".wants/"; no package's .INSTALL runs systemctl enable, start or restart.
  P6 upgrade    for packaging/arch and packaging/arch-git, bash sourcing boltty.install: post_upgrade 2.1.0-1 2.0.3-1
                prints text naming boltty-gui, boltty-gpui, "boltty-cli hook ask" and "boltty-cli mcp";
                post_upgrade 2.1.1-1 2.1.0-1 prints nothing.
  P7 final      the entries of scripts/gate-final.sh are exactly those of gate-final-2.0.txt minus FINAL_RETIRED
                (each with its reason) plus FINAL_ADDED (each with its gate).
  S1 no-gui     for boltty-server and boltty-cli: `cargo tree -p NAME -e normal --prefix none` in --tree names no
                forbidden crate (FORBIDDEN_PARTS, FORBIDDEN_NAMES); the ELF's NEEDED entries are within NEEDED_OK;
                the file holds none of GUI_LIBRARIES' names; the file is at most 25 MB.
  S2 headless   `env -i` with HOME, XDG folders and PATH=/usr/bin:/bin only: boltty-server --socket S makes S within
                10 s; through the owner API, `sh -c 'printf hello; exit 3'` in a new tab exits 3 with output exactly
                hello; `boltty-cli server status --socket S` (same env) exits 0 naming 1 pane; `boltty-cli server
                stop --socket S` exits 0, and then S and the process are gone.
  S3 sibling    a decoy boltty-server (a script that writes a marker and sleeps) first in PATH: a window started
                from --bin runs a server whose /proc exe is --bin's boltty-server; `boltty-cli server reset
                --socket` (same PATH) gives a new server with that exe too; the marker never appears.
  S4 notice     a window on the server it started: no window-notice text holding "boltty-cli server restart" within
                5 s of the first frame; a window from --bin on a server started from a copy of --bin in another
                folder: within 5 s the window-notice text holds "boltty-cli server restart".
  S5 old-server a --old-server server (`boltty-gui --server --socket S`): `boltty-cli server status --socket S`
                names its version; a window from --bin attaches to it (its hello's server_pid is that server's, and
                the window draws a side-tab-row or tab); `boltty-cli server reset --socket S` exits 0, the old
                process is gone, and the new server's exe is --bin's boltty-server. The same reset on an
                --older-server server (no server_stop operation, so the reset uses SIGTERM): the same results.
  S6 unit       a unit boltty-server-gate-<pid>.service written for the user manager (ExecStart=--bin's
                boltty-server --socket S, Restart=on-failure, KillMode=process), BOLTTY_UNIT naming it for the
                programs: `systemctl --user start` makes it active; `boltty-cli server status --socket S` holds "Run
                by boltty-server-gate-<pid>.service."; `boltty-cli server reset --socket S` gives a hello
                server_pid equal to the unit's new MainPID, other than before; a window on S runs no server of its
                own (its hello's server_pid is MainPID); a pane's `setsid sleep 3001 &` starts within 15 s and
                survives `boltty-cli server stop --socket S`, which leaves the unit inactive and S gone; `boltty-cli
                server reset` typed in a pane (not the owner) exits non-zero and MainPID is unchanged. The unit is
                removed afterwards.
  Since 2.5 `server restart` hands the server over in its own process with its shells kept
  (scripts/instances/gate_restart_handover.py); `server reset` is what restart was before, so S3, S5 and S6 run it,
  with their expected results unchanged otherwise. S4's notice still names `boltty-cli server restart`: a server of
  the same build in another folder can be handed over.

Planted faults:
  in the programs (BOLTTY_CONTROL_FAULT): parity-command-missing (P1: import-colors unknown), no-focus-report (P4),
  server-needs-display (S2), server-from-path (S3 S5), notice-own-file (S4), restart-keeps-server (S3 S5),
  restart-beside-unit (S6). (S3 and S5 both run `server reset`, so its two faults reach both; measured 2026-12-17.)
  planted by the gate on its own copy of what it reads: name-added (P2: a README line naming boltty-gui),
  stale-exception (P2: an exception for a file with no hit), winit-back (P3: a winit package in Cargo.lock),
  old-link-kept (P5: usr/bin/boltty-gui in package boltty), unit-enabled (P5: a default.target.wants link),
  install-silent (P6: post_upgrade prints nothing), install-always (P6: post_upgrade always prints the notice),
  final-entry-dropped (P7: one entry gone), server-check-on-window (S1: the window's file checked as the server).

Prints "PASS <check>" or "FAIL <check>: why" per check, then PASS (exit 0) or FAIL (exit 1).
"""

from __future__ import annotations

import argparse
import base64
import fcntl
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import tarfile
import tempfile
import time
import traceback
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(REPO / "scripts/side-tabs"))
sys.path.insert(0, str(REPO / "scripts/window-chrome"))
sys.path.insert(0, str(REPO / "scripts"))
import parity
from chrome_harness import Conn, Fail, private_folder

# The 2.0 servers S5 replaces, below the folder BOLTTY_GATE_PINS names when --old-server and --older-server are not
# given (no machine path in the gate).
PINS = os.environ.get("BOLTTY_GATE_PINS")
DEFAULT_OLD = (
    Path(PINS) / "pkg/v2.0.2/pkg/boltty-git/usr/bin/boltty-gui" if PINS else None
)
DEFAULT_OLDER = Path(PINS) / "tmp/pins/dev52-server/boltty-gpui" if PINS else None

CHECKS = ("P1", "P2", "P3", "P4", "P5", "P6", "P7", "S1", "S2", "S3", "S4", "S5", "S6")
PROGRAM_FAULTS = {
    "parity-command-missing": "P1",
    "no-focus-report": "P4",
    "server-needs-display": "S2",
    "server-from-path": "S3",
    "notice-own-file": "S4",
    "restart-keeps-server": "S5",
    "restart-beside-unit": "S6",
}
GATE_FAULTS = {
    "name-added": "P2",
    "stale-exception": "P2",
    "winit-back": "P3",
    "old-link-kept": "P5",
    "unit-enabled": "P5",
    "install-silent": "P6",
    "install-always": "P6",
    "final-entry-dropped": "P7",
    "server-check-on-window": "S1",
}
# gate-final.sh reads the faults and the check each must fail from this map.
FAULTS = {**PROGRAM_FAULTS, **GATE_FAULTS}
OLD_NAMES = re.compile(r"boltty[-_]gui|boltty[-_]gpui|BOLTTY_GPUI")
MEMBERS = {
    "crates/boltty",
    "crates/boltty-cli",
    "crates/boltty-client",
    "crates/boltty-server",
    "crates/boltty-core",
    "crates/boltty-api",
    "crates/boltty-state",
    "crates/boltty-vt",
    "crates/boltty-vte",
    "crates/boltty-edit",
    "crates/boltty-editor",
    "crates/boltty-mask",
    "crates/boltty-syntax",
    "crates/boltty-transcript",
    "crates/boltty-acp",
    "crates/boltty-model",
    "crates/boltty-lsp",
    "crates/boltty-git",
}
# A crate is forbidden when one of the parts of its name (split at "-" and "_") is one of FORBIDDEN_PARTS, or its whole
# name is in FORBIDDEN_NAMES: so ash, ash-window, wayland-client, x11rb, xkbcommon-dl and yeslogic-fontconfig-sys are,
# and ashpd (a D-Bus desktop portal client, no graphics) is not.
FORBIDDEN_PARTS = {
    "gpui",
    "winit",
    "wgpu",
    "wayland",
    "x11",
    "x11rb",
    "xcb",
    "xkbcommon",
    "fontconfig",
    "freetype",
    "ash",
}
FORBIDDEN_NAMES = {"cosmic-text", "khronos-egl"}
NEEDED_OK = {
    "libsqlite3.so.0",
    "libgcc_s.so.1",
    "libm.so.6",
    "libc.so.6",
    "ld-linux-x86-64.so.2",
}
GUI_LIBRARIES = (
    b"libwayland",
    b"libxkbcommon",
    b"libvulkan",
    b"libEGL",
    b"libX11",
    b"libxcb",
    b"libfontconfig",
)
SIZE_LIMIT = 25 * 1024 * 1024
# Entries of gate-final.sh that go with the old window, each with its reason; empty until the builder names any.
FINAL_RETIRED: dict[str, str] = {
    "editor-pane": (
        "scripts/gate-editor-pane.sh is retired: its window checks were written for the old window's editor pane "
        "(its Save control), removed with the old window in 2.1; scripts/editor/gate_pane.py (run by gate-editor.sh, "
        "the gate-final entry editor) runs the same stories on the current pane, with the controls gate, loose "
        "numbers and the engine check, and gate_document.py D1 runs editor-core-gate"
    ),
    "editor-pane-faults": "the faults of scripts/gate-editor-pane.sh, retired with it (see editor-pane)",
}
# Entries gate-final.sh gained after gate-final-2.0.txt was recorded, each with the gate it runs.
FINAL_ADDED: dict[str, str] = {
    "help": "scripts/one-boltty/gate_help.py, --help and -h on every program and command, with its fault",
    "release-paths": "scripts/one-boltty/gate_release_paths.py, no build-machine path in the release binaries, with its faults",
    "static": "scripts/one-boltty/gate_static.py, the static musl boltty-server and boltty-cli, with its faults",
    "build-isolation": "scripts/one-boltty/gate_build_isolation.py, release builds of two checkouts in one target folder, with its fault",
    "one-boltty": "scripts/one-boltty/gate_one_boltty.py, part 1: three programs, the old names gone, a server free of graphics code",
    "sessions-p1": "scripts/sessions/gate_sessions_p1.py, sessions, phase 1: names, per-client state, limits, with its faults",
    "sessions-p2a": "scripts/sessions/gate_sessions_p2a.py, the owner's command line, boltty-cli, with its faults",
    "sessions-p2b": "scripts/sessions/gate_sessions_p2b.py, the text client, boltty-cli attach, with its faults",
    "handover": "scripts/sessions/gate_handover.py, a session server update that keeps the shells, with its faults",
    "restore": "scripts/sessions/gate_restore.py, what a session server brings back after a restart, with its faults",
    "ssh-transport": "scripts/remote/gate_ssh_transport.py, Boltty over the system ssh, connect and attach, with its faults",
    "remote-window": "scripts/remote/gate_remote_window.py, the window for a host reached over ssh, with its faults",
    "server-term": "scripts/terminal-pane/gate_server_term.py, the session server ends within 2 s of SIGTERM",
    "side-drag": "scripts/side-tabs/gate_side_drag.py, moving tabs and projects in the side tabs, with its faults",
    "accounts-page": "scripts/accounts/gate_accounts_page.py, Accounts & models, the page in a real window",
    "accounts-keys": "scripts/accounts/gate_accounts_keys.py, Accounts & models, keys, requests and logs",
    "accounts-signin": "scripts/accounts/gate_accounts_signin.py, Accounts & models, the ChatGPT sign-in against a fake",
    "final-steps": "scripts/one-boltty/gate_final_steps.py, this list of steps, its dry run and how prove runs faults",
}
UPGRADE_WORDS = ("boltty-gui", "boltty-gpui", "boltty-cli hook ask", "boltty-cli mcp")
HELLO = '{"v":3,"id":"1","op":"hello"}\n'

results: dict[str, bool] = {}


class Run:
    def __init__(self, args: argparse.Namespace) -> None:
        self.bin: Path = args.bin.resolve()
        self.tree: Path = args.tree.resolve()
        self.packages: list[Path] = [p.resolve() for p in args.package or []]
        self.old: Path | None = args.old_server.resolve() if args.old_server else None
        self.older: Path | None = (
            args.older_server.resolve() if args.older_server else None
        )
        self.systemd: bool = args.systemd
        self.fault: str | None = args.fault
        self.keep: bool = args.keep

    def program(self, name: str) -> Path:
        return self.bin / name

    @property
    def program_fault(self) -> dict[str, str]:
        return (
            {"BOLTTY_CONTROL_FAULT": self.fault} if self.fault in PROGRAM_FAULTS else {}
        )


def report(check: str, wrong: list[str], note: str = "") -> None:
    results[check] = not wrong
    if wrong:
        print(f"FAIL {check}: {'; '.join(wrong)[:1200]}", flush=True)
    else:
        print(f"PASS {check}{': ' + note if note else ''}", flush=True)


def stopped(error: BaseException) -> str:
    frame = (
        traceback.extract_tb(error.__traceback__)[-1] if error.__traceback__ else None
    )
    return f"stopped: {error!r}" + (
        f" at {Path(frame.filename).name}:{frame.lineno}" if frame else ""
    )


def wait(test: Callable[[], object], seconds: float, step: float = 0.1) -> object:
    deadline = time.monotonic() + seconds
    while True:
        value = test()
        if value or time.monotonic() >= deadline:
            return value
        time.sleep(step)


def alive(pid: int) -> bool:
    try:
        return "State:\tZ" not in Path(f"/proc/{pid}/status").read_text()
    except OSError:
        return False


def exe_of(pid: int) -> str:
    try:
        return os.readlink(f"/proc/{pid}/exe").removesuffix(" (deleted)")
    except OSError:
        return ""


def served_by(spawned: int) -> int:
    """The session server a started boltty-server runs: the started process itself, or, when that process is the
    server's reaper (`--reaper` in its command line, a server without a unit of its own), its child running the same
    program. A process that cannot be read is returned as it is."""
    try:
        argv = Path(f"/proc/{spawned}/cmdline").read_bytes().split(b"\0")
        exe = os.readlink(f"/proc/{spawned}/exe")
    except OSError:
        return spawned
    if b"--reaper" not in argv:
        return spawned
    found = []
    for task in Path(f"/proc/{spawned}/task").iterdir():
        for child in (task / "children").read_text().split():
            try:
                if os.readlink(f"/proc/{child}/exe") == exe:
                    found.append(int(child))
            except OSError:
                continue
    return found[0] if len(found) == 1 else spawned


@contextmanager
def scratch(run: Run) -> Iterator[Path]:
    work = Path(tempfile.mkdtemp(prefix="boltty-one-"))
    try:
        private_folder(work)
        yield work
    finally:
        if not run.keep:
            shutil.rmtree(work, ignore_errors=True)


def bare_env(work: Path, path: str = "/usr/bin:/bin") -> dict[str, str]:
    """HOME, the XDG folders and PATH only: no DISPLAY, WAYLAND_DISPLAY or BOLTTY_SOCKET."""
    env = parity.scratch_env(work)
    env["PATH"] = path
    return env


def hello_pid(sock: Path) -> int | None:
    try:
        return Conn(sock).call(3, "hello").get("server_pid")
    except (OSError, Fail, ValueError):
        return None


def owner_of(sock: Path) -> Conn:
    owner = Conn(sock)
    owner.call(3, "auth", token=Path(str(sock) + ".owner").read_text().strip())
    return owner


def start_server(
    binary: Path, sock: Path, env: dict[str, str], args: tuple[str, ...] = ()
) -> subprocess.Popen:
    process = subprocess.Popen(
        [str(binary), *args, "--socket", str(sock)],
        env=env,
        cwd=env.get("HOME", "/"),
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        start_new_session=True,
    )
    if not wait(lambda: sock.exists() and hello_pid(sock), 10):
        process.kill()
        raise Fail(f"{binary.name} made no answering socket within 10 s")
    return process


def kill_group(pid: int | None) -> None:
    if not pid:
        return
    try:
        os.killpg(os.getpgid(pid), signal.SIGKILL)
    except OSError:
        try:
            os.kill(pid, signal.SIGKILL)
        except OSError:
            pass


def cli(
    run: Run, env: dict[str, str], *words: str, timeout: float = 20
) -> tuple[int, str]:
    done = subprocess.run(
        [str(run.program("boltty-cli")), *words],
        env={**env, **run.program_fault},
        capture_output=True,
        text=True,
        timeout=timeout,
        check=False,
    )
    return done.returncode, done.stdout + done.stderr


@contextmanager
def gate_lock() -> Iterator[None]:
    """The window gates' lock, unless the caller holds it."""
    if os.environ.get("BOLTTY_GATE_LOCK_HELD") == "1":
        yield
        return
    path = Path(
        os.environ.get("BOLTTY_GATE_LOCK")
        or f"{os.environ.get('TMPDIR', '/tmp')}/boltty-gate.lock"
    )
    with path.open("a") as handle:
        fcntl.flock(handle, fcntl.LOCK_EX)
        try:
            yield
        finally:
            fcntl.flock(handle, fcntl.LOCK_UN)


def window(
    run: Run,
    work: Path,
    config: dict | None = None,
    extra_env: dict[str, str] | None = None,
):
    from side_window import SideWindow

    settings = {
        "tab_style": "vertical",
        "tools_panel": "off",
        "command_input": "classic",
        "restore_layout": False,
        "new_window_panes": 1,
        "animations": False,
        "cursor_blink": "off",
        **(config or {}),
    }
    fault = run.fault if run.fault in PROGRAM_FAULTS else None
    return SideWindow(
        work,
        run.program("boltty"),
        settings,
        fault=fault,
        keep=run.keep,
        extra_env=extra_env,
    )


# ---------------------------------------------------------------- P checks


def defaults_differ(got: str, want: str) -> list[str]:
    """P1's comparison of `--print-defaults`: the 2.0 keys with their values and order (less the retired ones, which must
    be gone), plus exactly the added ones."""
    try:
        new, old = json.loads(got), json.loads(want)
    except ValueError as error:
        return [f"print-defaults stdout is not JSON: {error} ({got!r:.120})"]
    wrong = [
        f"print-defaults {key}: {new.get(key, 'missing')!r} (2.0: {value!r})"
        for key, value in old.items()
        if key not in parity.RETIRED_DEFAULTS and new.get(key, "missing") != value
    ]
    wrong += [f"print-defaults still holds the retired {key}" for key in parity.RETIRED_DEFAULTS if key in new]
    kept = [key for key in new if key in old]
    if kept != [key for key in old if key not in parity.RETIRED_DEFAULTS]:
        wrong.append("print-defaults: the 2.0 keys are in another order")
    added = {key for key in new if key not in old}
    missing = sorted(set(parity.ADDED_DEFAULTS) - added)
    unexpected = sorted(added - set(parity.ADDED_DEFAULTS))
    if missing or unexpected:
        # The keys 2.1 adds are a set: their order among themselves is not checked, so only names are reported.
        wrong.append(
            f"print-defaults keys beyond 2.0's: missing {missing}, not in ADDED_DEFAULTS {unexpected}"
        )
    return wrong


def p1(run: Run) -> list[str]:
    recorded = json.loads(parity.RECORDING.read_text(encoding="utf-8"))["commands"]
    wrong = []
    for ident, want in recorded.items():
        if ident in parity.EXCEPTIONS:
            continue  # its later result is fixed in EXCEPTIONS and checked below
        got = parity.run_one(
            run.program(want["program"]),
            want["argv"],
            want["stdin"],
            None,
            run.program_fault,
        )
        for part in ("exit", "stdout", "stderr"):
            if ident == "print-defaults" and part == "stdout":
                wrong += defaults_differ(got["stdout"], want["stdout"])
                continue
            if got[part] != want[part]:
                wrong.append(
                    f"{ident} {part}: {got[part]!r:.160} (2.0: {want[part]!r:.160})"
                )
    for ident, (program, argv, code, out, err) in parity.EXCEPTIONS.items():
        got = parity.run_one(run.program(program), argv, "", None, run.program_fault)
        if (
            got["exit"] != code
            or not re.fullmatch(out, got["stdout"])
            or not re.fullmatch(err, got["stderr"])
        ):
            wrong.append(
                f"{ident}: exit {got['exit']}, stdout {got['stdout']!r:.120}, stderr {got['stderr']!r:.160}"
            )
    got = parity.run_one(
        run.program("boltty-cli"), ["--help"], "", None, run.program_fault
    )
    missing = [w for w in parity.HELP_WORDS if w not in got["stdout"] + got["stderr"]]
    if got["exit"] != 0 or missing:
        wrong.append(f"boltty-cli --help: exit {got['exit']}, missing {missing}")
    with scratch(run) as work:
        env = bare_env(work)
        sock = work / "s.sock"
        server = start_server(
            run.program("boltty-server"), sock, {**env, **run.program_fault}
        )
        try:
            done = subprocess.run(
                [str(run.program("boltty-server")), "--stdio", "--socket", str(sock)],
                input=HELLO,
                env=env,
                capture_output=True,
                text=True,
                timeout=5,
                check=False,
            )
            line = (done.stdout.splitlines() or [""])[0]
            try:
                reply = json.loads(line)
            except ValueError:
                reply = {}
            if (
                reply.get("ok") is not True
                or reply.get("result", {}).get("server_pid") != served_by(server.pid)
            ):
                wrong.append(f"--stdio hello: {line!r:.200} (server {served_by(server.pid)})")
        finally:
            kill_group(server.pid)
    m9 = subprocess.run(
        [
            sys.executable,
            str(REPO / "scripts/gate-m9.py"),
            str(run.program("boltty-cli")),
        ],
        capture_output=True,
        text=True,
        timeout=300,
        check=False,
        env={**os.environ, **run.program_fault},
    )
    if m9.returncode != 0:
        wrong.append(
            f"gate-m9.py on boltty-cli: exit {m9.returncode}: {(m9.stdout + m9.stderr).strip()[-200:]!r}"
        )
    return wrong


def tracked(tree: Path) -> list[str]:
    done = subprocess.run(
        ["git", "ls-files", "-z"], cwd=tree, capture_output=True, check=True
    )
    return [p for p in done.stdout.decode().split("\0") if p]


def changelog_allowed(lines: list[str]) -> set[int]:
    """Line numbers (from 1) of CHANGELOG.md that may name the old programs."""
    allowed, released, breaking = set(), False, False
    for number, line in enumerate(lines, 1):
        heading = re.match(r"^##\s+\[?v?(\d+)\.(\d+)\.(\d+)", line)
        if heading:
            major, minor = int(heading.group(1)), int(heading.group(2))
            released, breaking = (major, minor) < (2, 1), False
        elif line.startswith("## "):
            released, breaking = False, False
        elif line.startswith("### "):
            breaking = "breaking change" in line.lower()
        if released or breaking:
            allowed.add(number)
    return allowed


EXCEPTION_RULES: dict[str, Callable[[str], bool]] = {
    "CHANGELOG.md sections": lambda path: path == "CHANGELOG.md",
    "packaging/*/boltty.install": lambda path: bool(
        re.fullmatch(r"packaging/[^/]+/boltty\.install", path)
    ),
    "this gate": lambda path: path.startswith("scripts/one-boltty/"),
}


def p2(run: Run) -> list[str]:
    files = tracked(run.tree)
    rules = dict(EXCEPTION_RULES)
    extra_line = None
    if run.fault == "name-added":
        extra_line = ("README.md", "Start it with boltty-gui.")
    if run.fault == "stale-exception":
        rules["a stale one"] = lambda path: path == "docs/no-such-file.md"
    hits, used = [], {name: 0 for name in rules}
    for path in files:
        if OLD_NAMES.search(path) and not any(rule(path) for rule in rules.values()):
            hits.append(f"path {path}")
        full = run.tree / path
        try:
            text = full.read_text(encoding="utf-8")
        except (OSError, UnicodeDecodeError):
            continue
        lines = text.splitlines()
        if extra_line and path == extra_line[0]:
            lines.append(extra_line[1])
        allowed = changelog_allowed(lines) if path == "CHANGELOG.md" else set()
        for number, line in enumerate(lines, 1):
            if not OLD_NAMES.search(line):
                continue
            rule = next((name for name, test in rules.items() if test(path)), None)
            if rule is None or (path == "CHANGELOG.md" and number not in allowed):
                hits.append(f"{path}:{number}: {line.strip()[:100]}")
            else:
                used[rule] += 1
    wrong = (
        [f"{len(hits)} lines name an old program, first: {hits[:5]}"] if hits else []
    )
    stale = [name for name, count in used.items() if count == 0]
    if stale:
        wrong.append(f"exceptions matching nothing: {stale}")
    return wrong


def p3(run: Run) -> list[str]:
    import tomllib

    manifest = tomllib.loads((run.tree / "Cargo.toml").read_text(encoding="utf-8"))
    members = set(manifest.get("workspace", {}).get("members", []))
    wrong = []
    if members != MEMBERS:
        wrong.append(
            f"members: extra {sorted(members - MEMBERS)}, missing {sorted(MEMBERS - members)}"
        )
    lock = (run.tree / "Cargo.lock").read_text(encoding="utf-8")
    if run.fault == "winit-back":
        lock += '\n[[package]]\nname = "winit"\nversion = "0.30.0"\n'
    for name in ("winit", "cosmic-text"):
        if re.search(rf'^name = "{re.escape(name)}"$', lock, re.MULTILINE):
            wrong.append(f"Cargo.lock holds {name}")
    return wrong


def p4(run: Run) -> list[str]:
    with scratch(run) as work:
        fake = work / "fake-bin"
        fake.mkdir()
        calls = work / "notify-calls.txt"
        script = fake / "notify-send"
        script.write_text(
            f'#!/bin/sh\nprintf "%s\\n" "$*" >> "{calls}"\n', encoding="utf-8"
        )
        script.chmod(0o755)
        path = f"{fake}:/usr/bin:/bin"
        win = window(run, work, {"notify_after_seconds": 1}, {"PATH": path})
        try:
            win.new_tab()
            win.key("ctrl+1")
            time.sleep(1)
            win.focus_window()
            shown = win.workspace()["active"]
            other = 1 - shown
            win.send(shown, "sleep 2\n")
            time.sleep(4)
            wrong = []
            count = len(calls.read_text().splitlines()) if calls.exists() else 0
            if count:
                wrong.append(
                    f"the focused pane's command gave {count} notify-send calls"
                )
            win.send(other, "sleep 2\n")
            time.sleep(4)
            after = len(calls.read_text().splitlines()) if calls.exists() else 0
            if after - count != 1:
                wrong.append(
                    f"the other tab's command gave {after - count} calls, want 1"
                )
            return wrong
        finally:
            win.close()


def package_members(package: Path) -> tuple[dict[str, bytes], str]:
    """{path: content for small text files, b"" otherwise} and the package's name from .PKGINFO."""
    found, name = {}, ""
    with tarfile.open(package, "r:*") as tar:
        for member in tar.getmembers():
            path = member.name.removeprefix("./")
            data = b""
            if member.isfile() and member.size < 1 << 20:
                handle = tar.extractfile(member)
                data = handle.read() if handle else b""
            found[path] = data
            if path == ".PKGINFO":
                name = next(
                    (
                        line.split("=", 1)[1].strip()
                        for line in data.decode().splitlines()
                        if line.startswith("pkgname")
                    ),
                    "",
                )
    return found, name


def p5(run: Run) -> list[str]:
    if not run.packages:
        return ["no --package given"]
    contents = {}
    for package in run.packages:
        files, name = package_members(package)
        contents[name.removesuffix("-git")] = (name, files)
    if run.fault == "old-link-kept" and "boltty" in contents:
        contents["boltty"][1]["usr/bin/boltty-gui"] = b""
    if run.fault == "unit-enabled" and "boltty-server" in contents:
        contents["boltty-server"][1][
            "usr/lib/systemd/user/default.target.wants/boltty-server.service"
        ] = b""
    wrong = []
    if set(contents) != {"boltty", "boltty-cli", "boltty-server"}:
        wrong.append(
            f"packages {sorted(contents)}, want boltty, boltty-cli and boltty-server"
        )
    for base, (name, files) in contents.items():
        bins = sorted(p for p in files if p.startswith("usr/bin/") and p != "usr/bin/")
        if bins != [f"usr/bin/{base}"]:
            wrong.append(f"{name}: usr/bin holds {bins}")
        if any(".wants/" in p for p in files):
            wrong.append(
                f"{name}: an enabled unit link {[p for p in files if '.wants/' in p]}"
            )
        install = files.get(".INSTALL", b"").decode(errors="replace")
        if re.search(r"systemctl[^\n]*\b(enable|start|restart)\b", install):
            wrong.append(f"{name}: .INSTALL runs systemctl enable, start or restart")
    window_files = contents.get("boltty", ("", {}))[1]
    desktops = [
        d
        for p, d in window_files.items()
        if p.startswith("usr/share/applications/") and p.endswith(".desktop")
    ]
    for desktop in desktops:
        exec_line = next(
            (ln for ln in desktop.decode().splitlines() if ln.startswith("Exec=")), ""
        )
        if exec_line.removeprefix("Exec=").split()[:1] != ["boltty"]:
            wrong.append(f"desktop file {exec_line!r}")
    if not desktops:
        wrong.append("package boltty has no desktop file")
    metainfo = b"".join(
        d for p, d in window_files.items() if p.endswith(".metainfo.xml")
    )
    if re.findall(rb"<binary>([^<]*)</binary>", metainfo) != [b"boltty"]:
        wrong.append(
            f"metainfo binaries {re.findall(rb'<binary>([^<]*)</binary>', metainfo)}"
        )
    info = window_files.get(".PKGINFO", b"").decode()
    depends = {
        line.split("=", 1)[1].strip().split(">")[0].split("=")[0]
        for line in info.splitlines()
        if line.startswith("depend")
    }
    for need in ("boltty-cli", "boltty-server"):
        if not any(d.removesuffix("-git") == need for d in depends):
            wrong.append(f"package boltty does not depend on {need}")
    unit = (
        contents.get("boltty-server", ("", {}))[1]
        .get("usr/lib/systemd/user/boltty-server.service", b"")
        .decode()
    )
    for line in (
        "ExecStart=/usr/bin/boltty-server",
        "Restart=on-failure",
        "KillMode=process",
        "WantedBy=default.target",
    ):
        if line not in unit.splitlines():
            wrong.append(f"the unit lacks {line}")
    return wrong


def p6(run: Run) -> list[str]:
    wrong = []
    for folder in ("packaging/arch", "packaging/arch-git"):
        script = run.tree / folder / "boltty.install"
        if not script.exists():
            wrong.append(f"no {folder}/boltty.install")
            continue
        text = script.read_text(encoding="utf-8")
        if run.fault == "install-silent":
            text += "\npost_upgrade() { :; }\n"
        if run.fault == "install-always":
            text += "\npost_upgrade() { echo boltty-gui boltty-gpui 'boltty-cli hook ask' 'boltty-cli mcp'; }\n"
        for new, old, should in (
            ("2.1.0-1", "2.0.3-1", True),
            ("2.1.1-1", "2.1.0-1", False),
        ):
            done = subprocess.run(
                ["bash", "-c", f'{text}\npost_upgrade "$1" "$2"', "install", new, old],
                capture_output=True,
                text=True,
                timeout=10,
                check=False,
            )
            said = done.stdout + done.stderr
            if should:
                missing = [w for w in UPGRADE_WORDS if w not in said]
                if missing:
                    wrong.append(f"{folder}: from {old} the notice lacks {missing}")
            elif said.strip():
                wrong.append(f"{folder}: from {old} it printed {said.strip()[:120]!r}")
    return wrong


def final_entries(text: str) -> list[str]:
    return re.findall(
        r'^\s+"([a-z0-9][a-z0-9-]*)\|(?:suite|locked|prove)\|', text, re.MULTILINE
    )


def p7(run: Run) -> list[str]:
    before = [
        line.strip()
        for line in (HERE / "gate-final-2.0.txt")
        .read_text(encoding="utf-8")
        .splitlines()
        if line.strip() and not line.startswith("#")
    ]
    after = final_entries(
        (run.tree / "scripts/gate-final.sh").read_text(encoding="utf-8")
    )
    if run.fault == "final-entry-dropped" and after:
        after = after[1:]
    want = [name for name in before if name not in FINAL_RETIRED] + list(FINAL_ADDED)
    if sorted(after) != sorted(want):
        return [
            f"gate-final entries: missing {sorted(set(want) - set(after))}, extra {sorted(set(after) - set(want))}"
        ]
    return []


# ---------------------------------------------------------------- S checks


def forbidden(crate: str) -> bool:
    return crate in FORBIDDEN_NAMES or bool(
        set(re.split(r"[-_]", crate)) & FORBIDDEN_PARTS
    )


def s1(run: Run) -> list[str]:
    wrong = []
    for name in ("boltty-server", "boltty-cli"):
        binary = run.program(
            "boltty" if run.fault == "server-check-on-window" else name
        )
        tree = subprocess.run(
            [
                "cargo",
                "tree",
                "--offline",
                "-p",
                name,
                "-e",
                "normal",
                "--prefix",
                "none",
            ],
            cwd=run.tree,
            capture_output=True,
            text=True,
            timeout=300,
            check=False,
        )
        if tree.returncode != 0:
            wrong.append(f"{name}: cargo tree failed: {tree.stderr.strip()[-200:]!r}")
        crates = {line.split()[0] for line in tree.stdout.splitlines() if line.strip()}
        bad = sorted(c for c in crates if forbidden(c))
        if bad:
            wrong.append(f"{name}: crates {bad}")
        dynamic = subprocess.run(
            ["readelf", "-d", str(binary)], capture_output=True, text=True, check=False
        ).stdout
        needed = set(re.findall(r"\(NEEDED\)\s+Shared library: \[([^\]]+)\]", dynamic))
        if not needed or needed - NEEDED_OK:
            wrong.append(f"{name}: NEEDED {sorted(needed)}")
        data = binary.read_bytes()
        named = [lib.decode() for lib in GUI_LIBRARIES if lib in data]
        if named:
            wrong.append(f"{name}: the file names {named}")
        if len(data) > SIZE_LIMIT:
            wrong.append(f"{name}: {len(data) / 1048576:.1f} MB, want at most 25")
    return wrong


def s2(run: Run) -> list[str]:
    with scratch(run) as work:
        env = bare_env(work)
        sock = work / "s.sock"
        wrong = []
        try:
            server = start_server(
                run.program("boltty-server"), sock, {**env, **run.program_fault}
            )
        except Fail as error:
            return [str(error)]
        try:
            owner = owner_of(sock)
            tab = owner.call(1, "open_tab", allow_agent=False)["tab_id"]
            command = owner.call(
                1,
                "run",
                tab_id=tab,
                argv=["sh", "-c", "printf hello; exit 3"],
                cwd=env["HOME"],
            )["command_id"]
            status = {}
            deadline = time.monotonic() + 10
            while time.monotonic() < deadline and status.get("done") is not True:
                status = owner.call(
                    1, "wait", tab_id=tab, command_id=command, timeout_ms=1000
                )
            out = owner.call(
                1,
                "get_output",
                tab_id=tab,
                command_id=command,
                offset=0,
                limit=4096,
                encoding="base64",
            )
            text = base64.b64decode(out.get("data", ""))
            if status.get("exit_code") != 3 or text != b"hello":
                wrong.append(
                    f"the command: exit {status.get('exit_code')}, output {text!r}"
                )
            code, said = cli(run, env, "server", "status", "--socket", str(sock))
            if code != 0 or not re.search(r"\b1 pane", said):
                wrong.append(f"status: exit {code}, {said.strip()!r:.200}")
            pid = served_by(server.pid)
            code, said = cli(run, env, "server", "stop", "--socket", str(sock))
            if code != 0 or not wait(lambda: not sock.exists() and not alive(pid), 5):
                wrong.append(
                    f"stop: exit {code}, socket there {sock.exists()}, server alive {alive(pid)}"
                )
        finally:
            kill_group(server.pid)
        return wrong


def s3(run: Run) -> list[str]:
    with scratch(run) as work:
        decoy = work / "decoy"
        decoy.mkdir()
        marker = work / "decoy-ran"
        (decoy / "boltty-server").write_text(
            f'#!/bin/sh\ntouch "{marker}"\nexec sleep 600\n', encoding="utf-8"
        )
        (decoy / "boltty-server").chmod(0o755)
        path = f"{decoy}:/usr/bin:/bin"
        win = window(run, work, extra_env={"PATH": path})
        new_pid = None
        try:
            wrong = []
            sock = win.work / "window.sock"
            first = hello_pid(sock)
            if not first or exe_of(first) != str(run.program("boltty-server")):
                wrong.append(f"the window's server {first} runs {exe_of(first or 0)!r}")
            env = {**win.env, "PATH": path}
            code, said = cli(run, env, "server", "reset", "--socket", str(sock))
            new_pid = wait(lambda: (p := hello_pid(sock)) and p != first and p, 10)
            if (
                code != 0
                or not new_pid
                or exe_of(int(new_pid)) != str(run.program("boltty-server"))
            ):
                wrong.append(
                    f"reset: exit {code} {said.strip()!r:.120}, new server {new_pid} runs {exe_of(int(new_pid or 0))!r}"
                )
            if marker.exists():
                wrong.append("the decoy in PATH ran")
            return wrong
        finally:
            win.close()
            kill_group(int(new_pid) if new_pid else None)


def notice(win: object) -> str:
    line = win.landmark_lines("window-notice").get(0) or {}  # type: ignore[attr-defined]
    return str(line.get("text") or "")


def s4(run: Run) -> list[str]:
    wrong = []
    with scratch(run) as work:
        win = window(run, work)
        try:
            time.sleep(5)
            if "boltty-cli server restart" in notice(win):
                wrong.append(f"own server: notice {notice(win)!r}")
        finally:
            win.close()
    with scratch(run) as work:
        other = work / "other-build"
        other.mkdir()
        for name in ("boltty", "boltty-cli", "boltty-server"):
            shutil.copy2(run.program(name), other / name)
        sock = work / "scale-1/window.sock"
        private_folder(work / "scale-1")
        for name in ("home", "config", "data", "state", "runtime", "cache"):
            private_folder(work / "scale-1" / name)
        server = start_server(other / "boltty-server", sock, bare_env(work / "scale-1"))
        try:
            win = window(run, work)
            try:
                if not wait(lambda: "boltty-cli server restart" in notice(win), 5):
                    wrong.append(f"other build's server: notice {notice(win)!r}")
            finally:
                win.close()
        finally:
            kill_group(server.pid)
    return wrong


def s5(run: Run) -> list[str]:
    wrong = []
    if (
        run.old is None
        or run.older is None
        or not run.old.is_file()
        or not run.older.is_file()
    ):
        return [
            f"S5 needs --old-server and --older-server, or BOLTTY_GATE_PINS (old {run.old}, older {run.older})"
        ]
    for label, old in (("2.0.2", run.old), ("dev.52", run.older)):
        with scratch(run) as work:
            private_folder(work / "scale-1")
            env = bare_env(work / "scale-1")
            sock = work / "scale-1/window.sock"
            server = start_server(old, sock, env, ("--server",))
            new_pid, win = None, None
            try:
                if label == "2.0.2":
                    code, said = cli(
                        run, env, "server", "status", "--socket", str(sock)
                    )
                    if code != 0 or "2.0.2" not in said:
                        wrong.append(
                            f"{label}: status exit {code}: {said.strip()!r:.160}"
                        )
                    # The window stays open through the restart: closing it stops every server on its socket,
                    # which would end the old server before the restart could.
                    win = window(run, work)
                    if hello_pid(sock) != server.pid or not win.screen("main-window"):
                        wrong.append(
                            f"{label}: the window did not attach to the old server"
                        )
                code, said = cli(run, env, "server", "reset", "--socket", str(sock))
                old_pid = server.pid
                gone = wait(lambda old_pid=old_pid: not alive(old_pid), 10)
                new_pid = wait(
                    lambda sock=sock, old_pid=old_pid: (
                        (p := hello_pid(sock)) and p != old_pid and p
                    ),
                    10,
                )
                if (
                    code != 0
                    or not gone
                    or not new_pid
                    or exe_of(int(new_pid)) != str(run.program("boltty-server"))
                ):
                    wrong.append(
                        f"{label}: reset exit {code} {said.strip()!r:.120}, old gone {bool(gone)}, "
                        f"new {new_pid} runs {exe_of(int(new_pid or 0))!r}"
                    )
            finally:
                if win is not None:
                    win.close()
                kill_group(server.pid)
                kill_group(int(new_pid) if new_pid else None)
    return wrong


def systemctl(*words: str) -> subprocess.CompletedProcess:
    return subprocess.run(
        ["systemctl", "--user", *words],
        capture_output=True,
        text=True,
        timeout=30,
        check=False,
    )


def main_pid(unit: str) -> int:
    return int(systemctl("show", "-p", "MainPID", "--value", unit).stdout.strip() or 0)


def s6(run: Run) -> list[str]:
    if not run.systemd:
        return [
            "not run: S6 needs --systemd, on a machine whose user manager is not someone's own desktop session"
        ]
    unit = f"boltty-server-gate-{os.getpid()}.service"
    folder = (
        Path(os.environ.get("XDG_CONFIG_HOME", Path.home() / ".config"))
        / "systemd/user"
    )
    folder.mkdir(parents=True, exist_ok=True)
    wrong = []
    with scratch(run) as work:
        sock = work / "s.sock"
        fault = (
            f"Environment=BOLTTY_CONTROL_FAULT={run.fault}\n"
            if run.program_fault
            else ""
        )
        (folder / unit).write_text(
            "[Service]\nType=simple\n"
            f"ExecStart={run.program('boltty-server')} --socket {sock}\n{fault}"
            "Restart=on-failure\nKillMode=process\n",
            encoding="utf-8",
        )
        env = {**os.environ, "BOLTTY_UNIT": unit}
        try:
            systemctl("daemon-reload")
            systemctl("start", unit)
            if not wait(
                lambda: (
                    systemctl("is-active", unit).stdout.strip() == "active"
                    and sock.exists()
                ),
                10,
            ):
                return [
                    f"{unit} did not start: {systemctl('status', unit).stdout[-300:]!r}"
                ]
            code, said = cli(run, env, "server", "status", "--socket", str(sock))
            if f"Run by {unit}." not in said:
                wrong.append(f"status: {said.strip()!r:.200}")
            before = main_pid(unit)
            code, said = cli(run, env, "server", "reset", "--socket", str(sock))
            after = wait(lambda: (p := main_pid(unit)) != before and p, 10)
            if code != 0 or not after or hello_pid(sock) != after:
                wrong.append(
                    f"reset: exit {code}, MainPID {before} -> {after}, hello {hello_pid(sock)}"
                )
            owner = owner_of(sock)
            tab = owner.call(1, "open_tab", allow_agent=True)["tab_id"]
            owner.call(
                1,
                "run",
                tab_id=tab,
                argv=["sh", "-c", "setsid sleep 3001 & sleep 60"],
                cwd=str(work),
            )
            sleeper = wait(
                lambda: [
                    p
                    for p in Path("/proc").iterdir()
                    if p.name.isdigit() and _cmdline(p) == "sleep 3001"
                ],
                15,
            )
            if not sleeper:
                wrong.append("the pane's setsid sleep never started (15 s)")
            pane_cli = owner.call(
                1,
                "run",
                tab_id=owner.call(1, "open_tab", allow_agent=True)["tab_id"],
                argv=[
                    str(run.program("boltty-cli")),
                    "server",
                    "reset",
                    "--socket",
                    str(sock),
                ],
                cwd=str(work),
            )
            time.sleep(3)
            if main_pid(unit) != after:
                wrong.append(
                    f"a pane's reset changed MainPID to {main_pid(unit)} ({pane_cli})"
                )
            # What the sleeper is, right before the stop: its process group and session against the pane shell's.
            # A sleeper still in the pane's session would end with the pane, which is no fault of the stop.
            shell_ids = next(
                (
                    ids
                    for p in Path("/proc").iterdir()
                    if p.name.isdigit()
                    and _cmdline(p).startswith("sh -c setsid sleep 3001")
                    and (ids := stat_ids(int(p.name)))
                ),
                None,
            )
            sleeper_ids = stat_ids(int(sleeper[0].name)) if sleeper else None
            code, said = cli(run, env, "server", "stop", "--socket", str(sock))
            if not wait(
                lambda: (
                    systemctl("is-active", unit).stdout.strip() != "active"
                    and not sock.exists()
                ),
                10,
            ):
                wrong.append(
                    f"stop: exit {code}, unit {systemctl('is-active', unit).stdout.strip()}, socket {sock.exists()}"
                )
            if sleeper and not alive(int(sleeper[0].name)):
                wrong.append(
                    "the pane's setsid sleep died with the stop "
                    f"(before the stop: sleeper pgid/sid {sleeper_ids}, pane shell pgid/sid {shell_ids})"
                )
            for entry in sleeper or []:
                try:
                    os.kill(int(entry.name), signal.SIGKILL)
                except OSError:
                    pass
        finally:
            systemctl("stop", unit)
            (folder / unit).unlink(missing_ok=True)
            systemctl("daemon-reload")
    return wrong


def stat_ids(pid: int) -> tuple[int, int] | None:
    """(process group, session) of `pid` from /proc/PID/stat, or None when it is gone."""
    try:
        stat = Path(f"/proc/{pid}/stat").read_text()
    except OSError:
        return None
    # The command name sits in parentheses and may hold spaces; the fields after it start with the state.
    fields = stat[stat.rindex(")") + 2 :].split()
    return int(fields[2]), int(fields[3])


def _cmdline(entry: Path) -> str:
    try:
        return (
            (entry / "cmdline")
            .read_bytes()
            .replace(b"\0", b" ")
            .decode(errors="replace")
            .strip()
        )
    except OSError:
        return ""


# ---------------------------------------------------------------- running

BODIES: dict[str, Callable[[Run], list[str]]] = {
    "P1": p1,
    "P2": p2,
    "P3": p3,
    "P4": p4,
    "P5": p5,
    "P6": p6,
    "P7": p7,
    "S1": s1,
    "S2": s2,
    "S3": s3,
    "S4": s4,
    "S5": s5,
    "S6": s6,
}
WINDOW_CHECKS = {"P4", "S3", "S4", "S5"}


def main() -> int:
    parser = argparse.ArgumentParser(
        description="2.1 part 1 gate: three programs, old names gone, no GUI server."
    )
    parser.add_argument("--bin", type=Path, required=True)
    parser.add_argument("--tree", type=Path, default=REPO)
    parser.add_argument("--package", type=Path, action="append")
    parser.add_argument("--old-server", type=Path, default=DEFAULT_OLD)
    parser.add_argument("--older-server", type=Path, default=DEFAULT_OLDER)
    parser.add_argument("--systemd", action="store_true")
    parser.add_argument("--only", default="")
    parser.add_argument("--fault", choices=sorted({**PROGRAM_FAULTS, **GATE_FAULTS}))
    parser.add_argument("--keep", action="store_true")
    args = parser.parse_args()
    run = Run(args)
    only = [c for c in args.only.split(",") if c]
    if set(only) - set(CHECKS):
        parser.error(f"unknown checks {sorted(set(only) - set(CHECKS))}")
    chosen = only or (
        [{**PROGRAM_FAULTS, **GATE_FAULTS}[run.fault]] if run.fault else list(CHECKS)
    )
    # The checks that read only the source tree or the packages run without the programs.
    for name in (
        ("boltty", "boltty-cli", "boltty-server")
        if set(chosen) - {"P2", "P3", "P5", "P6", "P7"}
        else ()
    ):
        if not run.program(name).is_file():
            print(f"FAIL: no {name} in {run.bin}")
            return 2
    for check in chosen:
        try:
            if check in WINDOW_CHECKS:
                with gate_lock():
                    wrong = BODIES[check](run)
            else:
                wrong = BODIES[check](run)
        except Exception as error:  # noqa: BLE001 - a check that cannot finish fails and says why
            wrong = [stopped(error)]
        report(check, wrong)
    passed = all(results[c] for c in chosen)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
