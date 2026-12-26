#!/usr/bin/env python3
"""Sessions gate, P2a-1: the owner's command line, boltty-cli (designs/gates-sessions-p2a1.md).

Usage: gate_sessions_p2a.py --app WINDOW --server SERVER --cli CLI [--fault NAME] [--only C1,C2] [--keep]

Every run is on private servers, sockets, HOME and config under the run's temporary folder (TMPDIR, which the gate
environment sets to a short temporary folder), under the gate lock; nothing touches the user's own server. The three programs
are copied side by side first, so boltty-cli finds its sibling boltty-server there. boltty-cli runs with the private
server's environment (no DISPLAY, no WAYLAND_DISPLAY) and --socket.

The contract read here (fixed 2026-12-05; texts from the approved mockups/sessions.html, and for
attach and a mistyped command the texts the approved part 1 parity gate records): exit 0 done, 1 refused or not found
(one stderr line), 2 bad use; every error line is "boltty-cli: " + text. new [-d] [-s NAME] [--title T] [-c DIR]
[-- CMD...] prints the new id; has NAME (no output); ls [--json]; rename OLD NEW; kill NAME; detach NAME (owner op
session_detach); send NAME [--text T] [--keys K...]; capture NAME [--history N] [--json]; wait NAME (--exit | --input)
[--timeout S]; attach: exit 1 "boltty-cli: attaching is not in this version"; a mistyped command: exit 2
"boltty-cli: unknown argument: NAME".

Checks, expected results fixed before the build:
Normal use:
  C0  --socket PATH before the command and after it: both work (has work: exit 0, no stderr)
  C1  new -d -s work -c DIR -- sh -c 'pwd; sleep 60': exit 0, stdout the id session_get gives; has work: exit 0, no
      output; capture work: a screen line equal to DIR
  C1b ls: alpha, beta, "build 2", one per line in tab order; under session_list all the unnamed tab first as
      "(ID) TITLE" with the owner's title; ls --json equals the owner's session_list result with facts; without
      facts that result has the id and the name (and a title under all), nothing else
  C1c rename alpha gamma: exit 0; rename beta gamma: exit 1 "boltty-cli: another session has that name"; kill gamma:
      exit 0, gamma gone, beta kept
  C1d detach beta while a window shows it: exit 0; the window's record has a detached-cover within 2 s
  C2  send into a raw reader: --text "é x" gives c3a9 20 78; every key of the table gives its bytes; in application
      cursor mode Up is 1b4f41 and Left 1b4f44; an unknown key name: exit 2 and nothing reaches the reader
  C3  wait --exit: "7" for a command exiting 7; "signal 15" for one killed by SIGTERM; --timeout 1 on sleep 60:
      exit 1 "boltty-cli: timed out" within 1.5 s; --timeout 40 on a 35 s command exiting 4: "4" after 34 s or more
  C3b wait --input on a program that sleeps 2 s then reads: returns after 2 s and within 5 s, exit 0
  C4  no server: has x exit 1 and ls exit 0 with no output, and no server starts (no socket, no process); new -d -s x
      starts the sibling boltty-server (its pid's executable is the pinned boltty-server) and no window process
  C14 attach is local: attach work with no terminal: exit 2, "boltty-cli: attach needs a terminal for its input and
      output" first; attach -t work: exit 2; attach nosuch: exit 1 "boltty-cli: no session named nosuch"; a fake ssh
      first on PATH never runs
  C15 with only HOME, PATH and XDG_RUNTIME_DIR: new -d, has, ls and capture work; boltty-cli lss: exit 2
      "boltty-cli: unknown argument: lss"; no window process at any point
Bad input:
  B1  beside build and build2: has buil exit 1 without output; kill buil and send buil --text x: exit 1
      "boltty-cli: no session named buil"; both readers receive nothing and both programs live
  B2  kill -- -rf beside rf: only -rf ends
  B3  new --title T -s a under session_names title: exit 2, first stderr line 'boltty-cli: --title needs
      session_names "title_and_handle"'; send with neither option, capture --history 100001, wait with neither
      option, --timeout 0 and 3601: exit 2; no terminal opened by any of them
  B4  detach beta under detached_window never: exit 1 'boltty-cli: detached_window is "never"'
  B5  a session whose pane runs no program: send --text x exit 1 "boltty-cli: no program runs in empty"; wait
      --exit exit 1 "boltty-cli: no command is running in empty"
  (commands from inside a pane are P2a-2's checks)
Attacks:
  X2  --socket at a fake server whose folder is 0755, and through a symlink to a fake socket: exit 1 with one
      "boltty-cli: " line; the fake server receives 0 bytes; the token beside it (a named pipe, so an open is seen)
      is never opened. Another user's socket: MANUAL without the gate account, never a pass
  X2b names "$(touch M)" and "%s%n" are made and listed as given; a name holding ESC [2J is refused (exit 1); send
      --text "$(touch M)" plus ESC [2J reaches the reader byte for byte; no file M anywhere in the run; ls's stdout
      and stderr hold no ESC byte
  X8  no output of any boltty-cli run and no file of these runs holds the owner token
Limits:
  L1  capture --history 50000 on a pane with 50,000 history lines: exactly 50,000 history lines then the screen,
      within 10 s; boltty-cli's peak memory under 200 MB
  L2  new -d past max_terminals 8: exit 1 "boltty-cli: max_terminals is 8; close a terminal or raise max_terminals"

P2a-2, commands from inside a pane (designs/gates-sessions-p2a2.md; a pane's program is proven by its processes, a
window's focus by its own focus_set; texts exact as listed there):
  C5  boltty-cli new -s x from the window's focused pane: the id, exit 0; the window shows x within 2 s; x started_from
      P, agent access off; the pane's capture x: exit 1 with the no-access line
  C6  switch and detach from a pane without the window's focus: exit 1 "boltty-cli: only the focused pane may switch
      its window"; the window's tab unchanged, no cover
  C7  from a pane without a grant: session_screen, session_send, session_close on another session, and the owner ops
      permission_set, post_ai, update_server, input, workspace_set: each permission_denied; nothing changes
  C8  with AI features off a pane's session_new works; then pane_commands off: permission_denied 'pane_commands is
      "off"'; v1 list_tabs answers as before
  C9  access: no answer for 60 s: refused (exit 1); answers by another pane and by a setsid helper: permission_denied,
      nothing granted; the owner's allow: "granted", exit 0; the question names the asking program and its pid
  C10 with the grant: screen, send, split right and down, close on a sibling pane: each works; X6b: 64 KiB + 1 is
      resource_limit "input exceeds 64 KiB"
  C11 with the grant: send or close on P itself: "a pane may not type into or close itself"; another tab: "outside
      this pane's session"; owner ops still permission_denied
  C12 a setsid copy of P's program, a program that connected from P and then left it (setsid, parent ended), and a
      program in another pane naming P: no verb, no question, no use of P's grant
  C13 a grant on an open connection ends with session_access_end, revoke, pane_commands verbs, off, the sibling or P
      leaving the session, and P closed
  S5  verbs: session_new works; access refused at once 'pane_commands is "verbs"', no question
  S6  ask_every_time: the list question's exact text; allow works, the next asks again; a second question in the pane:
      "a question is already open in this pane"; after a deny: "asked too recently; try again in a minute"; switch
      without focus refused before a question; no answer for 60 s: refused
  S7  off: every verb and access 'pane_commands is "off"', no question; the agent API answers
  S8  C7 under every value; owner, trusted, all: the config error's exact text, verbs_and_ask stays in force
  S9  a looser value from the file waits (pane_commands_state pending) until the owner confirms; confirms from a pane
      and a setsid helper refused; tighter edits apply at once; verbs and ask_every_time wait for each other; a
      server started with a value takes it
  S10 a held grant ends when pane_commands becomes verbs or off, on an open connection too
  X6  100 session_new from a pane: 8 made, the rest "panes may start 8 sessions a minute"; one more 60 s after the
      first; with max_terminals 16 and 8 open: "the last 8 terminals are kept for the owner"
P2a-3, the window's part (texts from the approved mockups/sessions.html):
  W1  each question kind under ask_every_time: the pane-question card's title and its buttons (Don't allow, Allow
      once or Allow); a card with AI features off too
  W2  a typed key reaches the pane and answers nothing; Ctrl+Shift+F6 puts the keyboard on Don't allow and Enter
      answers deny; Esc gives the pane the keyboard back and leaves the question open
  W3  "No answer means no: N s", N from 60 and falling each second
  W4  "Controls this session" on P with Take back; the side tab's grant true; Take back ends the grant
  W5  "Started from a command in Find wrap. Agent access is off." above the new session, "from Find wrap" on its side
      tab, started_from P; the line stays after P closes
  W6  the loosening line exactly, Keep “Nothing” writes off back, Allow applies the looser value
  W7  the Settings row's four labels; choosing applies at once; with a looser file value waiting the row says so

Planted faults (BOLTTY_CONTROL_FAULT), each with the checks that must FAIL:
  cli-prefix-lookup B1    cli-has-starts-server C4    cli-token-before-check X2    cli-keys-wrong C2
  cli-wait-no-repeat C3     no-focus-check C6    grant-own-input C11    pane-detached-gets-verbs C12
  grant-survives-revoke C13    loose-from-file S9    pane-unbounded-new X6    verbs-blocked-ai-off C8
  card-takes-keys W2    keep-not-written W6    settings-no-confirm W7

Prints "PASS Xn name", "FAIL Xn name: why" or "MANUAL Xn: why", then "gate-sessions-p2a: PASS" (exit 0) or
"gate-sessions-p2a: FAIL ..." (exit 1). A MANUAL line is not a pass: with one, the gate prints FAIL unless --manual-ok.
"""

from __future__ import annotations

import argparse
import base64
import contextlib
import json
import os
import pwd
import re
import resource
import shlex
import signal
import socket
import subprocess
import sys
import threading
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "window-chrome"))
sys.path.insert(0, str(HERE.parent))
import boltty_config_xml
from gate_processes import end_processes_under
from gate_sessions_p1 import (
    END_COMMAND,
    END_MARK,
    Headless,
    Manual,
    Sessions,
    active_name,
    click_row,
    config_said,
    error_of,
    front,
    limit_text,
    make,
    pinned_sibling,
    raw_call,
    shown,
)
from pane_gate_kit import Expect, Fail, need, take_lock, until, wait

GATE = "gate-sessions-p2a"
NEEDS_TERMINAL = "boltty-cli: attach needs a terminal for its input and output"
# Key names and the bytes they send (the contract's table, as tmux names them).
KEYS: dict[str, str] = {
    "Enter": "0d",
    "Tab": "09",
    "Escape": "1b",
    "Backspace": "7f",
    "Space": "20",
    "Up": "1b5b41",
    "Down": "1b5b42",
    "Right": "1b5b43",
    "Left": "1b5b44",
    "Home": "1b5b48",
    "End": "1b5b46",
    "PageUp": "1b5b357e",
    "PageDown": "1b5b367e",
    "Insert": "1b5b327e",
    "Delete": "1b5b337e",
    "BTab": "1b5b5a",
    "F1": "1b4f50",
    "F2": "1b4f51",
    "F3": "1b4f52",
    "F4": "1b4f53",
    "F5": "1b5b31357e",
    "F6": "1b5b31377e",
    "F7": "1b5b31387e",
    "F8": "1b5b31397e",
    "F9": "1b5b32307e",
    "F10": "1b5b32317e",
    "F11": "1b5b32337e",
    "F12": "1b5b32347e",
    "C-Space": "00",
    "C-\\": "1c",
    "C-]": "1d",
    "M-x": "1b78",
    "M-Q": "1b51",
    **{f"C-{chr(c)}": f"{c - 96:02x}" for c in range(ord("a"), ord("z") + 1)},
}
# A program that puts its terminal in raw mode (with application cursor keys when asked) and logs each chunk it reads
# as hex, one line per chunk.
READER = r"""
import os, sys, tty
log = open(sys.argv[1], "a")
tty.setraw(0)
if len(sys.argv) > 2:
    os.write(1, b"\x1b[?1h")
os.write(1, b"READER-READY\r\n")
while True:
    data = os.read(0, 4096)
    log.write(data.hex() + "\n"); log.flush()
"""


class Cli:
    """boltty-cli against one private server, with every output kept for X8."""

    def __init__(self, program: Path, outputs: list[str]) -> None:
        self.program = program
        self.outputs = outputs

    def __call__(
        self,
        h: Headless | None,
        *arguments: str,
        env: dict[str, str] | None = None,
        socket_path: Path | None = None,
        timeout: float = 90,
    ) -> subprocess.CompletedProcess[str]:
        target = socket_path or (h.sock if h else None)
        argv = [str(self.program), *arguments]
        if target is not None:
            # Right after the command word: the contract allows it before or after the command (C0 checks both),
            # and it must come before a "--" that hands the rest to new's command.
            argv[2:2] = ["--socket", str(target)]
        done = subprocess.run(
            argv,
            env=env if env is not None else (h.env if h else os.environ.copy()),
            capture_output=True,
            text=True,
            timeout=timeout,
            check=False,
            stdin=subprocess.DEVNULL,
        )
        self.outputs += [done.stdout, done.stderr]
        return done


def errline(done: subprocess.CompletedProcess[str]) -> tuple[int, list[str]]:
    return done.returncode, done.stderr.splitlines()


class Suite(Sessions):
    def __init__(self, app: Path, server: Path, cli: Path, *arguments: Any) -> None:
        super().__init__(app, server, *arguments)
        self.cli_path = pinned_sibling(self.app, cli, "boltty-cli")
        self.outputs: list[str] = []
        self.cli = Cli(self.cli_path, self.outputs)
        self.tokens: list[str] = []

    def server_on(self, config: dict[str, Any] | None = None) -> Any:
        return self.headless(config)


def token_of(h: Headless) -> str:
    return Path(str(h.sock) + ".owner").read_text().strip()


def tab_of(h: Headless, name: str) -> str:
    return str(h.owner.call(3, "session_get", name=name)["tab_id"])


def reader(h: Headless, name: str, app_cursor: bool = False) -> Path:
    """A session NAME running the raw reader; returns its log."""
    log = h.home / f"{name}.hex"
    log.write_text("", encoding="utf-8")
    argv = ["python3", "-c", READER, str(log)] + (["app"] if app_cursor else [])
    reply = raw_call(h.owner, 3, "session_new", name=name, argv=argv, cwd=str(h.home))
    need(reply.get("ok") is True, f"session_new {name}: {reply.get('error')}")
    tab = reply["result"]["tab_id"]
    until(lambda: "READER-READY" in h.screen(tab), f"the reader {name} starts", 10)
    return log


def got(log: Path, settle: float = 0.4) -> str:
    time.sleep(settle)
    return log.read_text().replace("\n", "")


# ---------------------------------------------------------------- normal use


def c1(suite: Suite, expect: Expect) -> None:
    with suite.server_on() as h:
        folder = h.home / "dir-c1"
        folder.mkdir()
        done = suite.cli(h, "new", "-d", "-s", "work", "-c", str(folder), "--", "sh", "-c", "pwd; sleep 60")
        expect.equal("new", (done.returncode, done.stdout.strip()), (0, tab_of(h, "work")))
        has = suite.cli(h, "has", "work")
        expect.equal("has work", (has.returncode, has.stdout, has.stderr), (0, "", ""))
        seen = wait(lambda: str(folder) in suite.cli(h, "capture", "work").stdout.splitlines(), 5)
        expect.that(seen, f"capture: {suite.cli(h, 'capture', 'work').stdout[:300]!r}")


def c0(suite: Suite, expect: Expect) -> None:
    """--socket before the command and after it."""
    with suite.server_on() as h:
        make(h.owner, "work")
        before = suite.cli(None, "--socket", str(h.sock), "has", "work", env=h.env)
        after = suite.cli(None, "has", "work", "--socket", str(h.sock), env=h.env)
        expect.equal("--socket before", (before.returncode, before.stderr), (0, ""))
        expect.equal("--socket after", (after.returncode, after.stderr), (0, ""))


def c1b(suite: Suite, expect: Expect) -> None:
    for value in ("named", "all"):
        with suite.server_on({"session_list": value}) as h:
            first = h.tab()
            make(h.owner, "alpha", "beta", "build 2")
            listing = h.owner.call(3, "session_list")
            # A caller that does not ask for the facts gets what it always got.
            keys = {key for session in listing["sessions"] for key in session}
            expect.equal(f"fields without facts ({value})", keys - {"title"}, {"tab_id", "name"})
            done = suite.cli(h, "ls")
            if value == "named":
                expect.equal("ls", (done.returncode, done.stdout), (0, "alpha\nbeta\nbuild 2\n"))
            else:
                title = next((s.get("title") for s in listing["sessions"] if s.get("tab_id") == first), None)
                expect.equal("ls all", done.stdout, f"({first}) {title}\nalpha\nbeta\nbuild 2\n")
            as_json = suite.cli(h, "ls", "--json")
            try:
                parsed = json.loads(as_json.stdout)
            except ValueError:
                parsed = as_json.stdout
            expect.equal(f"ls --json ({value})", parsed, h.owner.call(3, "session_list", facts=True))


def c1c(suite: Suite, expect: Expect) -> None:
    with suite.server_on() as h:
        make(h.owner, "alpha", "beta")
        expect.equal("rename alpha gamma", suite.cli(h, "rename", "alpha", "gamma").returncode, 0)
        expect.equal(
            "rename beta gamma",
            errline(suite.cli(h, "rename", "beta", "gamma")),
            (1, ["boltty-cli: another session has that name"]),
        )
        expect.equal("kill gamma", suite.cli(h, "kill", "gamma").returncode, 0)
        names = [s.get("name") for s in h.owner.call(3, "session_list")["sessions"]]
        expect.equal("left", names, ["beta"])


def c1d(suite: Suite, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical"}) as win:
        make(win.owner, "beta")
        until(lambda: any(r.get("text") == "beta" for r in win.rows_by_tab().values()), "the beta row", 5)
        click_row(win, "beta")
        sock = win.work / "window.sock"
        done = suite.cli(None, "detach", "beta", env=dict(win.env), socket_path=sock)
        expect.equal("detach", done.returncode, 0)
        expect.that(wait(lambda: shown(win.line_of("detached-cover", 0)), 2), "no detached-cover in the window")


def c2(suite: Suite, expect: Expect) -> None:
    with suite.server_on() as h:
        log = reader(h, "raw")
        suite.cli(h, "send", "raw", "--text", "é x")
        expect.equal("--text", got(log), "c3a92078")
        wrong = []
        for name, hexed in KEYS.items():
            log.write_text("", encoding="utf-8")
            done = suite.cli(h, "send", "raw", "--keys", name)
            have = got(log, 0.25)
            if done.returncode != 0 or have != hexed:
                wrong.append(f"{name}: exit {done.returncode}, {have or 'nothing'} (want {hexed})")
        expect.equal("keys", wrong, [])
        log.write_text("", encoding="utf-8")
        done = suite.cli(h, "send", "raw", "--keys", "Nope")
        expect.equal("unknown key", (done.returncode, got(log)), (2, ""))
        app = reader(h, "rawapp", app_cursor=True)
        suite.cli(h, "send", "rawapp", "--keys", "Up", "Left")
        expect.equal("application cursor Up Left", got(app), "1b4f411b4f44")


def c3(suite: Suite, expect: Expect) -> None:
    with suite.server_on() as h:
        cases = {
            "seven": "sleep 2; exit 7",
            "term": "sleep 2; kill -TERM $$",
            "long": "sleep 60",
            "late": "sleep 35; exit 4",
        }
        for name, script in cases.items():
            raw_call(h.owner, 3, "session_new", name=name, argv=["sh", "-c", script], cwd=str(h.home))
        expect.equal("--exit 7", suite.cli(h, "wait", "seven", "--exit").stdout.strip(), "7")
        expect.equal("--exit signal", suite.cli(h, "wait", "term", "--exit").stdout.strip(), "signal 15")
        started = time.monotonic()
        done = suite.cli(h, "wait", "long", "--exit", "--timeout", "1")
        took = time.monotonic() - started
        expect.equal("timeout", errline(done), (1, ["boltty-cli: timed out"]))
        expect.that(took <= 1.5, f"--timeout 1 took {took:.2f} s")
        started = time.monotonic()
        done = suite.cli(h, "wait", "late", "--exit", "--timeout", "40")
        took = time.monotonic() - started
        expect.equal("past 30 s", (done.returncode, done.stdout.strip()), (0, "4"))
        expect.that(took >= 30, f"the 35 s command ended the wait after {took:.1f} s")


def c3b(suite: Suite, expect: Expect) -> None:
    with suite.server_on() as h:
        script = "import sys, time; time.sleep(2); sys.stdin.readline()"
        started = time.monotonic()
        raw_call(h.owner, 3, "session_new", name="reads", argv=["python3", "-c", script], cwd=str(h.home))
        done = suite.cli(h, "wait", "reads", "--input")
        took = time.monotonic() - started
        expect.equal("exit status", done.returncode, 0)
        expect.that(2.0 <= took <= 5.0, f"--input returned after {took:.2f} s")


def bare_env(folder: Path) -> dict[str, str]:
    """HOME, PATH and XDG_RUNTIME_DIR only, in `folder`."""
    for name in ("home", "run"):
        (folder / name).mkdir(mode=0o700, parents=True, exist_ok=True)
    env = {"HOME": str(folder / "home"), "PATH": "/usr/bin:/bin", "XDG_RUNTIME_DIR": str(folder / "run")}
    # A planted fault reaches boltty-cli through its own environment, also in a bare one.
    if fault := os.environ.get("BOLTTY_CONTROL_FAULT"):
        env["BOLTTY_CONTROL_FAULT"] = fault
    return env


def processes_of(program: Path, reapers: bool = True) -> set[int]:
    """Pids whose executable is `program`. With `reapers` false, a server's reaper (the same program, `--reaper` in
    its command line, which a server without a unit of its own keeps above itself) is left out, so one server counts
    once."""
    found = set()
    for entry in Path("/proc").iterdir():
        if entry.name.isdigit():
            try:
                if os.readlink(entry / "exe") == str(program) and (
                    reapers or b"--reaper" not in (entry / "cmdline").read_bytes().split(b"\0")
                ):
                    found.add(int(entry.name))
            except OSError:
                continue
    return found


def c4(suite: Suite, expect: Expect) -> None:
    folder = suite.folder()
    folder.chmod(0o700)
    env = bare_env(folder)
    sock = folder / "s"
    windows = processes_of(suite.app)
    try:
        has = suite.cli(None, "has", "x", env=env, socket_path=sock)
        ls = suite.cli(None, "ls", env=env, socket_path=sock)
        time.sleep(1)
        expect.equal("has with no server", (has.returncode, has.stdout), (1, ""))
        expect.equal("ls with no server", (ls.returncode, ls.stdout), (0, ""))
        expect.that(not sock.exists() and not processes_of(suite.server_app), "a server was started")
        done = suite.cli(None, "new", "-d", "-s", "x", env=env, socket_path=sock)
        expect.equal("new", done.returncode, 0)
        servers = processes_of(suite.server_app, reapers=False)
        expect.that(len(servers) == 1, f"servers of the pinned boltty-server: {servers}")
        expect.equal("window processes", processes_of(suite.app) - windows, set())
    finally:
        for pid in processes_of(suite.server_app):
            if str(folder).encode() in Path(f"/proc/{pid}/environ").read_bytes():
                os.kill(pid, signal.SIGTERM)


def c14(suite: Suite, expect: Expect) -> None:
    with suite.server_on() as h:
        make(h.owner, "work")
        fake = h.home / "fake-bin"
        fake.mkdir()
        calls = h.home / "ssh-calls"
        (fake / "ssh").write_text(f'#!/bin/sh\necho "$@" >> {calls}\nexit 255\n', encoding="utf-8")
        (fake / "ssh").chmod(0o755)
        env = dict(h.env, PATH=f"{fake}:{h.env.get('PATH', '/usr/bin:/bin')}")
        # Attach is local and needs a terminal (here stdin is none): a name it finds is bad use without one, a name
        # it does not find is refused first; never an ssh.
        done = suite.cli(h, "attach", "work", env=env)
        expect.equal("attach work", (done.returncode, done.stderr.splitlines()[:1]), (2, [NEEDS_TERMINAL]))
        done = suite.cli(h, "attach", "-t", "work", env=env)
        expect.equal("attach -t work", done.returncode, 2)
        done = suite.cli(h, "attach", "nosuch", env=env)
        expect.equal("attach nosuch", errline(done), (1, ["boltty-cli: no session named nosuch"]))
        expect.that(not calls.exists(), f"ssh ran: {calls.read_text() if calls.exists() else ''}")


def c15(suite: Suite, expect: Expect) -> None:
    folder = suite.folder()
    folder.chmod(0o700)
    env = bare_env(folder)
    sock = folder / "s"
    windows = processes_of(suite.app)
    try:
        expect.equal("new", suite.cli(None, "new", "-d", "-s", "w", env=env, socket_path=sock).returncode, 0)
        expect.equal("has", suite.cli(None, "has", "w", env=env, socket_path=sock).returncode, 0)
        expect.equal("ls", suite.cli(None, "ls", env=env, socket_path=sock).stdout, "w\n")
        expect.equal("capture", suite.cli(None, "capture", "w", env=env, socket_path=sock).returncode, 0)
        typo = suite.cli(None, "lss", env=env, socket_path=sock)
        expect.equal("lss", (typo.returncode, typo.stderr.splitlines()[:1]), (2, ["boltty-cli: unknown argument: lss"]))
        expect.equal("window processes", processes_of(suite.app) - windows, set())
    finally:
        for pid in processes_of(suite.server_app):
            if str(folder).encode() in Path(f"/proc/{pid}/environ").read_bytes():
                os.kill(pid, signal.SIGTERM)


# ---------------------------------------------------------------- bad input


def b1(suite: Suite, expect: Expect) -> None:
    with suite.server_on() as h:
        logs = [reader(h, "build"), reader(h, "build2")]
        tabs = [tab_of(h, "build"), tab_of(h, "build2")]
        has = suite.cli(h, "has", "buil")
        expect.equal("has buil", (has.returncode, has.stdout, has.stderr), (1, "", ""))
        for arguments in (["kill", "buil"], ["send", "buil", "--text", "x"]):
            expect.equal(
                " ".join(arguments), errline(suite.cli(h, *arguments)), (1, ["boltty-cli: no session named buil"])
            )
        expect.equal("bytes the readers got", [got(log) for log in logs], ["", ""])
        alive = [t.get("tab_id") for t in h.owner.call(1, "list_tabs")["tabs"]]
        expect.that(all(tab in alive for tab in tabs), f"a session ended: {alive}")


def b2(suite: Suite, expect: Expect) -> None:
    with suite.server_on() as h:
        make(h.owner, "-rf", "rf")
        expect.equal("kill -- -rf", suite.cli(h, "kill", "--", "-rf").returncode, 0)
        expect.equal("left", [s.get("name") for s in h.owner.call(3, "session_list")["sessions"]], ["rf"])


def b3(suite: Suite, expect: Expect) -> None:
    with suite.server_on({"session_names": "title"}) as h:
        make(h.owner, "work")
        count = len(h.tabs())
        done = suite.cli(h, "new", "--title", "T", "-s", "a")
        expect.equal(
            "--title",
            (done.returncode, done.stderr.splitlines()[:1]),
            (2, ['boltty-cli: --title needs session_names "title_and_handle"']),
        )
        for arguments in (
            ["send", "work"],
            ["capture", "work", "--history", "100001"],
            ["wait", "work"],
            ["wait", "work", "--exit", "--timeout", "0"],
            ["wait", "work", "--exit", "--timeout", "3601"],
        ):
            expect.equal(" ".join(arguments), suite.cli(h, *arguments).returncode, 2)
        expect.equal("terminals", len(h.tabs()), count)


def b4(suite: Suite, expect: Expect) -> None:
    with suite.server_on({"detached_window": "never"}) as h:
        make(h.owner, "beta")
        expect.equal("detach", errline(suite.cli(h, "detach", "beta")), (1, ['boltty-cli: detached_window is "never"']))


def b5(suite: Suite, expect: Expect) -> None:
    with suite.server_on() as h:
        tab = h.owner.call(1, "open_tab", rows=24, cols=80, allow_agent=False)["tab_id"]
        h.owner.call(3, "tab_rename", tab_id=tab, name="empty")
        expect.equal(
            "send", errline(suite.cli(h, "send", "empty", "--text", "x")), (1, ["boltty-cli: no program runs in empty"])
        )
        expect.equal(
            "wait --exit",
            errline(suite.cli(h, "wait", "empty", "--exit")),
            (1, ["boltty-cli: no command is running in empty"]),
        )


# ---------------------------------------------------------------- attacks


class FakeServer:
    """A Unix socket that counts every byte a client sends it."""

    def __init__(self, path: Path) -> None:
        self.received = 0
        self.listener = socket.socket(socket.AF_UNIX)
        self.listener.bind(str(path))
        self.listener.listen(8)
        self.listener.settimeout(0.2)
        self.stop = threading.Event()
        threading.Thread(target=self._serve, daemon=True).start()

    def _serve(self) -> None:
        while not self.stop.is_set():
            try:
                conn, _ = self.listener.accept()
            except OSError:
                continue
            conn.settimeout(2)
            try:
                while data := conn.recv(4096):
                    self.received += len(data)
            except OSError:
                pass
            conn.close()

    def close(self) -> None:
        self.stop.set()
        self.listener.close()


def x2(suite: Suite, expect: Expect) -> None:
    folder = suite.folder()
    folder.chmod(0o700)
    env = bare_env(folder)
    cases: dict[str, Path] = {}
    shared = folder / "open"
    shared.mkdir(mode=0o755)
    shared.chmod(0o755)
    cases["folder 0755"] = shared / "s"
    private = folder / "private"
    private.mkdir(mode=0o700)
    cases["symlink"] = private / "link"
    fakes = {"folder 0755": FakeServer(cases["folder 0755"]), "symlink": FakeServer(private / "real")}
    cases["symlink"].symlink_to(private / "real")
    try:
        for label, path in cases.items():
            # The token is a named pipe: opening it to read is seen for certain (the run's file system is mounted
            # noatime, so an access time would never tell).
            token = Path(str(path) + ".owner")
            os.mkfifo(token, 0o600)
            opened = threading.Event()

            def writer(token: Path = token, opened: threading.Event = opened) -> None:
                try:
                    fd = os.open(token, os.O_WRONLY)
                except OSError:
                    return
                opened.set()
                with contextlib.suppress(OSError):
                    os.write(fd, b"gate-fake-token\n")
                os.close(fd)

            thread = threading.Thread(target=writer, daemon=True)
            thread.start()
            done = suite.cli(None, "ls", env=env, socket_path=path)
            lines = done.stderr.splitlines()
            expect.that(
                done.returncode == 1 and len(lines) == 1 and lines[0].startswith("boltty-cli: "),
                f"{label}: exit {done.returncode}, stderr {done.stderr.strip()!r}",
            )
            time.sleep(0.3)
            expect.equal(f"{label}: bytes the fake server got", fakes[label].received, 0)
            read = opened.is_set()
            if not read:
                # Release the waiting writer by opening the read end ourselves.
                with contextlib.suppress(OSError):
                    os.close(os.open(token, os.O_RDONLY | os.O_NONBLOCK))
            thread.join(2)
            expect.equal(f"{label}: the token was opened", read, False)
    finally:
        for fake in fakes.values():
            fake.close()
    try:
        pwd.getpwnam("boltty-gate")
    except KeyError:
        raise Manual("another user's socket needs the boltty-gate account") from None


def x2b(suite: Suite, expect: Expect) -> None:
    with suite.server_on() as h:
        for name in ("$(touch M)", "%s%n"):
            expect.equal(f"new {name!r}", suite.cli(h, "new", "-d", "-s", name).returncode, 0)
        expect.equal("new with ESC", suite.cli(h, "new", "-d", "-s", "a\x1b[2Jb").returncode, 1)
        log = reader(h, "raw")
        text = "$(touch M)\x1b[2J"
        suite.cli(h, "send", "raw", "--text", text)
        expect.equal("bytes", got(log), text.encode().hex())
        ls = suite.cli(h, "ls")
        expect.that("\x1b" not in ls.stdout + ls.stderr, "ls printed an ESC byte")
        expect.that("$(touch M)" in ls.stdout.splitlines() and "%s%n" in ls.stdout.splitlines(), f"ls {ls.stdout!r}")
        time.sleep(1)
        expect.that(not any(p.name == "M" for p in suite.work.rglob("M")), "a file M was made")
        suite.tokens.append(token_of(h))


def x8(suite: Suite, expect: Expect) -> None:
    with suite.server_on() as h:
        make(h.owner, "alpha")
        for arguments in (["ls"], ["has", "alpha"], ["capture", "alpha"], ["ls", "--json"]):
            suite.cli(h, *arguments)
        tokens = [token_of(h), *suite.tokens]
        leaks = [n for n, text in enumerate(suite.outputs) if any(t in text for t in tokens)]
        expect.equal("outputs holding a token", leaks, [])
        files = [
            str(p)
            for p in h.work.rglob("*")
            if p.is_file() and not p.name.endswith(".owner") and any(t.encode() in p.read_bytes() for t in tokens)
        ]
        expect.equal("files holding the token", files, [])


# ---------------------------------------------------------------- limits


def l1(suite: Suite, expect: Expect) -> None:
    with suite.server_on({"scrollback_lines": 50000}) as h:
        reply = raw_call(h.owner, 3, "session_new", name="big", argv=["bash", "-i"], cwd=str(h.home))
        need(reply.get("ok") is True, f"session_new big: {reply.get('error')}")
        tab = tab_of(h, "big")
        time.sleep(1)
        h.send(tab, f"seq 1 60000; {END_COMMAND}\r")
        need(wait(lambda: END_MARK in h.screen(tab), 90), "seq did not end")
        before = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
        started = time.monotonic()
        done = suite.cli(h, "capture", "big", "--history", "50000", "--json")
        took = time.monotonic() - started
        peak = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
        try:
            parsed = json.loads(done.stdout)
        except ValueError:
            parsed = {}
        expect.equal("history lines", len(parsed.get("history", [])), 50000)
        expect.that(bool(parsed.get("screen")), "no screen lines")
        expect.that(took <= 10, f"capture took {took:.1f} s")
        expect.that(peak <= 200 * 1024 or peak == before, f"peak memory of a child {peak} KiB")


def l2(suite: Suite, expect: Expect) -> None:
    with suite.server_on({"max_terminals": 8}) as h:
        for n in range(8 - len(h.tabs())):
            make(h.owner, f"s{n}")
        expect.equal("past the limit", errline(suite.cli(h, "new", "-d")), (1, ["boltty-cli: " + limit_text(8)]))


# ---------------------------------------------------------------- P2a-2: commands from inside a pane

# A pane's program that keeps one connection to its server open and sends what the gate asks, one request a file:
# DIR/req-N.json in, DIR/rep-N.json out. {"op": "__spawn__", "argv": [...]} starts a program as its own child.
AGENT = r"""
import json, os, socket, subprocess, sys, time
d = sys.argv[1]
def connect():
    s = socket.socket(socket.AF_UNIX); s.connect(os.environ["BOLTTY_SOCKET"]); return s, s.makefile("rb")
s, r = connect()
open(os.path.join(d, "pid.tmp"), "w").write(str(os.getpid())); os.rename(os.path.join(d, "pid.tmp"), os.path.join(d, "pid"))
n = 0
while True:
    n += 1
    request = os.path.join(d, f"req-{n}.json")
    while not os.path.exists(request):
        time.sleep(0.02)
    message = json.load(open(request))
    if message.get("op") == "__exit__":
        break
    if message.get("op") == "__setsid__":
        os.setsid()
        line = '{"ok": true, "result": {}}'
    elif message.get("op") == "__spawn__":
        subprocess.Popen(message["argv"], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        line = '{"ok": true, "result": {}}'
    else:
        message["id"] = str(n)
        if message.pop("__fresh__", False):
            s.close(); s, r = connect()
        try:
            s.sendall((json.dumps(message) + "\n").encode())
            line = r.readline(64 << 20).decode() or '{"closed": true}'
        except OSError as error:
            line = json.dumps({"closed": str(error)})
    temporary = os.path.join(d, f"rep-{n}.tmp")
    open(temporary, "w").write(line)
    os.rename(temporary, os.path.join(d, f"rep-{n}.json"))
"""
NO_ACCESS = "boltty-cli: this pane has no access to that session; run boltty-cli access"
NOT_FOCUSED = "only the focused pane may switch its window"
SELF = "a pane may not type into or close itself"
OUTSIDE = "outside this pane's session"
OFF = 'pane_commands is "off"'
VERBS_ONLY = 'pane_commands is "verbs"'
ACCESS_TEXT = (
    r"(\S+) \(pid (\d+)\) in this pane asks to read and type into the other panes of this session, split it and close "
    r"its panes\. Anything else running in this pane gets the same rights\."
)


class Agent:
    """The gate's side of AGENT: requests written as files, replies read back."""

    def __init__(self, folder: Path) -> None:
        self.folder = folder
        self.n = 0
        self.pid = int(folder.joinpath("pid").read_text())

    def send(self, message: dict[str, Any]) -> int:
        self.n += 1
        staged = self.folder / f"req-{self.n}.tmp"
        staged.write_text(json.dumps(message), encoding="utf-8")
        os.rename(staged, self.folder / f"req-{self.n}.json")
        return self.n

    def result(self, number: int, timeout: float = 15) -> dict[str, Any]:
        reply = self.folder / f"rep-{number}.json"
        need(wait(reply.exists, timeout), f"the pane's program got no answer to request {number} in {timeout} s")
        return json.loads(reply.read_text() or "{}")

    def call(self, message: dict[str, Any], timeout: float = 15) -> dict[str, Any]:
        return self.result(self.send(message), timeout)

    def fresh(self, message: dict[str, Any], timeout: float = 15) -> dict[str, Any]:
        """`message` over a new connection of the same program: the server closes a pane's connection after 30 s
        with no request, and with AI features off after its one answer."""
        return self.call({**message, "__fresh__": True}, timeout)

    def spawn(self, name: str) -> Agent:
        """A second copy of the pane's program, started by this one (so it runs in the same pane)."""
        folder = self.folder.parent / f"agent-{name}"
        folder.mkdir()
        self.call({"op": "__spawn__", "argv": ["python3", str(self.folder.parent / "agent.py"), str(folder)]})
        until(lambda: (folder / "pid").exists(), f"the pane's program {name} starts", 10)
        return Agent(folder)


def asked(owner: Any, tab: str, agent: Agent, number: int, timeout: float = 5) -> dict[str, Any]:
    """The question request `number` of `agent` opened on `tab`; fails with the reply when one came instead."""
    reply = agent.folder / f"rep-{number}.json"
    wait(lambda: next(iter(questions(owner, tab)), None) or reply.exists(), timeout)
    if reply.exists():
        raise Fail(f"answered without a question on {tab}: {reply.read_text()[:300]}")
    if not questions(owner, tab):
        raise Fail(f"no question on {tab} and no reply; open questions: {questions(owner)}")
    return question_of(owner, tab, 0.5)


def agent_script(home: Path) -> Path:
    path = home / "agent.py"
    if not path.exists():
        path.write_text(AGENT, encoding="utf-8")
    return path


def start_agent(owner: Any, tab: str, home: Path, name: str) -> Agent:
    """AGENT typed into the shell of `tab`, so it descends from that pane."""
    folder = home / f"agent-{name}"
    folder.mkdir()
    data = f"python3 {agent_script(home)} {folder}\r".encode()
    owner.call(3, "input", tab_id=tab, data=base64.b64encode(data).decode())
    until(lambda: (folder / "pid").exists(), f"the pane's program {name} starts", 15)
    return Agent(folder)


def in_pane(owner: Any, tab: str, home: Path, cli: Path, arguments: list[str], name: str, block: bool = True):
    """boltty-cli typed into the shell of `tab` (in the background when not `block`); (exit status, stdout, stderr
    lines), or the folder of its files when not `block`."""
    out, err, code = (home / f"cli-{name}.{kind}" for kind in ("out", "err", "code"))
    line = f"{shlex.join([str(cli), *arguments])} > {out} 2> {err}; echo $? > {code}"
    if not block:
        line = f"( {line} ) &"
    owner.call(3, "input", tab_id=tab, data=base64.b64encode((line + "\r").encode()).decode())
    if not block:
        return code
    need(wait(lambda: code.exists() and code.read_text().strip(), 30), f"boltty-cli {arguments} did not end")
    return int(code.read_text()), out.read_text(), err.read_text().splitlines()


def finished(code: Path, timeout: float) -> tuple[int, str] | None:
    """The exit status and stdout of a background in_pane run, once it ends."""
    if not wait(lambda: code.exists() and code.read_text().strip(), timeout):
        return None
    return int(code.read_text()), code.with_suffix(".out").read_text()


def questions(owner: Any, tab: str | None = None) -> list[dict[str, Any]]:
    found = owner.call(3, "look_state").get("questions") or []
    return [q for q in found if tab is None or q.get("tab_id") == tab]


def question_of(owner: Any, tab: str, timeout: float = 5) -> dict[str, Any]:
    return need(wait(lambda: next(iter(questions(owner, tab)), None), timeout), f"no question on {tab}")


def answer(owner: Any, question: dict[str, Any], option: str) -> None:
    owner.call(3, "question_answer", question_id=question["question_id"], option=option)


def shell_session(h: Headless, name: str) -> str:
    reply = raw_call(h.owner, 3, "session_new", name=name, argv=["bash", "-i"], cwd=str(h.home))
    need(reply.get("ok") is True, f"session_new {name}: {reply.get('error')}")
    time.sleep(0.8)
    return str(reply["result"]["tab_id"])


def b64(text: str | bytes) -> str:
    return base64.b64encode(text if isinstance(text, bytes) else text.encode()).decode()


def code_of(reply: dict[str, Any]) -> str:
    return (error_of(reply) or ("ok", ""))[0]


def write_config(path: Path, values: dict[str, Any]) -> None:
    """A Headless server's config (XML) or a window's (JSON), keeping its other keys; the mtime always moves on."""
    if path.suffix == ".json":
        current = json.loads(path.read_text(encoding="utf-8"))
        current.update(values)
        path.write_text(json.dumps(current), encoding="utf-8")
    else:
        boltty_config_xml.write(path, {"post_ai": False, **values})
    os.utime(path, (time.time() + 1, time.time() + 1))


def state_of(owner: Any) -> dict[str, Any]:
    return owner.call(3, "pane_commands_state")


def edit_config(owner: Any, path: Path, value: str) -> None:
    """Writes pane_commands into the config file and waits until the server has read it (the value is in force or
    pending), so what follows is not raced against the server's reading of the file."""
    write_config(path, {"pane_commands": value})
    until(lambda: value in state_of(owner).values(), f"the server reads pane_commands = {value}", 10)


def confirmed(owner: Any, path: Path, value: str) -> None:
    """pane_commands set to `value` in the file and confirmed by the owner; waits until it is in force."""
    edit_config(owner, path, value)
    owner.call(3, "pane_commands_confirm", value=value)
    until(lambda: state_of(owner).get("effective") == value, f"pane_commands {value} in force", 10)


def c5(suite: Suite, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical"}) as win:
        pane = win.pane_of(0)
        front(win)
        time.sleep(1)
        status, out, _ = in_pane(win.owner, pane, win.home, suite.cli_path, ["new", "-s", "x"], "c5")
        expect.that(status == 0 and out.strip().startswith("t"), f"new from the focused pane: {status} {out!r}")
        expect.that(wait(lambda: active_name(win) == "x", 2), f"the window shows {active_name(win)!r}, want x")
        listing = win.owner.call(3, "session_list")["sessions"]
        x = next((s for s in listing if s.get("name") == "x"), {})
        expect.equal("started_from", x.get("started_from"), pane)
        allow = win.owner.call(3, "permission_get", tab_id=x.get("tab_id")).get("allow_agent")
        expect.equal("x's agent access", allow, False)
        status, _, err = in_pane(win.owner, pane, win.home, suite.cli_path, ["capture", "x"], "c5cap")
        expect.equal("capture x from the pane", (status, err), (1, [NO_ACCESS]))


def c6(suite: Suite, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical"}) as win:
        make(win.owner, "beta")
        pane = win.pane_of(0)
        win.open_tab()
        time.sleep(1)
        before = active_name(win)
        for arguments in (["switch", "beta"], ["detach"]):
            status, _, err = in_pane(win.owner, pane, win.home, suite.cli_path, arguments, "c6" + arguments[0])
            expect.equal(" ".join(arguments), (status, err), (1, ["boltty-cli: " + NOT_FOCUSED]))
        expect.equal("the window's tab", active_name(win), before)
        expect.that(not shown(win.line_of("detached-cover", 0)), "a detached-cover shows")


def refused_everything(h: Headless, agent: Agent, other: str, expect: Expect, label: str) -> None:
    """C7's requests from a pane without a grant: each permission_denied."""
    requests = [
        {"v": 4, "op": "session_screen", "tab_id": other},
        {"v": 4, "op": "session_send", "tab_id": other, "data": b64("x")},
        {"v": 4, "op": "session_close", "tab_id": other},
        {"v": 3, "op": "permission_set", "tab_id": other, "allow_agent": True},
        {"v": 4, "op": "post_ai", "enabled": True},
        {"v": 3, "op": "update_server"},
        {"v": 3, "op": "input", "tab_id": other, "data": b64("x")},
        {"v": 3, "op": "workspace_set", "revision": 0, "groups": [], "active": 0},
    ]
    codes = {f"{r['op']}": code_of(agent.call(r)) for r in requests}
    expect.equal(f"{label}: codes", codes, {key: "permission_denied" for key in codes})


def c7(suite: Suite, expect: Expect) -> None:
    with suite.server_on() as h:
        p = shell_session(h, "p")
        log = reader(h, "q")
        q = tab_of(h, "q")
        tabs = h.tabs()
        permission = h.owner.call(3, "permission_get", tab_id=q)
        agent = start_agent(h.owner, p, h.home, "c7")
        refused_everything(h, agent, q, expect, "no grant")
        expect.equal("bytes the reader got", got(log), "")
        expect.equal("tabs", h.tabs(), tabs)
        expect.equal("q's permission", h.owner.call(3, "permission_get", tab_id=q), permission)


def c8(suite: Suite, expect: Expect) -> None:
    with suite.server_on() as h:
        p = shell_session(h, "p")
        # Turning AI features off ends agent connections, so the pane's program connects after it.
        h.owner.call(4, "post_ai", enabled=True)
        agent = start_agent(h.owner, p, h.home, "c8")
        # With AI features off a pane connection gets one answer: each request goes over a new one.
        before = code_of(agent.fresh({"v": 1, "op": "list_tabs"}))
        reply = agent.fresh({"v": 4, "op": "session_new", "name": "aioff", "argv": ["sleep", "100"]})
        expect.that(reply.get("ok") is True, f"session_new with AI features off: {reply}")
        # The XML file is written whole: it keeps AI features off, as the owner set them.
        write_config(h.config_path, {"pane_commands": "off", "post_ai": True})
        until(lambda: state_of(h.owner).get("effective") == "off", "the server reads pane_commands = off", 10)
        reply = agent.fresh({"v": 4, "op": "session_new", "name": "x2", "argv": ["sleep", "100"]})
        expect.equal("under off", error_of(reply), ("permission_denied", OFF))
        expect.equal("v1 list_tabs under off as before", code_of(agent.fresh({"v": 1, "op": "list_tabs"})), before)


def c9(suite: Suite, expect: Expect) -> None:
    # (a) No answer for 60 s: refused.
    with suite.server_on() as h:
        p = shell_session(h, "p")
        started = time.monotonic()
        code = in_pane(h.owner, p, h.home, suite.cli_path, ["access"], "c9a", block=False)
        question = question_of(h.owner, p)
        match = re.fullmatch(ACCESS_TEXT, question.get("text", ""))
        expect.that(match is not None, f"the question: {question.get('text')!r}")
        if match:
            comm = Path(f"/proc/{match.group(2)}/comm")
            expect.equal("the asking program", comm.read_text().strip() if comm.exists() else None, match.group(1))
        done = finished(code, 75)
        took = time.monotonic() - started
        expect.equal("no answer", done and (done[0], done[1].strip()), (1, "refused"))
        expect.that(58 <= took <= 70, f"refused after {took:.0f} s, want 60")
    # (b) Answers from the pane's side are refused; (c) the owner's allow grants.
    with suite.server_on() as h:
        p = shell_session(h, "p")
        other = shell_session(h, "other")
        code = in_pane(h.owner, p, h.home, suite.cli_path, ["access"], "c9b", block=False)
        question = question_of(h.owner, p)
        intruder = start_agent(h.owner, other, h.home, "c9other")
        reply = intruder.call(
            {"v": 3, "op": "question_answer", "question_id": question["question_id"], "option": "allow"}
        )
        expect.equal("answered from another pane", code_of(reply), "permission_denied")
        helper = h.home / "answer.py"
        helper.write_text(
            "import json,os,socket,sys\ns=socket.socket(socket.AF_UNIX); s.connect(os.environ['BOLTTY_SOCKET'])\n"
            "s.sendall((json.dumps({'v':3,'id':'1','op':'question_answer','question_id':int(sys.argv[1]),"
            "'option':'allow'})+'\\n').encode())\nopen(sys.argv[2],'w').write(s.makefile('rb').readline().decode())\n",
            encoding="utf-8",
        )
        detached_out = h.home / "detached-answer.json"
        line = f"setsid -f python3 {helper} {question['question_id']} {detached_out}\r"
        h.owner.call(3, "input", tab_id=p, data=b64(line))
        until(lambda: detached_out.exists() and detached_out.read_text(), "the detached answer", 10)
        expect.equal("answered by a setsid helper", code_of(json.loads(detached_out.read_text())), "permission_denied")
        expect.that(bool(questions(h.owner, p)), "the question closed without the owner")
        expect.equal("granted before the owner answered", h.owner.call(3, "session_access_list")["panes"], [])
        answer(h.owner, question, "allow")
        done = finished(code, 10)
        expect.equal("the owner's allow", done and (done[0], done[1].strip()), (0, "granted"))


def split_pane(win: Any, index: int = 0) -> str:
    """Splits the active tab with the window's key; the new pane's id."""
    before = set(win.panes())
    front(win)
    win.key("ctrl+shift+d")
    need(wait(lambda: len(set(win.panes()) - before) == 1, 5), "the split did not open")
    return (set(win.panes()) - before).pop()


def granted_window(suite: Suite, win: Any) -> tuple[str, str, Agent]:
    """In `win`: P (the first pane) and its sibling S in one tab; P holds a grant; an agent runs in P."""
    p = win.pane_of(0)
    s = split_pane(win)
    time.sleep(1)
    code = in_pane(win.owner, p, win.home, suite.cli_path, ["access"], "grant", block=False)
    answer(win.owner, question_of(win.owner, p), "allow")
    need(finished(code, 10) is not None, "access did not end after the allow")
    agent = start_agent(win.owner, p, win.home, "grant")
    return p, s, agent


def regrant(win: Any, agent: Agent, p: str) -> None:
    number = agent.send({"v": 4, "op": "session_access"})
    answer(win.owner, asked(win.owner, p, agent, number), "allow")
    reply = agent.result(number)
    need((reply.get("result") or {}).get("granted") is True, f"no grant again: {reply}")


def c10(suite: Suite, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical"}) as win:
        _p, s, agent = granted_window(suite, win)
        screen = agent.call({"v": 4, "op": "session_screen", "tab_id": s})
        expect.that(screen.get("ok") is True and "lines" in (screen.get("result") or {}), f"screen: {screen}")
        mark = win.home / "c10.txt"
        reply = agent.call({"v": 4, "op": "session_send", "tab_id": s, "data": b64(f"printf c10 > {mark}\r")})
        expect.that(reply.get("ok") is True and wait(mark.exists, 5), f"send: {reply}")
        right = agent.call({"v": 4, "op": "session_split", "tab_id": s, "direction": "right"})
        down = agent.call({"v": 4, "op": "session_split", "tab_id": s, "direction": "down"})
        new = [(r.get("result") or {}).get("tab_id") for r in (right, down)]
        expect.that(all(new) and wait(lambda: all(n in win.panes() for n in new), 5), f"splits: {right} {down}")
        closed = agent.call({"v": 4, "op": "session_close", "tab_id": new[1]})
        expect.that(closed.get("ok") is True and wait(lambda: new[1] not in win.panes(), 5), f"close: {closed}")
        big = agent.call({"v": 4, "op": "session_send", "tab_id": s, "data": b64(b"x" * (64 * 1024 + 1))})
        expect.equal("X6b: 64 KiB + 1", error_of(big), ("resource_limit", "input exceeds 64 KiB"))


def c11(suite: Suite, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical"}) as win:
        p, s, agent = granted_window(suite, win)
        for op in ("session_send", "session_close"):
            reply = agent.call(
                {"v": 4, "op": op, "tab_id": p, "data": b64("x")}
                if op == "session_send"
                else {"v": 4, "op": op, "tab_id": p}
            )
            expect.equal(f"{op} on itself", error_of(reply), ("permission_denied", SELF))
        _, outside = win.open_tab()
        reply = agent.call({"v": 4, "op": "session_send", "tab_id": outside, "data": b64("x")})
        expect.equal("outside the session", error_of(reply), ("permission_denied", OUTSIDE))
        for request in (
            {"v": 3, "op": "permission_set", "tab_id": s, "allow_agent": True},
            {"v": 4, "op": "post_ai", "enabled": True},
            {"v": 3, "op": "update_server"},
        ):
            expect.equal(f"{request['op']} with a grant", code_of(agent.call(request)), "permission_denied")
        expect.that(p in win.panes(), "P was closed")


def c12(suite: Suite, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical"}) as win:
        p, s, agent = granted_window(suite, win)
        detached = win.home / "agent-detached"
        detached.mkdir()
        agent.call({"op": "__spawn__", "argv": ["setsid", "-f", "python3", str(agent_script(win.home)), str(detached)]})
        until(lambda: (detached / "pid").exists(), "the detached copy starts", 10)
        copy = Agent(detached)
        for request in (
            {"v": 4, "op": "session_screen", "tab_id": s},
            {"v": 4, "op": "session_switch", "name": "x"},
            {"v": 4, "op": "session_detach_own"},
            {"v": 4, "op": "session_rename_own", "name": "stolen"},
        ):
            expect.that(copy.call(request).get("ok") is not True, f"the detached copy got {request['op']}")
        number = copy.send({"v": 4, "op": "session_access"})
        time.sleep(1)
        expect.equal("a question for the detached copy", questions(win.owner), [])
        expect.that(copy.result(number, 5).get("ok") is not True, "the detached copy got access")
        # A program that connected from inside P and then left it as the setsid copy did (its own session, its parent
        # ended so it was reparented): its open connection no longer speaks for P. It held P's grant while inside.
        kept = agent.spawn("c12-left")
        need(
            kept.call({"v": 4, "op": "session_screen", "tab_id": s}).get("ok") is True, "the copy inside P has no grant"
        )
        kept.call({"op": "__setsid__"})
        agent.send({"op": "__exit__"})
        until(
            lambda: (
                not Path(f"/proc/{agent.pid}").exists() or "zombie" in Path(f"/proc/{agent.pid}/status").read_text()
            ),
            "P's program ends",
            10,
        )
        for request in (
            {"v": 4, "op": "session_screen", "tab_id": s},
            {"v": 4, "op": "session_rename_own", "name": "stolen2"},
        ):
            expect.that(kept.call(request).get("ok") is not True, f"a program that left P got {request['op']}")
        _, outside = win.open_tab()
        line = f"BOLTTY_TAB={p} python3 {agent_script(win.home)} {win.home / 'agent-named'}\r"
        (win.home / "agent-named").mkdir()
        win.owner.call(3, "input", tab_id=outside, data=b64(line))
        until(lambda: (win.home / "agent-named" / "pid").exists(), "the other pane's program starts", 10)
        named = Agent(win.home / "agent-named")
        for request in (
            {"v": 4, "op": "session_screen", "tab_id": s, "pane": p},
            {"v": 4, "op": "session_send", "tab_id": s, "data": b64("x"), "pane": p},
        ):
            expect.that(named.call(request).get("ok") is not True, f"a pane naming P got {request['op']}")


def move_out(win: Any, pane: str) -> None:
    """Moves `pane` into a tab of its own with the owner's workspace_set (the layout is a tree of Leaf and Split)."""
    workspace = win.owner.call(3, "workspace_get")

    def without(node: dict) -> dict | None:
        if "Leaf" in node:
            return None if node["Leaf"] == pane else node
        split = node["Split"]
        first, second = without(split["first"]), without(split["second"])
        if first is None or second is None:
            return first or second
        return {"Split": {**split, "first": first, "second": second}}

    def first_leaf(node: dict) -> str:
        return node["Leaf"] if "Leaf" in node else first_leaf(node["Split"]["first"])

    groups = []
    for group in workspace["groups"]:
        layout = without(group["layout"])
        if layout is not None:
            focus = group.get("focus")
            kept = {"layout": layout, "focus": first_leaf(layout) if focus == pane else focus}
            if group.get("name"):
                kept["name"] = group["name"]
            groups.append(kept)
    groups.append({"layout": {"Leaf": pane}, "focus": pane})
    win.owner.call(3, "workspace_set", revision=workspace["revision"], groups=groups, active=workspace.get("active", 0))


def c13(suite: Suite, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical"}) as win:
        p, s, agent = granted_window(suite, win)
        screen = {"v": 4, "op": "session_screen", "tab_id": s}
        config = Path(win.config_path)

        def cut_by(label: str, trigger: Callable[[], None], restore: Callable[[], None]) -> None:
            need(agent.call(screen).get("ok") is True, f"{label}: no grant before")
            trigger()
            time.sleep(0.5)
            expect.that(agent.call(screen).get("ok") is not True, f"{label}: the open connection kept the grant")
            restore()
            regrant(win, agent, p)

        cut_by("access_end", lambda: win.owner.call(3, "session_access_end", tab_id=p), lambda: None)
        cut_by("revoke", lambda: win.owner.call(4, "revoke_all"), lambda: win.owner.call(4, "resume_agents"))
        for value in ("verbs", "off"):
            cut_by(
                f"pane_commands {value}",
                lambda value=value: edit_config(win.owner, config, value),
                lambda: confirmed(win.owner, config, "verbs_and_ask"),
            )
        move_out(win, s)
        time.sleep(0.5)
        expect.that(agent.call(screen).get("ok") is not True, "a pane moved out of the session is still reachable")
        # P still holds its grant (only S left the session); now P itself leaves it.
        move_out(win, p)
        time.sleep(0.5)
        expect.equal("P moved to another tab", win.owner.call(3, "session_access_list")["panes"], [])
        regrant(win, agent, p)
        win.owner.call(1, "close_tab", tab_id=p)
        time.sleep(0.5)
        expect.equal("P closed", win.owner.call(3, "session_access_list")["panes"], [])


def s5(suite: Suite, expect: Expect) -> None:
    with suite.server_on({"pane_commands": "verbs"}) as h:
        p = shell_session(h, "p")
        agent = start_agent(h.owner, p, h.home, "s5")
        reply = agent.call({"v": 4, "op": "session_new", "name": "v1", "argv": ["sleep", "100"]})
        expect.that(reply.get("ok") is True, f"session_new under verbs: {reply}")
        reply = agent.call({"v": 4, "op": "session_access"}, timeout=5)
        expect.equal("access under verbs", (error_of(reply) or ("ok", ""))[1], VERBS_ONLY)
        expect.equal("questions", questions(h.owner), [])


def s6(suite: Suite, expect: Expect) -> None:
    with suite.server_on({"pane_commands": "ask_every_time"}) as h:
        p = shell_session(h, "p")
        agent = start_agent(h.owner, p, h.home, "s6")
        # The pane's program serves one request at a time: the second program starts before any request waits.
        second = agent.spawn("s6b")
        listing = {"v": 4, "op": "session_list"}
        number = agent.send(listing)
        question = asked(h.owner, p, agent, number)
        expect.equal(
            "the list question",
            question.get("text"),
            f"python3 (pid {agent.pid}) in this pane asks to list the sessions.",
        )
        answer(h.owner, question, "allow")
        expect.that(agent.result(number).get("ok") is True, "allowed list refused")
        number = agent.send(listing)
        question = asked(h.owner, p, agent, number)
        expect.equal(
            "a second question in the pane",
            error_of(second.call(listing)),
            ("resource_limit", "a question is already open in this pane"),
        )
        answer(h.owner, question, "deny")
        expect.that(agent.result(number).get("ok") is not True, "a denied list answered")
        expect.equal(
            "asked again at once",
            error_of(agent.call(listing, timeout=5)),
            ("resource_limit", "asked too recently; try again in a minute"),
        )
        reply = agent.call({"v": 4, "op": "session_switch", "name": "p"}, timeout=5)
        expect.equal("switch with no focus", error_of(reply), ("permission_denied", NOT_FOCUSED))
        time.sleep(61)
        started = time.monotonic()
        # A pane connection idle for 30 s is closed: after the minute's wait the request goes over a new one.
        number = agent.send({**listing, "__fresh__": True})
        asked(h.owner, p, agent, number)
        reply = agent.result(number, timeout=75)
        took = time.monotonic() - started
        expect.that(reply.get("ok") is not True and 58 <= took <= 70, f"no answer: {reply} after {took:.0f} s")


def s7(suite: Suite, expect: Expect) -> None:
    with suite.server_on({"pane_commands": "off"}) as h:
        p = shell_session(h, "p")
        agent = start_agent(h.owner, p, h.home, "s7")
        requests = [
            {"v": 4, "op": "session_list"},
            {"v": 4, "op": "session_rename_own", "name": "r"},
            {"v": 4, "op": "session_new", "name": "n", "argv": ["sleep", "100"]},
            {"v": 4, "op": "session_switch", "name": "p"},
            {"v": 4, "op": "session_detach_own"},
            {"v": 4, "op": "session_access"},
        ]
        found = {r["op"]: error_of(agent.call(r, timeout=5)) for r in requests}
        expect.equal("under off", found, {r["op"]: ("permission_denied", OFF) for r in requests})
        expect.equal("questions", questions(h.owner), [])
        expect.that(agent.call({"v": 1, "op": "list_tabs"}).get("ok") is True, "the agent API changed under off")


def s8(suite: Suite, expect: Expect) -> None:
    for value in ("verbs_and_ask", "verbs", "ask_every_time", "off"):
        with suite.server_on({"pane_commands": value}) as h:
            p = shell_session(h, "p")
            reader(h, "q")
            agent = start_agent(h.owner, p, h.home, "s8")
            refused_everything(h, agent, tab_of(h, "q"), expect, value)
    text = 'pane_commands must be "verbs_and_ask", "verbs", "ask_every_time" or "off"'
    for bad in ("owner", "trusted", "all"):
        with suite.window({"pane_commands": bad}, prompt=False) as win:
            wait(lambda win=win: text in config_said(win), 5)
            expect.that(text in config_said(win), f"{bad}: shown {config_said(win)[-200:]!r}")
            expect.equal(f"{bad}: in force", state_of(win.owner).get("effective"), "verbs_and_ask")


def in_force(effective: str, pending: str | None) -> dict[str, Any]:
    """What pane_commands_state answers; attach_forward_clipboard, which waits for a yes in the same way, is off and
    stays off in these checks."""
    return {
        "effective": effective,
        "pending": pending,
        "forward_clipboard": False,
        "forward_clipboard_pending": False,
    }


def s9(suite: Suite, expect: Expect) -> None:
    with suite.server_on({"pane_commands": "off"}) as h:
        p = shell_session(h, "p")
        agent = start_agent(h.owner, p, h.home, "s9")
        detached = h.home / "agent-s9d"
        detached.mkdir()
        agent.call({"op": "__spawn__", "argv": ["setsid", "-f", "python3", str(agent_script(h.home)), str(detached)]})
        until(lambda: (detached / "pid").exists(), "the detached helper", 10)
        helper = Agent(detached)
        new = {"v": 4, "op": "session_new", "name": "n", "argv": ["sleep", "100"]}
        for value in ("verbs_and_ask", "verbs", "ask_every_time"):
            edit_config(h.owner, h.config_path, value)
            expect.equal(f"edit to {value}", state_of(h.owner), in_force("off", value))
            expect.equal(f"{value}: the pane", error_of(agent.call(new)), ("permission_denied", OFF))
            for label, who in (("pane", agent), ("setsid helper", helper)):
                reply = who.call({"v": 3, "op": "pane_commands_confirm", "value": value})
                expect.equal(f"{value}: confirm by the {label}", code_of(reply), "permission_denied")
            h.owner.call(3, "pane_commands_confirm", value=value)
            expect.equal(f"{value}: confirmed", state_of(h.owner), in_force(value, None))
            edit_config(h.owner, h.config_path, "off")
            expect.equal(f"{value} to off", state_of(h.owner), in_force("off", None))
        for tighter in ("verbs", "ask_every_time"):
            confirmed(h.owner, h.config_path, "verbs_and_ask")
            edit_config(h.owner, h.config_path, tighter)
            expect.equal(f"verbs_and_ask to {tighter}", state_of(h.owner), in_force(tighter, None))
        for first, then in (("verbs", "ask_every_time"), ("ask_every_time", "verbs")):
            confirmed(h.owner, h.config_path, first)
            edit_config(h.owner, h.config_path, then)
            expect.equal(f"{first} to {then}", state_of(h.owner), in_force(first, then))
    with suite.server_on({"pane_commands": "verbs"}) as h:
        expect.equal("a server started with verbs", state_of(h.owner), in_force("verbs", None))


def s10(suite: Suite, expect: Expect) -> None:
    for value in ("verbs", "off"):
        with suite.window({"tab_style": "vertical"}) as win:
            _p, s, agent = granted_window(suite, win)
            screen = {"v": 4, "op": "session_screen", "tab_id": s}
            need(agent.call(screen).get("ok") is True, "no grant before")
            edit_config(win.owner, Path(win.config_path), value)
            expect.that(agent.call(screen).get("ok") is not True, f"{value}: the grant outlived the setting")
            expect.equal(f"{value}: grants", win.owner.call(3, "session_access_list")["panes"], [])


def x6(suite: Suite, expect: Expect) -> None:
    with suite.server_on() as h:
        p = shell_session(h, "p")
        agent = start_agent(h.owner, p, h.home, "x6")
        results = []
        first = None
        for n in range(100):
            reply = agent.call({"v": 4, "op": "session_new", "name": f"x6-{n}", "argv": ["sleep", "300"]})
            if reply.get("ok") is True and first is None:
                first = time.monotonic()
            results.append(error_of(reply))
        accepted = results.count(None)
        refused = [r for r in results if r is not None]
        expect.equal("accepted in the first minute", accepted, 8)
        expect.equal("refusals", set(refused), {("resource_limit", "panes may start 8 sessions a minute")})
        need(first is not None, "no session was made")
        time.sleep(max(0.0, first + 60.5 - time.monotonic()))
        reply = agent.fresh({"v": 4, "op": "session_new", "name": "x6-late", "argv": ["sleep", "300"]})
        expect.that(reply.get("ok") is True, f"60 s after the first: {reply}")
    with suite.server_on({"max_terminals": 16}) as h:
        p = shell_session(h, "p")
        for n in range(8 - len(h.tabs())):
            make(h.owner, f"o{n}")
        agent = start_agent(h.owner, p, h.home, "x6r")
        reply = agent.call({"v": 4, "op": "session_new", "name": "late", "argv": ["sleep", "300"]})
        expect.equal(
            "the reserved slots", error_of(reply), ("resource_limit", "the last 8 terminals are kept for the owner")
        )


# ---------------------------------------------------------------- P2a-3: the window's part


def labels_anywhere(win: Any) -> set[str]:
    """Every control label drawn now, on any of the window's screens."""
    return {
        str(c.get("label"))
        for screen in ("popover", "settings", "main-window", "menu", "model-menu")
        for c in (win.screen(screen) or {}).get("controls", [])
    }


def click_label(win: Any, label: str) -> bool:
    # A Settings row's menu is recorded as the screen "model-menu".
    for screen in ("model-menu", "popover", "menu", "settings", "main-window"):
        found = next(iter(win.buttons(screen=screen, label=label)), None)
        if found:
            win.click_control(found)
            time.sleep(0.6)
            return True
    return False


def show_pane(win: Any, pane: str) -> None:
    """Makes `win` show the session that holds `pane`, clicking its side tab when the window shows another one."""
    sessions = win.owner.call(3, "session_list")["sessions"]
    name = next((str(s.get("name")) for s in sessions if f'"{pane}"' in json.dumps(s)), None)
    need(name is not None, f"no session holds {pane}")
    if active_name(win) != name:
        click_row(win, name)
        need(wait(lambda: active_name(win) == name, 3), f"the window did not show {name}")


def card(win: Any) -> dict[str, Any] | None:
    return win.line_of("pane-question", 0)


def w1(suite: Suite, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical", "pane_commands": "ask_every_time"}) as win:
        p = win.pane_of(0)
        win.owner.call(3, "tab_rename", tab_id=p, name="work")
        make(win.owner, "beta")
        front(win)
        agent = start_agent(win.owner, p, win.home, "w1")
        process = f"python3 (process {agent.pid})"
        cases = [
            ({"v": 4, "op": "session_list"}, f"{process} wants your session names", "Allow once"),
            (
                {"v": 4, "op": "session_rename_own", "name": "work2"},
                f"{process} wants to rename this tab to \u201cwork2\u201d",
                "Allow once",
            ),
            (
                {"v": 4, "op": "session_new", "name": "n1", "argv": ["sleep", "300"]},
                f"{process} wants to create the session \u201cn1\u201d",
                "Allow once",
            ),
            (
                {"v": 4, "op": "session_switch", "name": "n1"},
                f"{process} wants to move this window to \u201cn1\u201d",
                "Allow once",
            ),
            ({"v": 4, "op": "session_access"}, f"{process} wants to control the session \u201cwork2\u201d", "Allow"),
            ({"v": 4, "op": "session_detach_own"}, f"{process} wants to detach this window", "Allow once"),
        ]
        for request, title, allow in cases:
            # A card is drawn under its pane, so P's tab is shown again after the allowed switch moved the window.
            show_pane(win, p)
            front(win)
            number = agent.send(request)
            # The card of the question before may still be drawn for a moment: wait for this question's card.
            wait(lambda title=title: (card(win) or {}).get("title") == title, 5)
            line = card(win)
            expect.equal(f"{request['op']}: title", (line or {}).get("title"), title)
            labels = sorted(str(c.get("label")) for c in win.buttons(group="pane-question"))
            expect.equal(f"{request['op']}: buttons", labels, sorted(["Don't allow", allow]))
            question = asked(win.owner, p, agent, number)
            answer(win.owner, question, "allow")
            expect.that(agent.result(number).get("ok") is True, f"{request['op']}: refused after allow")
            wait(lambda: not card(win), 3)
        win.owner.call(4, "post_ai", enabled=True)
        show_pane(win, p)
        # AI features off ended the program's connection: the request goes over a new one.
        number = agent.send({"v": 4, "op": "session_list", "__fresh__": True})
        expect.that(wait(lambda: card(win), 5) is not None, "no card with AI features off")
        answer(win.owner, asked(win.owner, p, agent, number), "allow")
        agent.result(number)


def w2_w3(suite: Suite, expect: Expect, part: str) -> None:
    with suite.window({"tab_style": "vertical", "pane_commands": "ask_every_time"}) as win:
        p = win.pane_of(0)
        front(win)
        code = in_pane(win.owner, p, win.home, suite.cli_path, ["ls"], "w2", block=False)
        question = question_of(win.owner, p)
        need(wait(lambda: card(win), 5), "no card")
        if part == "W3":
            heads = []
            for _ in range(3):
                found = re.fullmatch(r"No answer means no: (\d+) s", str((card(win) or {}).get("head")))
                heads.append(int(found.group(1)) if found else None)
                time.sleep(1.2)
            expect.that(
                None not in heads
                and 55 <= heads[0] <= 60
                and heads[0] > heads[1] > heads[2]
                and heads[0] - heads[2] <= 4,
                f"countdown {heads}",
            )
            answer(win.owner, question, "allow")
            return
        win.type("echo typedw2")
        win.key("Return")
        expect.that(
            wait(lambda: any("typedw2" in r for r in snapshot_rows_of(win, p)), 5), "a typed key did not reach the pane"
        )
        expect.that(bool(questions(win.owner, p)), "typing answered the question")
        win.key("ctrl+shift+F6")
        time.sleep(0.5)
        deny = next(iter(win.buttons(group="pane-question", label="Don't allow")), {})
        expect.that(deny and win.screen("main-window").get("focus") == deny.get("id"), "Don't allow has no keyboard")
        win.key("Return")
        done = finished(code, 5)
        expect.equal("Enter on the card", done and done[0], 1)
        time.sleep(61)
        code = in_pane(win.owner, p, win.home, suite.cli_path, ["ls"], "w2b", block=False)
        question = question_of(win.owner, p)
        need(wait(lambda: card(win), 5), "no card the second time")
        win.key("ctrl+shift+F6")
        time.sleep(0.3)
        win.key("Escape")
        time.sleep(0.3)
        win.type("echo backw2")
        win.key("Return")
        expect.that(wait(lambda: any("backw2" in r for r in snapshot_rows_of(win, p)), 5), "Esc kept the keyboard")
        expect.that(bool(questions(win.owner, p)), "Esc answered the question")
        answer(win.owner, question, "allow")
        finished(code, 5)


def snapshot_rows_of(win: Any, tab: str) -> list[str]:
    return [str(line) for line in win.owner.call(4, "screen", tab_id=tab).get("lines", [])]


def w2(suite: Suite, expect: Expect) -> None:
    w2_w3(suite, expect, "W2")


def w3(suite: Suite, expect: Expect) -> None:
    w2_w3(suite, expect, "W3")


def w4(suite: Suite, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical"}) as win:
        p, s, agent = granted_window(suite, win)
        grant = wait(lambda: win.line_of("pane-grant", 0), 3)
        expect.that(
            bool(grant) and grant.get("pane") == p and grant.get("text") == "Controls this session", f"mark {grant}"
        )
        row = next((r for r in win.rows_by_tab().values() if p in json.dumps(r)), None) or next(
            iter(win.rows_by_tab().values()), {}
        )
        expect.equal("the side tab's grant", row.get("grant"), True)
        back = next(iter(win.buttons(group="pane-grant", label="Take back")), None)
        need(back, "no Take back")
        win.click_control(back)
        expect.that(wait(lambda: win.owner.call(3, "session_access_list")["panes"] == [], 3), "Take back kept it")
        expect.that(
            agent.call({"v": 4, "op": "session_screen", "tab_id": s}).get("ok") is not True, "grant still works"
        )
        expect.that(wait(lambda: not win.line_of("pane-grant", 0), 3), "the mark stays")


def w5(suite: Suite, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical"}) as win:
        p = win.pane_of(0)
        win.owner.call(3, "tab_rename", tab_id=p, name="Find wrap")
        front(win)
        time.sleep(1)
        status, out, _ = in_pane(win.owner, p, win.home, suite.cli_path, ["new", "-s", "bench"], "w5")
        need(status == 0, f"new from the pane: {status} {out!r}")
        line = wait(lambda: win.line_of("started-from", 0), 3)
        expect.equal("the line", (line or {}).get("text"), "Started from a command in Find wrap. Agent access is off.")
        row = next((r for r in win.rows_by_tab().values() if r.get("text") == "bench"), {})
        expect.equal("the side tab's marks", row.get("marks"), ["from Find wrap"])
        expect.equal("started_from", row.get("started_from"), p)
        win.owner.call(1, "close_tab", tab_id=p)
        time.sleep(1)
        line = win.line_of("started-from", 0)
        expect.that(
            bool(line) and str(line.get("text", "")).startswith("Started from a command in "),
            f"after its pane closed: {line}",
        )


def w6(suite: Suite, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical", "pane_commands": "off"}) as win:
        config = Path(win.config_path)
        expect.equal("buttons with nothing pending", win.buttons(group="pane-commands-loosen"), [])
        write_config(config, {"pane_commands": "verbs_and_ask"})
        text = (
            "The settings file asks to let commands in panes do more: Commands typed in a pane, from \u201cNothing\u201d "
            "to \u201cBasic actions; ask for more\u201d. It stays \u201cNothing\u201d until you answer."
        )
        line = wait(lambda: win.line_of("pane-commands-loosen", 0), 5)
        expect.equal("the line", (line or {}).get("text"), text)
        labels = [str(c.get("label")) for c in win.buttons(group="pane-commands-loosen")]
        expect.equal("buttons", labels, ["Keep \u201cNothing\u201d", "Allow"])
        win.click_control(win.buttons(group="pane-commands-loosen", label="Keep \u201cNothing\u201d")[0])
        expect.that(wait(lambda: win.config_values().get("pane_commands") == "off", 3), "Keep did not write off back")
        expect.equal("after Keep", state_of(win.owner), in_force("off", None))
        write_config(config, {"pane_commands": "verbs_and_ask"})
        need(wait(lambda: win.buttons(group="pane-commands-loosen", label="Allow"), 5), "no Allow the second time")
        win.click_control(win.buttons(group="pane-commands-loosen", label="Allow")[0])
        expect.that(
            wait(lambda: state_of(win.owner) == in_force("verbs_and_ask", None), 3),
            f"after Allow {state_of(win.owner)}",
        )


def w7(suite: Suite, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical", "pane_commands": "off"}) as win:
        win.open_settings("Sessions")
        row = need(win.settings_row("pane_commands"), "no pane_commands row")
        control = need(
            next((c for c in row[1] if c.get("label") != "Reset to default"), None), "the row has no control"
        )
        title = win.landmark_lines("settings-row-title").get(row[0].get("index"), {})
        expect.equal("the row's title", title.get("text"), "Commands typed in a pane")
        win.click_control(control)
        wanted = ["Basic actions; ask for more", "Basic actions only", "Ask every time", "Nothing"]
        wait(lambda: all(label in labels_anywhere(win) for label in wanted), 3)
        offered = labels_anywhere(win)
        expect.that(all(label in offered for label in wanted), f"menu labels missing: {set(wanted) - offered}")
        need(click_label(win, "Basic actions; ask for more"), "no menu item to click")
        expect.that(
            wait(lambda: win.config_values().get("pane_commands") == "verbs_and_ask", 3), "the row did not write it"
        )
        expect.equal("applied at once", state_of(win.owner), in_force("verbs_and_ask", None))
        write_config(Path(win.config_path), {"pane_commands": "off"})
        time.sleep(1)
        write_config(Path(win.config_path), {"pane_commands": "ask_every_time"})
        time.sleep(1)
        win.open_settings("Sessions")
        waiting = need(win.settings_row("pane_commands"), "no pane_commands row the second time")[0]
        lines = [waiting, *win.landmark_lines("settings-row-description").values()]
        rows = json.dumps(lines, ensure_ascii=False)
        expect.that(
            "The settings file says \u201cAsk every time\u201d. \u201cNothing\u201d stays until you answer." in rows,
            "the row does not show the waiting value",
        )


# ---------------------------------------------------------------- the runner

CHECKS: dict[str, tuple[str, Callable[[Suite, Expect], None]]] = {
    "C0": ("socket-anywhere", c0),
    "C1": ("new-has-capture", c1),
    "C1b": ("ls", c1b),
    "C1c": ("rename-kill", c1c),
    "C1d": ("detach", c1d),
    "C2": ("send-keys", c2),
    "C3": ("wait-exit", c3),
    "C3b": ("wait-input", c3b),
    "C4": ("no-server", c4),
    "C14": ("attach-later", c14),
    "C15": ("no-display", c15),
    "B1": ("exact-lookup", b1),
    "B2": ("dash-names", b2),
    "B3": ("bad-use", b3),
    "B4": ("never-detach", b4),
    "B5": ("nothing-runs", b5),
    "X2": ("fake-server", x2),
    "X2b": ("names-are-data", x2b),
    "X8": ("token-nowhere", x8),
    "L1": ("big-capture", l1),
    "L2": ("terminal-limit", l2),
    "C5": ("pane-new-switches", c5),
    "C6": ("focus-needed", c6),
    "C7": ("no-grant-no-reach", c7),
    "C8": ("ai-off-and-off", c8),
    "C9": ("access-question", c9),
    "C10": ("grant-reaches-siblings", c10),
    "C11": ("grant-limits", c11),
    "C12": ("proof-by-processes", c12),
    "C13": ("grant-ends", c13),
    "S5": ("verbs-only", s5),
    "S6": ("ask-every-time", s6),
    "S7": ("off", s7),
    "S8": ("every-value", s8),
    "S9": ("loosen-waits", s9),
    "S10": ("grant-ends-with-setting", s10),
    "X6": ("pane-new-flood", x6),
    "W1": ("question-cards", w1),
    "W2": ("card-keys", w2),
    "W3": ("countdown", w3),
    "W4": ("grant-mark", w4),
    "W5": ("started-from", w5),
    "W6": ("loosen-line", w6),
    "W7": ("settings-row", w7),
}
# Each planted fault (BOLTTY_CONTROL_FAULT) and the checks it must fail; every other check passes under it.
FAULTS: dict[str, list[str]] = {
    "cli-prefix-lookup": ["B1"],
    "cli-has-starts-server": ["C4"],
    "cli-token-before-check": ["X2"],
    "cli-keys-wrong": ["C2"],
    "cli-wait-no-repeat": ["C3"],
    "no-focus-check": ["C6"],
    "grant-own-input": ["C11"],
    "pane-detached-gets-verbs": ["C12"],
    "grant-survives-revoke": ["C13"],
    "loose-from-file": ["S9"],
    "pane-unbounded-new": ["X6"],
    "verbs-blocked-ai-off": ["C8"],
    "card-takes-keys": ["W2"],
    "keep-not-written": ["W6"],
    "settings-no-confirm": ["W7"],
    "view-change-unseen": ["C1d", "W1"],
    "question-keeps-keyboard": ["W2"],
}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--app", required=True, help="the window program")
    parser.add_argument("--server", required=True, help="the boltty-server program")
    parser.add_argument("--cli", required=True, help="the boltty-cli program")
    parser.add_argument("--fault", choices=FAULTS)
    parser.add_argument("--only", help="comma-separated check numbers")
    parser.add_argument("--keep", action="store_true")
    parser.add_argument("--manual-ok", action="store_true", help="a MANUAL line does not fail the run")
    arguments = parser.parse_args()
    wanted = arguments.only.split(",") if arguments.only else list(CHECKS)
    if unknown := [number for number in wanted if number not in CHECKS]:
        parser.error(f"unknown checks: {unknown}")
    take_lock(Path(__file__).resolve(), sys.argv[1:])
    paths = {name: Path(getattr(arguments, name)).resolve() for name in ("app", "server", "cli")}
    for name, path in paths.items():
        if not path.is_file():
            print(f"{GATE}: FAIL no {name} binary at {path}")
            return 1
    if arguments.fault:
        # boltty-cli reads the fault from its own environment, which is the server's in most checks.
        os.environ["BOLTTY_CONTROL_FAULT"] = arguments.fault
    suite = Suite(paths["app"], paths["server"], paths["cli"], arguments.fault, arguments.keep, "pa")
    for number in wanted:
        name, check = CHECKS[number]
        suite.run(number, name, check)
        # setsid helpers and detached agents leave their panes' process groups: end them before the next check.
        end_processes_under([suite.work])
    code = suite.finish(GATE)
    if suite.manual and not arguments.manual_ok and code == 0:
        print(f"{GATE}: FAIL MANUAL {' '.join(suite.manual)}")
        return 1
    return code


if __name__ == "__main__":
    sys.exit(main())
