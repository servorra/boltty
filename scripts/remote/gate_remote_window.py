#!/usr/bin/env python3
"""Remote window gate: the window Boltty opens for a host reached over the system ssh (designs/gates-remote-window.md).

Usage: gate_remote_window.py --app BOLTTY [--server PATH] [--cli PATH] [--fault NAME] [--only W1,W4] [--keep]

The host is a private sshd from gate_ssh_transport.py's Rig (127.0.0.1, a free port, ForceCommand into the run's own
folders), with these hosts in the client's ssh config, which is also the window's ~/.ssh/config so the picker lists
it: `gate`, `gate-empty` (the remote PATH holds no boltty-server), `gate-locked` (a key with a passphrase, no agent),
`gate-newer` and `gate-older` (servers of their own whose hello BOLTTY_GATE_HELLO changes, control-faults builds),
`gate-slow` (the remote side waits 20 s first), `gate-stranger` (Rig's unknown key), and the patterns `*.example` and
`web?`. The client's `ssh` is a wrapper that records each call (time, pid, arguments) before it runs the real one. The
local window A is a normal window on its own Xvfb with the client's runtime folder and PATH; the remote window B is
the process A starts (`boltty --connect HOST`) and is read through its own control record, the path in its
BOLTTY_CONTROL_RECORD. The remote server is inspected and driven over lanes (gate_ssh_transport.Bridge). Remote panes
are opened before B connects: two shells, the first named `remote-mark` and showing the lines MARK-1 to MARK-12.

Expected values, fixed before the build from mockups/remote-attach.html, its Rules and the decisions on the remote window of 2026-12-05:
  W1  in A: the palette row `Connect to host…` and the app menu item of the same name, neither with a shortcut (no
      `keys` field)
  W2  A's picker, no recent host: rows gate, gate-empty, gate-locked, gate-slow, gate-stranger, each with detail `From
      your ssh config` (no pattern host); typing `locked`: rows `locked` (`as typed`) and `gate-locked`; after one
      connection to gate: `gate` first with detail `today`, the config rows without it
  W3  the picker refuses `-oProxyCommand=sh` (`A host name cannot start with “-”.`), `a b` and a pasted `a<U+0001>b`
      (`A host name cannot hold spaces or control characters.`) with no rows; with nothing to list (no recent host, no
      ssh config) the empty field says `Type a host name or user@host, then press Enter.`; Enter in each starts no
      ssh and no window
  W4  Enter on gate in A opens a new window B (Y222); A's process still runs 2 s later, A keeps its tabs and pane
      text, and writes no host landmark
  W5  B with side tabs (Y223): host-chip `gate`, host-line {gate, connected}, host-status {gate, connected over ssh};
      B lists the remote tab `remote-mark`
  W6  B with top tabs: host-chip and host-status as W5, no host-line
  W7  B (Y224): tools Files and Changes disabled with tooltip `Not for a remote host yet`, Agents enabled,
      tools-off-note `Files are not shown for a remote host yet`; Ask disabled with `Ask is not in remote windows
      yet.`, Shell and Agent enabled; the help panel's palette row disabled with `The help panel is not in remote
      windows yet.`
  W8  gate-locked (Y225): ssh-dialog `ssh to gate-locked asks:`, secret_shown false and the typed answer nowhere in
      B's record; `Show`: secret_shown true and the button reads `Hide`; `Hide`: false again; Enter connects
  W9  gate-slow: remote-dialog `Connecting to gate-slow`, the keyboard on `Cancel`; Cancel: no ssh for gate-slow left
      after 1 s and B gone within 2 s
  W10 the link lost (Y226): within 1 s link-banner holds `Connection to gate lost.`, `Retrying in ` and `Your shells
      keep running there.`, buttons `Reconnect` and `Close window`; host-chip `gate · offline`; host-line offline;
      host-status `not connected`; input-refused `Not connected to gate: keys are not sent.`; pane-area dimmed; the
      drawn text's contrast 0.35 to 0.55 of before (the mockup's opacity .45)
  W11 text typed into B while the link is down is in neither remote pane (history and screen) once it is back
  W12 quiet retries: B's ssh calls start 1, 2, 4, 8, 30, 30 s apart (the first counted from the banner), each +0 to
      +0.75 s (+1.5 s for 30); no ssh-dialog meanwhile; `Reconnect` starts an ssh within 0.5 s
  W13 back on the same server: link-banner holds `Connected to gate again.` and `Same server: N shells, nothing
      lost.` (N the remote server's tab count at the loss, 2 or more); host-line connected; pane-area not dimmed and
      the contrast 0.9 to 1.1 of before
  W14 back on a restarted server: `The server on gate was restarted.` and `The N shells from before ended.` (N as
      W13), buttons `Show what runs now` and `Close window`
  W15 gate-locked with its link lost: no ssh-dialog during the retries; once the host answers again the banner holds
      `Connection to gate-locked lost.` and `ssh needs an answer to sign in again.`; Reconnect opens the ssh-dialog
  W16 closing B (WM_DELETE_WINDOW, Y227) while a remote pane runs a command: no close question, B gone within 3 s,
      the remote server's pid unchanged, the command still counting, A unchanged
  W17 B's app menu: `Connect to host…`, `Disconnect from gate`, `Stop server on gate…`, `New window`, `Settings` in
      that order; B's palette lists `Connect to host…`; Disconnect: as W16
  W18 `Stop server on gate…`: drawn as the window's close question (landmark close-question, main-window buttons in
      group close-question): title `Stop the server on gate? N shells end (1 with a running command)` with a row per
      shell (N every shell on the host's server, two of them in another window, one running a command), buttons
      `Disconnect`, `Keep running` (holds the keyboard) and `Stop server on gate`; Esc and Enter keep the server;
      `Stop server on gate`: the server gone within 5 s
  W19 gate-empty: remote-dialog `There is no boltty-server on gate-empty` whose text starts with remote.rs's sentence;
      buttons `Copy commands`, `Close`, `Try again`
  W20 `boltty-cli connect gate` with a display: the `boltty` on PATH is started and its record reaches
      remote-host {gate, connected}; the cli prints nothing and exits 0 once B is closed (within 5 s); with no display:
      exactly one line `Session server on gate: version V, pid P, N panes.`, exit 0, and no `boltty` started
  W21 sessions: with a remote session "build", `boltty-cli connect gate build` (a display) opens a window connected to
      gate showing the tab "build" first; `connect gate nope` opens one whose notice says `There is no session named
      nope on gate.`; with no display and stdin not a terminal, `connect gate build` finds the session and is refused by
      attach's terminal check: exit 2, stderr's first line exactly `boltty-cli: attach needs a terminal for its input
      and output`, the next one starting `usage: boltty-cli` (connect-attach, Q3 A, 2026-12-06: without a display a
      session attaches in this terminal; the earlier hint to ssh to the host is gone), and a session name that is empty,
      starts with "-" ("-x", "-") or holds a control character exits 2 with `boltty-cli: a session name cannot be empty,
      start with “-” or hold control characters` (one text for all, 2026-12-06); `connect gate --help`, `connect gate
      -h` and `connect gate build --help` (a display) print connect's help exactly, the lines `usage: boltty-cli
      COMMAND` and `connect HOST [SESSION]: a window for the session server on HOST, over ssh (SESSION shown first);
      without a display, its version, pid and pane count, or SESSION attached in this terminal`, exit 0, with no ssh
      call and no window started
  W22 gate-newer, whose server's hello says oldest_window 9.0.0 and version 9.1.0: remote-dialog `gate-newer runs a
      newer boltty-server` with `It runs 9.1.0 and this Boltty is W; they no longer speak the same protocol. Update
      Boltty on this computer. Your shells on gate-newer keep running.` (W the window's version), its only button
      `Close` holding the keyboard; 2 s later B is not connected and draws no host-chip
  W23 gate-older, whose server's hello lacks client_view and says version 2.0.9: B connected, link-banner `gate-older
      runs boltty-server 2.0.9. A tab of its own in each window needs 2.1.0 there; this window shows the tab the
      host's other windows show.` with a `Dismiss` button

  W24 `boltty-cli connect gate` with a display and a stand-in boltty first on PATH: one that prints "x" to stderr and
      exits 2 gives exit 1, no stdout and stderr exactly "x" then `boltty-cli: the window could not start (boltty
      exited with status 2)`; one that runs 3 s gives exit 0 with nothing printed (decided 2026-12-06)

Where a check says a button holds the keyboard (W9, W18, W22), it is read within 1 s of the dialog showing: the
record's first line for a new dialog can come before the one that moves the keyboard to it.

Every PATH the gate hands out starts with the pin's boltty, boltty-cli and boltty-server, and W20, W21 and W24 stop
with "refusing to run" if the boltty that PATH finds lies outside the pin (or the check's own stand-in): the gate never
starts a Boltty installed on the machine.

Faults (BOLTTY_CONTROL_FAULT, given to the windows, boltty-cli and the remote side): connect-shortcut W1,
picker-pattern-hosts W2, picker-passes-option W3, connect-in-place W4, no-host-line W5, top-tabs-no-host W6,
files-on-remote W7, answer-shown W8, cancel-leaves-ssh W9, lost-not-dimmed W10, keys-kept-while-down W11,
retry-every-second W12, back-not-undimmed W13, restart-said-same W14, retry-asks W15, close-asks W16,
disconnect-stops-server W17, stop-default-stop W18, missing-said-generic W19, connect-cli-line-only and
connect-cli-window-headless W20, session-ignored, connect-help-after-host and connect-session-dash W21,
newer-talks W22, older-not-said W23, connect-cli-ignores-window-exit W24.

Prints "PASS Wn name" or "FAIL Wn name: why" per check, then "gate-remote-window: PASS" (exit 0) or
"gate-remote-window: FAIL ..." (exit 1). Takes the window-gate lock itself.
"""

from __future__ import annotations

import argparse
import base64
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from collections.abc import Callable
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent
SCRIPTS = HERE.parent
for folder in (HERE, SCRIPTS, SCRIPTS / "window-chrome", SCRIPTS / "sessions", SCRIPTS / "terminal-pane"):
    sys.path.insert(0, str(folder))
import chrome_harness
from boltty_gate_app import pin_binaries, start_xvfb
from gate_close_confirm import send_protocol
from gate_processes import end_processes_under, processes_under
from gate_ssh_transport import Bridge, Rig, free_port, keygen
from pane_gate_kit import Expect, Fail, take_lock, wait

GATE = "gate-remote-window"
PASSPHRASE = "gate-pass-7q"
TYPED_DOWN = "typed-while-down-7"
CONFIG_ROWS = ["gate", "gate-empty", "gate-locked", "gate-newer", "gate-older", "gate-slow", "gate-stranger"]
FROM_CONFIG = "From your ssh config"
NO_SERVER = (
    "ssh signed in, but boltty-server was not found in ~/.local/bin or on the PATH. Install it there, then try again. "
    "No root is needed."
)
HELP_REASON = "The help panel is not in remote windows yet."
STATUS_LINE = re.compile(r"Session server on gate: version \S+, pid \d+, \d+ panes?\.\n")
NEWER_HELLO = '{"oldest_window": "9.0.0", "build": {"version": "9.1.0"}}'
OLDER_HELLO = '{"client_view": false, "build": {"version": "2.0.9"}}'
NEWER_TEXT = (
    "It runs 9.1.0 and this Boltty is {}; they no longer speak the same protocol. Update Boltty on this computer. "
    "Your shells on gate-newer keep running."
)
OLDER_TEXT = (
    "gate-older runs boltty-server 2.0.9. A tab of its own in each window needs 2.1.0 there; this window shows the "
    "tab the host's other windows show."
)
NO_SESSION = "There is no session named nope on gate."
ATTACH_NEEDS_TERMINAL = "boltty-cli: attach needs a terminal for its input and output"
WINDOW_FAILED = "boltty-cli: the window could not start (boltty exited with status 2)"
SESSION_BAD = "boltty-cli: a session name cannot be empty, start with \u201c-\u201d or hold control characters\n"
CONNECT_HELP = (
    "usage: boltty-cli COMMAND\n  connect HOST [SESSION]: a window for the session server on HOST, over ssh (SESSION "
    "shown first); without a display, its version, pid and pane count, or SESSION attached in this terminal\n"
)
GAPS = [(1, 0.75), (2, 0.75), (4, 0.75), (8, 0.75), (30, 1.5), (30, 1.5)]


def gone(pid: int) -> bool:
    """True once `pid` has exited (a zombie counts as gone: its parent may not have reaped it yet)."""
    try:
        return Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()[0] == "Z"
    except OSError:
        return True


# ---------------------------------------------------------------- the host


class Host(Rig):
    """Rig with the gate's extra hosts, a timed call log and a link that can be cut and restored."""

    def __init__(self, work: Path, server: Path, fault: str | None, record_lanes: bool = False) -> None:
        """`record_lanes`: every byte a client sends to the server of `gate` (and of the other hosts served by the
        plain forced command: gate-locked, gate-slow) is appended to `lanes_in`, which holds the lanes' operations as
        the JSON text they travel as. The server's replies are not recorded."""
        super().__init__(work, server, fault)
        self.lanes_in = work / "lanes-in.bin"
        keys = work / "keys"
        keygen(keys / "locked", PASSPHRASE)
        with (keys / "authorized_keys").open("a", encoding="utf-8") as stream:
            stream.write((keys / "locked.pub").read_text())
        # gate-empty's PATH: the system's programs without any Boltty program, so a Boltty installed on this machine
        # (in /usr/bin) is neither found nor started there.
        empty_bin = work / "empty-bin"
        empty_bin.mkdir()
        for folder in (Path("/usr/bin"), Path("/bin")):
            for program in folder.iterdir():
                link = empty_bin / program.name
                if not program.name.startswith("boltty") and not link.exists() and not link.is_symlink():
                    link.symlink_to(program)
        # The remote side as each host wants it, chosen by a variable the client config sends (AcceptEnv).
        forced = work / "forced-hosts.sh"
        forced.write_text(
            "#!/bin/sh\n"
            'case "$BOLTTY_GATE_REMOTE" in\n'
            "slow) sleep 20 ;;\n"
            f"newer) exec /usr/bin/env -i {self.remote_assignments('run-newer', NEWER_HELLO)} "
            '/bin/sh -c "${SSH_ORIGINAL_COMMAND:-/bin/sh}" ;;\n'
            f"older) exec /usr/bin/env -i {self.remote_assignments('run-older', OLDER_HELLO)} "
            '/bin/sh -c "${SSH_ORIGINAL_COMMAND:-/bin/sh}" ;;\n'
            f"empty) exec /usr/bin/env -i 'HOME={self.home}' 'XDG_RUNTIME_DIR={self.run}' 'PATH={empty_bin}' "
            '/bin/sh -c "${SSH_ORIGINAL_COMMAND:-/bin/sh}" ;;\n'
            "esac\n"
            + (f"tee -a {self.lanes_in} | {work / 'forced.sh'}\n" if record_lanes else f"exec {work / 'forced.sh'}\n"),
            encoding="utf-8",
        )
        forced.chmod(0o700)
        # A port of its own for each host: ssh names a shared connection's socket after host, port and user (%C), so
        # hosts on one port would share one connection and its remote command.
        names = ["gate", "gate-empty", "gate-locked", "gate-newer", "gate-older", "gate-slow", "gate-stranger"]
        names += ["*.example", "web?"]
        self.ports = {name: self.port if name == "gate" else free_port() for name in names}
        config = (work / "sshd_config").read_text()
        config = re.sub(r"(?m)^ForceCommand .*$", f"ForceCommand {forced}", config) + "AcceptEnv BOLTTY_GATE_REMOTE\n"
        config = re.sub(r"(?m)^Port .*$", "\n".join(f"Port {port}" for port in self.ports.values()), config)
        host_key = (keys / "host.pub").read_text().split()
        self.known.write_text(
            "".join(f"[127.0.0.1]:{port} {host_key[0]} {host_key[1]}\n" for port in self.ports.values()),
            encoding="utf-8",
        )
        self.sshd_config = work / "sshd_config-hosts"
        self.sshd_config.write_text(config, encoding="utf-8")
        user = re.search(r"(?m)^  User (.*)$", self.ssh_config.read_text()).group(1)

        def block(name: str, key: str, remote: str = "") -> list[str]:
            lines = [
                f"Host {name}",
                "  HostName 127.0.0.1",
                f"  Port {self.ports[name]}",
                f"  User {user}",
                f"  IdentityFile {keys / key}",
                "  IdentitiesOnly yes",
                f"  UserKnownHostsFile {self.known}",
                "  StrictHostKeyChecking yes",
            ]
            return lines + ([f"  SetEnv BOLTTY_GATE_REMOTE={remote}"] if remote else [])

        hosts = (
            block("gate", "user")
            + block("gate-empty", "user", "empty")
            + block("gate-locked", "locked")
            + block("gate-newer", "user", "newer")
            + block("gate-older", "user", "older")
            + block("gate-slow", "user", "slow")
            + block("gate-stranger", "stranger")
            + block("*.example", "user")
            + block("web?", "user")
        )
        self.ssh_config.write_text("\n".join(hosts) + "\n", encoding="utf-8")
        # The wrapper again, now with each call's start time and pid (exec keeps the pid).
        self.calls = work / "client/ssh-calls-timed.jsonl"
        (work / "client/bin/ssh").write_text(
            "#!/usr/bin/env python3\n"
            '"""Records its start time, pid and arguments, then runs the real ssh with the gate\'s config."""\n'
            "import json, os, sys, time\n"
            f"open({str(self.calls)!r}, 'a').write(json.dumps({{'t': time.time(), 'pid': os.getpid(), "
            "'argv': sys.argv[1:]}) + '\\n')\n"
            f"os.execv('/usr/bin/ssh', ['/usr/bin/ssh', '-F', {str(self.ssh_config)!r}] + sys.argv[1:])\n",
            encoding="utf-8",
        )
        self.link_down()
        self.link_up()

    def remote_assignments(self, run: str, hello: str) -> str:
        """The forced environment of a host whose server answers hello with `hello`'s keys (BOLTTY_GATE_HELLO, read by
        control-faults servers), in a runtime folder of its own so that host's server is a separate one."""
        folder = self.remote / run
        folder.mkdir(mode=0o700, exist_ok=True)
        environment = {
            "HOME": self.home,
            "XDG_RUNTIME_DIR": folder,
            "XDG_CONFIG_HOME": self.home / ".config",
            "XDG_STATE_HOME": self.home / ".local/state",
            "XDG_DATA_HOME": self.home / ".local/share",
            "PATH": f"{self.rbin}:/usr/bin:/bin",
            "LANG": "C.UTF-8",
            "BOLTTY_GATE_HELLO": hello,
        }
        if self.fault:
            environment["BOLTTY_CONTROL_FAULT"] = self.fault
        return " ".join(f"'{key}={value}'" for key, value in environment.items())

    def timed_calls(self, window_only: bool = True) -> list[dict]:
        """The wrapper's calls; with `window_only`, only Boltty's own (they share ssh's ControlMaster)."""
        if not self.calls.exists():
            return []
        calls = [json.loads(line) for line in self.calls.read_text().splitlines() if line.strip()]
        return [c for c in calls if not window_only or "ControlMaster=auto" in c["argv"]]

    def sshd_processes(self) -> list[int]:
        """The listening sshd and every sshd process below it (one per connection)."""
        children: dict[int, list[int]] = {}
        for entry in Path("/proc").iterdir():
            if entry.name.isdigit():
                try:
                    parent = int((entry / "stat").read_text().rsplit(")", 1)[1].split()[1])
                except (OSError, ValueError, IndexError):
                    continue
                children.setdefault(parent, []).append(int(entry.name))
        found, todo = [], [self.sshd_pid]
        while todo:
            pid = todo.pop()
            try:
                name = Path(f"/proc/{pid}/comm").read_text().strip()
            except OSError:
                continue
            if name.startswith("sshd"):
                found.append(pid)
                todo += children.get(pid, [])
        return found

    def link_down(self) -> None:
        """The host stops answering: sshd and its connections end; what they started (the server) lives on."""
        for pid in self.sshd_processes():
            try:
                os.kill(pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
        wait(lambda: all(gone(pid) for pid in self.sshd_processes()), 5)

    def link_up(self) -> None:
        pid_file = self.work / "sshd.pid"
        pid_file.unlink(missing_ok=True)
        self.log.parent.mkdir(parents=True, exist_ok=True)
        self.log.touch()
        subprocess.run(["/usr/bin/sshd", "-f", str(self.sshd_config), "-E", str(self.log)], check=True)
        wait(pid_file.exists, 10)
        self.sshd_pid = int(pid_file.read_text().strip())

    def forget_server(self) -> None:
        """Ends the host's server with all it runs and removes its saved tabs, so the next connection starts one that
        knows nothing. A closed window keeps its tabs in the server, and the next window then opens one of its own."""
        mark = f"HOME={self.home}\0".encode()
        for _ in range(50):
            found = []
            for entry in Path("/proc").glob("[0-9]*"):
                try:
                    if mark in (entry / "environ").read_bytes():
                        found.append(int(entry.name))
                except OSError:
                    continue
            if not found:
                break
            for pid in found:
                try:
                    os.kill(pid, signal.SIGKILL)
                except ProcessLookupError:
                    continue
            time.sleep(0.1)
        else:
            raise Fail(f"the host's processes {found} did not end")
        shutil.rmtree(self.home / ".local/state/boltty", ignore_errors=True)

    def end_masters(self) -> None:
        """Ends ssh's shared connections, so a check starts with none."""
        for pid in processes_under([self.client_run]):
            try:
                if os.readlink(f"/proc/{pid}/exe") == "/usr/bin/ssh":
                    os.kill(pid, signal.SIGKILL)
            except OSError:
                pass


class Remote:
    """The remote server, through a bridge of the gate's own: two shells, the first named remote-mark."""

    def __init__(self, host: Host) -> None:
        self.host = host
        self.bridge = Bridge(host)
        self.lane = self.bridge.owner()

    def call(self, version: int, op: str, **arguments: object) -> dict:
        return self.bridge.call(self.lane, version, op, **arguments)

    def pid(self) -> int:
        return int(self.call(3, "hello")["server_pid"])

    def tabs(self) -> list[str]:
        return [t.get("tab_id") for t in self.call(1, "list_tabs").get("tabs", [])]

    def shell(self, name: str, lines: str = "") -> str:
        tab = self.call(1, "open_tab", rows=24, cols=80, allow_agent=False)["tab_id"]
        self.call(1, "run", tab_id=tab, argv=["bash", "--norc", "-i"], cwd=str(self.host.home))
        self.call(3, "tab_rename", tab_id=tab, name=name)
        if lines:
            time.sleep(0.5)
            self.type(tab, lines + "\r")
        return tab

    def type(self, tab: str, text: str) -> None:
        self.call(3, "input", tab_id=tab, data=base64.b64encode(text.encode()).decode())

    def text(self, tab: str) -> str:
        lines: list[str] = []
        offset = 0
        while True:
            page = self.call(3, "history", tab_id=tab, offset=offset, limit=64)
            got = page.get("lines") or []
            lines += [line if isinstance(line, str) else str(line.get("text", "")) for line in got]
            offset += len(got)
            if len(got) < 64:
                break
        lines += [str(line) for line in self.call(4, "screen", tab_id=tab).get("lines", [])]
        return "\n".join(lines)

    def counter(self, tab: str) -> int:
        found = re.findall(r"(?m)^C(\d+)\s*$", self.text(tab))
        return int(found[-1]) if found else -1

    def close(self) -> None:
        self.bridge.close()


def two_shells(host: Host, running: bool = False) -> tuple[Remote, list[str]]:
    """A fresh view of the remote server with its two shells (made once per server, and each check has a server of its own)."""
    remote = Remote(host)
    tabs = remote.tabs()
    if len(tabs) < 2:
        tabs = [
            remote.shell("remote-mark", "for i in $(seq 1 12); do echo MARK-$i; done"),
            remote.shell("remote-two"),
        ]
    if running:
        remote.type(tabs[1], "i=0; while :; do echo C$i; i=$((i+1)); sleep 0.2; done\r")
    return remote, tabs


# ---------------------------------------------------------------- the windows


def landmark_lines(win: chrome_harness.RealWindow) -> dict[tuple[str, int], dict]:
    latest: dict[tuple[str, int], dict] = {}
    for line in win.records():
        if line.get("record") == "landmark":
            latest[(line["name"], line.get("index", 0))] = line
    return latest


def shown(win: chrome_harness.RealWindow, name: str, index: int = 0) -> dict | None:
    """The landmark's latest line while it is on screen (an absent landmark has an empty box)."""
    line = landmark_lines(win).get((name, index))
    if line and line.get("box", [0, 0, 0, 0])[2] > 0 and line["box"][3] > 0:
        return line
    return None


def controls(win: chrome_harness.RealWindow, screen: str = "main-window") -> list[dict]:
    line = win.screen(screen)
    return line.get("controls", []) if line else []


def control(win: chrome_harness.RealWindow, label: str, screen: str = "main-window", **fields: object) -> dict | None:
    for item in controls(win, screen):
        if item.get("label") == label and all(item.get(k) == v for k, v in fields.items()):
            return item
    return None


def palette(win: chrome_harness.RealWindow, words: str, label: str) -> dict:
    """Opens the palette, types `words` and returns the row labelled `label`."""
    win.key("ctrl+shift+p")
    win.type(words)
    return need_value(wait(lambda: control(win, label, "palette"), 5), f"the palette row {label!r}")


def click(win: chrome_harness.RealWindow, item: dict) -> None:
    x, y, w, h = item["box"]
    win.move(x + w // 2, y + h // 2)
    win.x("click", "1")
    time.sleep(0.3)


def remote_host(win: chrome_harness.RealWindow) -> dict | None:
    found = None
    for line in win.records():
        if line.get("record") == "remote-host":
            found = line
    return found


class LocalWindow(chrome_harness.RealWindow):
    """Window A: a normal window whose ssh is the gate's wrapper and whose runtime folder is short enough for ssh's
    control sockets (at most 49 bytes for `<runtime>/boltty/ssh`)."""

    def __init__(
        self,
        work: Path,
        app: Path,
        host: Host,
        config: dict,
        fault: str | None,
        ssh_config: bool = True,
        extra_env: dict[str, str] | None = None,
    ):
        """`extra_env`: variables added to the window's environment (and so to the remote windows it starts), such as
        a private session bus's address."""
        self.host = host
        self.ssh_config = ssh_config
        self.extra_env = extra_env or {}
        super().__init__(1, work, app, config, fault)

    def _start(self) -> None:
        original = chrome_harness.render_env

        def with_host(env: dict) -> None:
            original(env)
            env["PATH"] = self.host.client_path
            env["XDG_RUNTIME_DIR"] = str(self.host.client_run)
            env.update(self.extra_env)
            if self.ssh_config:
                ssh = self.work / "home/.ssh"
                ssh.mkdir(mode=0o700, exist_ok=True)
                shutil.copy(self.host.ssh_config, ssh / "config")

        chrome_harness.render_env = with_host
        try:
            super()._start()
        finally:
            chrome_harness.render_env = original

    def picker(self) -> None:
        palette(self, "Connect to host", "Connect to host…")
        self.key("Return")
        need_value(wait(lambda: self.screen("connect-picker"), 5), "the connect picker")

    def picker_rows(self) -> list[tuple[str, str]]:
        return [
            (c.get("label"), c.get("detail")) for c in controls(self, "connect-picker") if c.get("kind") == "list-row"
        ]

    def connect(self, host: str) -> RemoteWindow:
        before = set(remote_windows(self))
        self.picker()
        self.type(host)
        time.sleep(0.3)
        self.key("Return")
        pid = need_value(wait(lambda: (set(remote_windows(self)) - before) or None, 15), f"a window for {host}")
        return RemoteWindow(self, min(pid))


def remote_windows(local: LocalWindow) -> list[int]:
    """Pids of the remote windows A started: `--connect` in their arguments and A's folder in their environment."""
    found = []
    for pid in processes_under([local.work]):
        try:
            argv = Path(f"/proc/{pid}/cmdline").read_bytes().split(b"\0")
        except OSError:
            continue
        if b"--connect" in argv and not gone(pid):
            found.append(pid)
    return found


class RemoteWindow(chrome_harness.RealWindow):
    """Window B, read through the record path in its own environment."""

    def __init__(self, local: chrome_harness.RealWindow, pid: int) -> None:
        self.pid, self.env, self.work, self.keep = pid, local.env, local.work, False
        self.procs, self.server, self.scale = [], None, 1
        self.pw, self.ph = local.pw, local.ph
        environ = Path(f"/proc/{pid}/environ").read_bytes().split(b"\0")
        record = [e for e in environ if e.startswith(b"BOLTTY_CONTROL_RECORD=")]
        self.record_path = Path(record[0].split(b"=", 1)[1].decode()) if record else Path("/nonexistent")

        def window_id() -> str | None:
            found = subprocess.run(
                ["xdotool", "search", "--pid", str(pid)], env=self.env, capture_output=True, text=True, check=False
            ).stdout.split()
            return found[0] if found else None

        self.wid = need_value(wait(window_id, 20), "the remote window on the display")
        self.x("windowsize", "--sync", self.wid, str(self.pw), str(self.ph))
        self.x("windowmove", "--sync", self.wid, "0", "0")
        self.front()

    def front(self) -> None:
        self.x("windowraise", self.wid)
        self.focus_window()

    def alive(self) -> bool:
        return not gone(self.pid)

    def close_request(self) -> None:
        send_protocol(self.env["DISPLAY"], int(self.wid), b"WM_DELETE_WINDOW")

    def close(self) -> None:
        if self.alive():
            os.kill(self.pid, signal.SIGTERM)
            wait(lambda: not self.alive(), 5)
            if self.alive():
                os.kill(self.pid, signal.SIGKILL)

    def connected(self, host: str = "gate") -> dict | None:
        line = remote_host(self)
        return line if line and line.get("host") == host and line.get("state") == "connected" else None


def need_value(value, why: str):
    if not value:
        raise Fail(why)
    return value


class Contrast:
    """How strongly a pane's text is drawn: the 95th percentile of the text pixels' distance to the background colour
    over the pane's text rows (the last text row, the prompt and cursor, left out), looked up afresh in each look, since
    a banner above the panes moves them. A text pixel is one more than a tenth as far from the background as the farthest
    of the look, so how much of the rows is text does not matter. Text drawn at opacity a over the background scales
    every distance by a, that limit and the percentile with them, so the ratio of a later look to the first is a."""

    def __init__(self, win: RemoteWindow) -> None:
        self.first = need_value(self.strength(win), "text in the pane")

    @staticmethod
    def strength(win: RemoteWindow) -> float | None:
        area = shown(win, "pane-area")
        if not area:
            return None
        x, y, w, h = area["box"]
        image = win.shot("pane")[y : y + h, x : x + w]
        colours, counts = np.unique(image.reshape(-1, 3), axis=0, return_counts=True)
        distance = np.abs(image - colours[counts.argmax()]).sum(axis=2)
        rows = np.flatnonzero((distance > 10).any(axis=1))
        if rows.size == 0:
            return None
        runs = np.split(rows, np.flatnonzero(np.diff(rows) > 1) + 1)
        keep = np.concatenate(runs[:-1]) if len(runs) > 1 else runs[0]
        drawn = distance[keep]
        return float(np.percentile(drawn[drawn > drawn.max() / 10], 95))

    def ratio(self, win: RemoteWindow) -> float:
        return (self.strength(win) or 0.0) / self.first


# ---------------------------------------------------------------- the run


class Suite:
    def __init__(self, args: argparse.Namespace) -> None:
        self.fault = args.fault
        self.keep = args.keep
        self.work = Path(tempfile.mkdtemp(prefix="rw-"))
        # The window's pin brings its siblings (boltty-server, boltty-cli); --server and --cli replace them.
        self.app = pin_binaries([args.app], self.work / "pin")[0]
        self.server = (
            pin_binaries([args.server], self.work / "pin-server")[0]
            if args.server
            else self.app.with_name("boltty-server")
        )
        self.cli = pin_binaries([args.cli], self.work / "pin-cli")[0] if args.cli else self.app.with_name("boltty-cli")
        self.host = Host(self.work / "host", self.server, self.fault, getattr(args, "record_lanes", False))
        # Every PATH the gate hands out starts with the pin's programs, so nothing it runs can reach a Boltty installed
        # on the machine (the user's own).
        self.pin_bin = self.work / "pin-bin"
        self.pin_bin.mkdir()
        for name, program in (("boltty", self.app), ("boltty-cli", self.cli), ("boltty-server", self.server)):
            (self.pin_bin / name).symlink_to(program)
        self.host.client_path = f"{self.pin_bin}:{self.host.client_path}"
        self.results: dict[str, bool] = {}
        self.count = 0
        self.open: list[chrome_harness.RealWindow] = []
        self.displays: list[subprocess.Popen] = []

    def local(
        self, config: dict | None = None, ssh_config: bool = True, extra_env: dict[str, str] | None = None
    ) -> LocalWindow:
        self.count += 1
        settings = {"tab_style": "vertical", "tools_panel": "on", **(config or {})}
        window = LocalWindow(
            self.work / f"a{self.count}", self.app, self.host, settings, self.fault, ssh_config, extra_env
        )
        self.open.append(window)
        return window

    def remote(self, local: LocalWindow, host: str = "gate") -> RemoteWindow:
        window = local.connect(host)
        self.open.append(window)
        return window

    def tidy(self) -> None:
        for window in reversed(self.open):
            try:
                window.close()
            except Exception as error:  # noqa: BLE001  (tidying goes on with the next window)
                print(f"note: closing a window: {error!r}", file=sys.stderr)
        self.open.clear()
        for display in self.displays:
            display.terminate()
            display.wait(10)
        self.displays.clear()
        self.host.end_masters()
        self.host.forget_server()

    def run(self, number: str, name: str, check: Callable[[Suite, Expect], None]) -> None:
        expect = Expect()
        try:
            check(self, expect)
        except (Fail, chrome_harness.Fail) as error:
            expect.problems.append(str(error))
        except Exception as error:  # noqa: BLE001  (a harness fault must show as such)
            expect.problems.append(f"HARNESS ERROR {error!r}")
        finally:
            self.tidy()
        self.results[number] = not expect.problems
        if expect.problems:
            print(f"FAIL {number} {name}: {'; '.join(expect.problems)[:900]}", flush=True)
        else:
            print(f"PASS {number} {name}", flush=True)

    def close(self) -> None:
        self.tidy()
        self.host.close()
        left = processes_under([self.work])
        if left:
            print(f"HARNESS left running: {left}", flush=True)
            end_processes_under([self.work])
        if not self.keep:
            shutil.rmtree(self.work, ignore_errors=True)


# ---------------------------------------------------------------- checks


def w1(suite: Suite, expect: Expect) -> None:
    a = suite.local()
    row = palette(a, "Connect to host", "Connect to host…")
    expect.that(not row.get("keys"), f"the palette row has a shortcut: {row.get('keys')!r}")
    a.key("Escape")
    menu = need_value(control(a, "Boltty menu"), "the Boltty menu button")
    click(a, menu)
    item = need_value(
        wait(lambda: control(a, "Connect to host…", "app-menu", group="app-menu"), 5), "the app menu's item"
    )
    expect.that(not item.get("keys"), f"the app menu item has a shortcut: {item.get('keys')!r}")


def w2(suite: Suite, expect: Expect) -> None:
    two_shells(suite.host)[0].close()
    a = suite.local()
    a.picker()
    expect.equal("rows", wait(lambda: a.picker_rows() or None, 5), [(h, FROM_CONFIG) for h in CONFIG_ROWS])
    a.type("locked")
    want = [("locked", "as typed"), ("gate-locked", FROM_CONFIG)]
    expect.equal("rows for 'locked'", wait(lambda: a.picker_rows() == want and want, 5) or a.picker_rows(), want)
    a.key("Escape", "Escape")
    b = suite.remote(a, "gate")
    need_value(wait(b.connected, 20), "B connected to gate")
    b.close_request()
    wait(lambda: not b.alive(), 5)
    a.focus_window()
    a.picker()
    want = [("gate", "today")] + [(h, FROM_CONFIG) for h in CONFIG_ROWS if h != "gate"]
    expect.equal("rows after a connection", wait(lambda: a.picker_rows() == want and want, 5) or a.picker_rows(), want)


def clear_field(a: LocalWindow) -> None:
    """Empties the picker's field with BackSpace (the field has no select-all) and waits until it reads empty."""
    need_value(picker_field(a), "the picker's field (the title bar's search field)")
    for _ in range(3):
        a.x("key", "--repeat", "40", "--delay", "10", "BackSpace")
        if wait(lambda: not field_text(a), 1):
            return
    raise Fail(f"setup: the picker's field still holds {field_text(a)!r}")


def picker_field(a: LocalWindow) -> dict | None:
    """The field the picker reads: the title bar's search field, which the picker opens from."""
    return control(a, "Search or run a command")


def field_text(a: LocalWindow) -> str:
    return str((picker_field(a) or {}).get("field_text") or "")


def w3(suite: Suite, expect: Expect) -> None:
    a = suite.local()
    a.picker()
    calls = len(suite.host.timed_calls())
    spaces = "A host name cannot hold spaces or control characters."
    cases = [("-oProxyCommand=sh", "A host name cannot start with “-”."), ("a b", spaces), ("a\x01b", spaces)]
    for typed, sentence in cases:
        clear_field(a)
        if "\x01" in typed:
            subprocess.run(["xclip", "-selection", "clipboard"], input=typed.encode(), env=a.env, check=True)
            a.key("ctrl+v")
        else:
            a.x("type", "--delay", "25", "--", typed)
        error = wait(lambda: shown(a, "connect-field-error"), 3)
        expect.equal(f"the reason for {typed!r}", (error or {}).get("text"), sentence)
        expect.equal(f"rows for {typed!r}", a.picker_rows(), [])
        a.key("Return")
        time.sleep(1.5)
    expect.equal("ssh calls", len(suite.host.timed_calls()) - calls, 0)
    expect.equal("remote windows", remote_windows(a), [])
    # Nothing to list (no recent host, no ssh config) and an empty field: the hint, and Enter does nothing.
    bare = suite.local(ssh_config=False)
    bare.picker()
    hint = wait(lambda: shown(bare, "connect-hint"), 3)
    expect.equal(
        "the hint with nothing to list", (hint or {}).get("text"), "Type a host name or user@host, then press Enter."
    )
    expect.equal("rows with nothing to list", bare.picker_rows(), [])
    bare.key("Return")
    time.sleep(1.5)
    expect.equal("ssh calls after Enter with nothing to list", len(suite.host.timed_calls()) - calls, 0)
    expect.equal("remote windows after Enter with nothing to list", remote_windows(bare), [])


def w4(suite: Suite, expect: Expect) -> None:
    two_shells(suite.host)[0].close()
    a = suite.local()
    tabs = a.owner.call(1, "list_tabs")["tabs"]
    texts = [a.pane_text(t.get("tab_id", t.get("id")) if isinstance(t, dict) else t) for t in tabs]
    b = suite.remote(a, "gate")
    expect.that(wait(b.connected, 20), f"B is not connected to gate: {remote_host(b)}")
    expect.that(b.pid != a.procs[-1].pid, "B is A's own process")
    time.sleep(2)
    expect.that(a.procs[-1].poll() is None, "A's window process ended when B opened")
    expect.equal("A's tabs", a.owner.call(1, "list_tabs")["tabs"], tabs)
    after = [a.pane_text(t.get("tab_id", t.get("id")) if isinstance(t, dict) else t) for t in tabs]
    expect.equal("A's pane text", after, texts)
    for name in ("host-chip", "host-line", "host-status", "link-banner"):
        expect.that(not shown(a, name), f"A shows {name}")
    expect.that(remote_host(a) is None, f"A wrote remote-host: {remote_host(a)}")


def host_shown(b: RemoteWindow, expect: Expect, line: bool) -> None:
    chip = wait(lambda: shown(b, "host-chip"), 5)
    expect.equal("host-chip", (chip or {}).get("text"), "gate")
    status = shown(b, "host-status") or {}
    expect.equal("host-status", (status.get("host"), status.get("state")), ("gate", "connected over ssh"))
    host_line = shown(b, "host-line")
    if line:
        expect.equal(
            "host-line", ((host_line or {}).get("host"), (host_line or {}).get("state")), ("gate", "connected")
        )
    else:
        expect.that(host_line is None, f"a host-line with top tabs: {host_line}")


def w5(suite: Suite, expect: Expect) -> None:
    two_shells(suite.host)[0].close()
    b = suite.remote(suite.local(), "gate")
    need_value(wait(b.connected, 20), "B connected to gate")
    host_shown(b, expect, line=True)
    expect.that(
        wait(lambda: any(c.get("label") == "remote-mark" for c in controls(b)), 5), "B lists no remote-mark tab"
    )


def w6(suite: Suite, expect: Expect) -> None:
    two_shells(suite.host)[0].close()
    b = suite.remote(suite.local({"tab_style": "horizontal"}), "gate")
    need_value(wait(b.connected, 20), "B connected to gate")
    host_shown(b, expect, line=False)


def w7(suite: Suite, expect: Expect) -> None:
    two_shells(suite.host)[0].close()
    b = suite.remote(suite.local(), "gate")
    need_value(wait(b.connected, 20), "B connected to gate")
    wait(lambda: control(b, "Files"), 5)
    for label, enabled, reason in [
        ("Files", False, "Not for a remote host yet"),
        ("Changes", False, "Not for a remote host yet"),
        ("Agents", True, None),
        ("Ask", False, "Ask is not in remote windows yet."),
        ("Shell", True, None),
        ("Agent", True, None),
    ]:
        item = control(b, label)
        if not expect.that(item, f"no {label} control"):
            continue
        expect.equal(f"{label} enabled", item.get("enabled"), enabled)
        if reason:
            expect.equal(f"{label}'s reason", item.get("tooltip"), reason)
    note = shown(b, "tools-off-note")
    expect.equal("tools-off-note", (note or {}).get("text"), "Files are not shown for a remote host yet")
    b.key("ctrl+shift+p")
    b.type("Help panel")
    row = wait(lambda: control(b, "Help panel", "palette"), 5) or {}
    expect.equal("the Help panel row", (row.get("enabled"), row.get("tooltip")), (False, HELP_REASON))


def w8(suite: Suite, expect: Expect) -> None:
    two_shells(suite.host)[0].close()
    b = suite.remote(suite.local(), "gate-locked")
    dialog = need_value(wait(lambda: b.screen("ssh-dialog"), 20), "the ssh-dialog")
    expect.equal("title", dialog.get("title"), "ssh to gate-locked asks:")
    expect.equal("secret_shown at first", dialog.get("secret_shown"), False)
    b.type(PASSPHRASE)
    time.sleep(0.5)
    expect.that(PASSPHRASE not in b.record_path.read_text(errors="replace"), "the hidden answer is in B's record")
    click(b, need_value(control(b, "Show", "ssh-dialog"), "the Show button"))
    expect.that(wait(lambda: (b.screen("ssh-dialog") or {}).get("secret_shown") is True, 3), "Show did not show it")
    expect.that(control(b, "Hide", "ssh-dialog"), "the button does not read Hide")
    click(b, need_value(control(b, "Hide", "ssh-dialog"), "the Hide button"))
    expect.that(wait(lambda: (b.screen("ssh-dialog") or {}).get("secret_shown") is False, 3), "Hide did not hide it")
    b.key("Return")
    expect.that(wait(lambda: b.connected("gate-locked"), 20), f"not connected after the answer: {remote_host(b)}")


def ssh_for(host: str) -> list[int]:
    found = []
    for entry in Path("/proc").iterdir():
        if entry.name.isdigit():
            try:
                argv = (entry / "cmdline").read_bytes().split(b"\0")
            except OSError:
                continue
            if argv and argv[0].endswith(b"ssh") and host.encode() in argv and not gone(int(entry.name)):
                found.append(int(entry.name))
    return found


def w9(suite: Suite, expect: Expect) -> None:
    a = suite.local()
    b = suite.remote(a, "gate-slow")
    dialog = need_value(wait(lambda: b.screen("remote-dialog"), 10), "the Connecting dialog")
    expect.equal("title", dialog.get("title"), "Connecting to gate-slow")
    cancel = need_value(control(b, "Cancel", "remote-dialog"), "the Cancel button")
    focus = wait(lambda: (b.screen("remote-dialog") or {}).get("focus") == cancel.get("id"), 1)
    expect.equal(
        "the keyboard",
        (b.screen("remote-dialog") or {}).get("focus") if not focus else cancel.get("id"),
        cancel.get("id"),
    )
    need_value(wait(lambda: ssh_for("gate-slow"), 5), "an ssh for gate-slow")
    # Read again: the dialog moves once the window takes the gate's size, and a click on the old box would miss.
    click(b, need_value(control(b, "Cancel", "remote-dialog"), "the Cancel button"))
    time.sleep(1.0)
    expect.equal("ssh for gate-slow 1 s after Cancel", ssh_for("gate-slow"), [])
    expect.that(wait(lambda: not b.alive(), 1.0), "B still runs 2 s after Cancel")


def lost(suite: Suite, expect: Expect, b: RemoteWindow, host: str = "gate") -> float:
    """Cuts the link; returns when B said so (the time the banner was first seen)."""
    start = time.time()
    suite.host.link_down()
    banner = wait(lambda: shown(b, "link-banner"), 5)
    seen = time.time()
    expect.that(banner and seen - start <= 1.0, f"the loss was said {seen - start:.2f} s after it: {banner}")
    return seen


def link_sequence(suite: Suite, expect: dict[str, Expect]) -> None:
    """W10 to W13 in one window: the loss, typing, the retries, then back on the same server."""
    remote, tabs = two_shells(suite.host)
    pid = remote.pid()
    remote.close()
    b = suite.remote(suite.local(), "gate")
    need_value(wait(b.connected, 20), "B connected to gate")
    tab = need_value(wait(lambda: control(b, "remote-mark"), 5), "the remote-mark tab")
    click(b, tab)
    time.sleep(1.5)
    before = Contrast(b)
    counter = Remote(suite.host)
    count = len(counter.tabs())
    counter.close()
    calls = len(suite.host.timed_calls())
    seen = lost(suite, expect["W10"], b)
    w10 = expect["W10"]
    text = (shown(b, "link-banner") or {}).get("text", "")
    for part in ("Connection to gate lost.", "Retrying in ", "Your shells keep running there."):
        w10.that(part in text, f"the banner {text!r} lacks {part!r}")
    for label in ("Reconnect", "Close window"):
        w10.that(control(b, label, group="link-banner"), f"no {label} button")
    w10.equal("host-chip", (shown(b, "host-chip") or {}).get("text"), "gate · offline")
    w10.equal("host-line state", (shown(b, "host-line") or {}).get("state"), "offline")
    w10.equal("host-status state", (shown(b, "host-status") or {}).get("state"), "not connected")
    w10.equal(
        "input-refused", (shown(b, "input-refused") or {}).get("text"), "Not connected to gate: keys are not sent."
    )
    w10.equal("pane-area dimmed", (shown(b, "pane-area") or {}).get("dimmed"), True)
    time.sleep(0.5)
    down = before.ratio(b)
    w10.that(0.35 <= down <= 0.55, f"contrast while down {down:.3f} of before")
    b.front()
    b.type(TYPED_DOWN)
    b.key("Return")
    # W12: the quiet retries.
    w12 = expect["W12"]
    wait(lambda: len(suite.host.timed_calls()) - calls >= len(GAPS), sum(g for g, _ in GAPS) + 12, 0.1)
    starts = [c["t"] for c in suite.host.timed_calls()[calls:]]
    gaps = [later - earlier for earlier, later in zip([seen, *starts], starts, strict=False)][: len(GAPS)]
    w12.equal("retries", len(gaps), len(GAPS))
    for number, (gap, (want, slack)) in enumerate(zip(gaps, GAPS, strict=False), 1):
        w12.that(want <= gap <= want + slack, f"pause {number}: {gap:.2f} s, want {want} to {want + slack} s")
    w12.that(b.screen("ssh-dialog") is None, "an ssh-dialog during the retries")
    calls = len(suite.host.timed_calls())
    pressed = time.time()
    click(b, need_value(control(b, "Reconnect", group="link-banner"), "the Reconnect button"))
    first = wait(lambda: suite.host.timed_calls()[calls:], 2)
    w12.that(first and first[0]["t"] - pressed <= 0.5, f"Reconnect's ssh: {[c['t'] - pressed for c in first or []]}")
    # W13: back on the same server.
    suite.host.link_up()
    time.sleep(0.5)
    click(b, need_value(wait(lambda: control(b, "Reconnect", group="link-banner"), 5), "the Reconnect button"))
    w13 = expect["W13"]
    text = (
        wait(lambda: "again" in (shown(b, "link-banner") or {}).get("text", "") and shown(b, "link-banner"), 20) or {}
    ).get("text", "")
    for part in ("Connected to gate again.", f"Same server: {count} shells, nothing lost."):
        w13.that(part in text, f"the banner {text!r} lacks {part!r}")
    w13.equal("host-line state", (shown(b, "host-line") or {}).get("state"), "connected")
    w13.equal("pane-area dimmed", (shown(b, "pane-area") or {}).get("dimmed"), False)
    time.sleep(0.5)
    back = before.ratio(b)
    w13.that(0.9 <= back <= 1.1, f"contrast after {back:.3f} of before")
    remote = Remote(suite.host)
    try:
        w13.equal("server pid", remote.pid(), pid)
        for tab_id in tabs:
            expect["W11"].that(TYPED_DOWN not in remote.text(tab_id), f"{TYPED_DOWN} reached remote tab {tab_id}")
    finally:
        remote.close()


def w14(suite: Suite, expect: Expect) -> None:
    remote, _ = two_shells(suite.host)
    pid = remote.pid()
    remote.close()
    b = suite.remote(suite.local(), "gate")
    need_value(wait(b.connected, 20), "B connected to gate")
    counter = Remote(suite.host)
    count = len(counter.tabs())
    counter.close()
    lost(suite, expect, b)
    os.kill(pid, signal.SIGKILL)
    wait(lambda: gone(pid), 5)
    suite.host.link_up()
    click(b, need_value(control(b, "Reconnect", group="link-banner"), "the Reconnect button"))
    text = (
        wait(lambda: "restarted" in (shown(b, "link-banner") or {}).get("text", "") and shown(b, "link-banner"), 20)
        or shown(b, "link-banner")
        or {}
    ).get("text", "")
    for part in ("The server on gate was restarted.", f"The {count} shells from before ended."):
        expect.that(part in text, f"the banner {text!r} lacks {part!r}")
    for label in ("Show what runs now", "Close window"):
        expect.that(control(b, label, group="link-banner"), f"no {label} button")


def w15(suite: Suite, expect: Expect) -> None:
    two_shells(suite.host)[0].close()
    b = suite.remote(suite.local(), "gate-locked")
    need_value(wait(lambda: b.screen("ssh-dialog"), 20), "the ssh-dialog")
    b.type(PASSPHRASE)
    b.key("Return")
    need_value(wait(lambda: b.connected("gate-locked"), 20), "B connected to gate-locked")
    dialogs = sum(1 for line in b.records() if line.get("record") == "screen" and line.get("screen") == "ssh-dialog")
    lost(suite, expect, b, "gate-locked")
    time.sleep(4)
    suite.host.link_up()
    text = (
        wait(lambda: "answer" in (shown(b, "link-banner") or {}).get("text", "") and shown(b, "link-banner"), 20)
        or shown(b, "link-banner")
        or {}
    ).get("text", "")
    for part in ("Connection to gate-locked lost.", "ssh needs an answer to sign in again."):
        expect.that(part in text, f"the banner {text!r} lacks {part!r}")
    later = sum(1 for line in b.records() if line.get("record") == "screen" and line.get("screen") == "ssh-dialog")
    expect.equal("ssh-dialog lines written during the retries", later, dialogs)
    click(b, need_value(control(b, "Reconnect", group="link-banner"), "the Reconnect button"))

    def asked() -> dict | None:
        """The dialog written since the click; its first line in the record comes before its title."""
        lines = sum(1 for line in b.records() if line.get("record") == "screen" and line.get("screen") == "ssh-dialog")
        dialog = b.screen("ssh-dialog") or {}
        return dialog if lines != later and dialog.get("title") else None

    dialog = wait(asked, 20)
    expect.equal("the dialog after Reconnect", (dialog or {}).get("title"), "ssh to gate-locked asks:")


def leaves_running(suite: Suite, expect: Expect, leave: Callable[[RemoteWindow], None]) -> None:
    """W16 and W17's Disconnect: B goes with no question, the host keeps everything."""
    remote, tabs = two_shells(suite.host, running=True)
    pid = remote.pid()
    a = suite.local()
    a_tabs = a.owner.call(1, "list_tabs")["tabs"]
    b = suite.remote(a, "gate")
    need_value(wait(b.connected, 20), "B connected to gate")
    time.sleep(1)
    leave(b)
    expect.that(wait(lambda: not b.alive(), 3), "B still runs 3 s later")
    asked = [
        line
        for line in b.records()
        if line.get("record") == "screen" and any(c.get("group") == "close-question" for c in line.get("controls", []))
    ]
    expect.that(not asked, "B asked before closing")
    expect.equal("remote server pid", remote.pid(), pid)
    expect.equal("remote tabs", remote.tabs(), tabs)
    first = remote.counter(tabs[1])
    time.sleep(1.5)
    expect.that(remote.counter(tabs[1]) > first, "the remote command stopped counting")
    remote.type(tabs[1], "\x03")
    remote.close()
    expect.that(not gone(a.procs[-1].pid), "A ended")
    expect.equal("A's tabs", a.owner.call(1, "list_tabs")["tabs"], a_tabs)


def w16(suite: Suite, expect: Expect) -> None:
    leaves_running(suite, expect, lambda b: b.close_request())


def w17(suite: Suite, expect: Expect) -> None:
    def disconnect(b: RemoteWindow) -> None:
        row = palette(b, "Connect to host", "Connect to host…")
        expect.that(row, "B's palette lacks Connect to host…")
        b.key("Escape")
        click(b, need_value(control(b, "Boltty menu"), "B's Boltty menu button"))
        wanted = ["Connect to host…", "Disconnect from gate", "Stop server on gate…", "New window", "Settings"]
        items = wait(lambda: [c.get("label") for c in controls(b, "app-menu") if c.get("group") == "app-menu"], 5) or []
        expect.equal("B's app menu, in order", [label for label in items if label in wanted], wanted)
        click(b, need_value(control(b, "Disconnect from gate", "app-menu", group="app-menu"), "Disconnect from gate"))

    leaves_running(suite, expect, disconnect)


def w18(suite: Suite, expect: Expect) -> None:
    """The Stop server question, drawn as the window's close question: landmark close-question {title, text, rows}
    and main-window buttons in group close-question."""
    remote, _ = two_shells(suite.host, running=True)
    pid = remote.pid()
    before = len(remote.tabs())
    # The window that shows the two shells, then B, which gets a shell of its own: stopping ends all of them.
    first = suite.remote(suite.local(), "gate")
    need_value(wait(first.connected, 20), "the first window connected to gate")
    b = suite.remote(suite.local(), "gate")
    need_value(wait(b.connected, 20), "B connected to gate")
    need_value(wait(lambda: len(remote.tabs()) > before, 10), "a shell of B's own")
    time.sleep(1)
    count = len(remote.tabs())
    remote.close()

    def question() -> dict | None:
        line = shown(b, "close-question")
        return line if line and str(line.get("title", "")).startswith("Stop the server on gate?") else None

    def buttons() -> list[dict]:
        return [c for c in controls(b) if c.get("group") == "close-question"]

    def ask() -> dict:
        b.front()
        click(b, need_value(control(b, "Boltty menu"), "B's Boltty menu button"))
        item = wait(lambda: control(b, "Stop server on gate…", "app-menu", group="app-menu"), 5)
        click(b, need_value(item, "Stop server on gate…"))
        return need_value(wait(question, 5), "the Stop server question")

    line = ask()
    expect.equal("title", line.get("title"), f"Stop the server on gate? {count} shells end (1 with a running command)")
    expect.equal("rows", len(line.get("rows") or []), count)
    expect.equal("buttons", [c.get("label") for c in buttons()], ["Disconnect", "Keep running", "Stop server on gate"])
    keep = control(b, "Keep running", group="close-question") or {}
    focus = wait(lambda: (b.screen("main-window") or {}).get("focus") == keep.get("id"), 1)
    expect.equal(
        "the keyboard", (b.screen("main-window") or {}).get("focus") if not focus else keep.get("id"), keep.get("id")
    )
    for key in ("Escape", "Return"):
        b.key(key)
        time.sleep(1)
        expect.that(not gone(pid), f"{key} stopped the server")
        expect.that(not question(), f"{key} left the question open")
        if gone(pid):
            return
        ask()
    click(b, need_value(control(b, "Stop server on gate", group="close-question"), "the Stop button"))
    expect.that(wait(lambda: gone(pid), 5), "the server still runs 5 s after Stop server")


def w19(suite: Suite, expect: Expect) -> None:
    b = suite.remote(suite.local(), "gate-empty")
    title = "There is no boltty-server on gate-empty"
    dialog = wait(lambda: (b.screen("remote-dialog") or {}).get("title") == title and b.screen("remote-dialog"), 20)
    dialog = dialog or b.screen("remote-dialog") or {}
    expect.equal("title", dialog.get("title"), "There is no boltty-server on gate-empty")
    expect.that(str(dialog.get("text", "")).startswith(NO_SERVER), f"text: {dialog.get('text')!r}")
    labels = [c.get("label") for c in dialog.get("controls", [])]
    expect.equal("buttons", labels, ["Copy commands", "Close", "Try again"])


def w20(suite: Suite, expect: Expect) -> None:
    two_shells(suite.host)[0].close()
    folder = suite.work / "w20"
    (folder / "bin").mkdir(parents=True, exist_ok=True)
    starts = folder / "boltty-starts.jsonl"
    wrapper = folder / "bin/boltty"
    wrapper.write_text(
        "#!/usr/bin/env python3\n"
        "import json, os, sys\n"
        f"open({str(starts)!r}, 'a').write(json.dumps({{'pid': os.getpid(), 'argv': sys.argv[1:]}}) + '\\n')\n"
        f"os.execv({str(suite.app)!r}, [{str(suite.app)!r}] + sys.argv[1:])\n",
        encoding="utf-8",
    )
    wrapper.chmod(0o700)
    env = dict(suite.host.client_env(), PATH=f"{folder / 'bin'}:{suite.host.client_path}")
    boltty_on_path(env, folder / "bin")
    # No display: the status line, and no window.
    try:
        done = subprocess.run(
            [str(suite.cli), "connect", "gate"], env=env, capture_output=True, text=True, timeout=60, check=False
        )
        expect.equal("exit without a display", done.returncode, 0)
        expect.that(STATUS_LINE.fullmatch(done.stdout), f"stdout without a display: {done.stdout!r}")
    except subprocess.TimeoutExpired:
        expect.that(False, "boltty-cli connect without a display still ran after 60 s")
    expect.that(not starts.exists(), "boltty was started without a display")
    # A display: the window.
    xvfb, display = start_xvfb("1400x1000x24")
    try:
        record = folder / "b.jsonl"
        shown_env = dict(env, DISPLAY=display, BOLTTY_CONTROL_RECORD=str(record))
        cli = subprocess.Popen(
            [str(suite.cli), "connect", "gate"],
            env=shown_env,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        started = wait(lambda: starts.exists() and starts.read_text().strip(), 20)
        if not expect.that(started, "no boltty started with a display"):
            cli.kill()
            return
        pid = json.loads(started.splitlines()[0])["pid"]
        holder = type("Holder", (), {"env": shown_env, "work": folder, "pw": 1200, "ph": 800})()
        environ_ok = wait(lambda: Path(f"/proc/{pid}/environ").exists(), 5)
        b = RemoteWindow(holder, pid) if environ_ok else None
        if b:
            suite.open.append(b)
            expect.that(wait(b.connected, 20), f"B started by boltty-cli is not connected: {remote_host(b)}")
            b.close_request()
            wait(lambda: not b.alive(), 5)
        try:
            out, _ = cli.communicate(timeout=5)
        except subprocess.TimeoutExpired:
            cli.kill()
            out, _ = cli.communicate()
            expect.that(False, "boltty-cli still runs 5 s after the window closed")
        expect.equal("exit with a display", cli.returncode, 0)
        expect.equal("stdout with a display", out, "")
    finally:
        xvfb.terminate()
        xvfb.wait(10)


def boltty_on_path(env: dict, allowed: Path) -> None:
    """Stops the check unless the `boltty` that `env`'s PATH finds lies in `allowed` (the pin's programs or the
    check's own stand-in): a gate must never start a Boltty installed on the machine."""
    found = shutil.which("boltty", path=env.get("PATH", ""))
    if not found or Path(found).parent.resolve() != allowed.resolve():
        raise Fail(f"refusing to run: boltty on PATH is {found}, outside {allowed}")


def window_version(app: Path) -> str:
    """The window's own version, as `boltty --version` prints it after the program's name."""
    said = subprocess.run([str(app), "--version"], capture_output=True, text=True, timeout=10, check=False).stdout
    return said.split()[-1] if said.split() else ""


def cli_window(suite: Suite, folder: Path, *arguments: str) -> tuple[subprocess.Popen, RemoteWindow | None]:
    """`boltty-cli ARGUMENTS` with a display of its own (Xvfb) and the boltty on PATH: the cli and the window it
    started (read through the record path it was given), or None when no window came."""
    folder.mkdir(parents=True, exist_ok=True)
    # The boltty boltty-cli starts is the one on PATH: the pinned window, first.
    (folder / "bin").mkdir(exist_ok=True)
    link = folder / "bin/boltty"
    if not link.exists():
        link.symlink_to(suite.app)
    env = dict(
        suite.host.client_env(),
        BOLTTY_CONTROL_RECORD=str(folder / "b.jsonl"),
        PATH=f"{folder / 'bin'}:{suite.host.client_path}",
    )
    boltty_on_path(env, folder / "bin")
    xvfb, display = start_xvfb("1400x1000x24")
    suite.displays.append(xvfb)
    env["DISPLAY"] = display
    cli = subprocess.Popen(
        [str(suite.cli), *arguments], env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True
    )

    def started() -> int | None:
        for pid in processes_under([suite.host.client_run]):
            try:
                argv = Path(f"/proc/{pid}/cmdline").read_bytes().split(b"\0")
                environ = Path(f"/proc/{pid}/environ").read_bytes()
            except OSError:
                continue
            if b"--connect" in argv and str(folder).encode() in environ and not gone(pid):
                return pid
        return None

    pid = wait(started, 20)
    if not pid:
        try:
            out, err = cli.communicate(timeout=1)
        except subprocess.TimeoutExpired:
            cli.kill()
            out, err = cli.communicate()
        cli.said = f"exit {cli.returncode}, stdout {out[-200:]!r}, stderr {err[-300:]!r}"
        return cli, None
    holder = type("Holder", (), {"env": env, "work": folder, "pw": 1200, "ph": 800})()
    window = RemoteWindow(holder, pid)
    suite.open.append(window)
    return cli, window


def checked_tab(win: RemoteWindow) -> str | None:
    """The label of the tab the window shows: its checked tab control or side-tab row."""
    for item in controls(win):
        if item.get("kind") in ("tab", "list-row") and item.get("checked") and item.get("group") != "editor-tabs":
            return item.get("label")
    return None


def w21(suite: Suite, expect: Expect) -> None:
    remote, _ = two_shells(suite.host)
    if "build" not in [s.get("name") for s in remote.call(3, "session_list").get("sessions", [])]:
        remote.call(3, "session_new", name="build", cwd=str(suite.host.home))
    remote.close()
    # A session by name: the window shows its tab first.
    cli, b = cli_window(suite, suite.work / "w21a", "connect", "gate", "build")
    if expect.that(b, f"no window for connect gate build ({getattr(cli, 'said', '')})"):
        expect.that(wait(b.connected, 20), f"not connected: {remote_host(b)}")
        expect.equal(
            "the tab shown first", wait(lambda: checked_tab(b) == "build" and "build", 5) or checked_tab(b), "build"
        )
        b.close()
    cli.kill()
    # A session that does not exist: the window opens and says so.
    cli, b = cli_window(suite, suite.work / "w21b", "connect", "gate", "nope")
    if expect.that(b, f"no window for connect gate nope ({getattr(cli, 'said', '')})"):
        expect.that(wait(b.connected, 20), f"not connected: {remote_host(b)}")
        said = wait(
            lambda: any(
                NO_SESSION in str(line.get("text", ""))
                for line in landmark_lines(b).values()
                if line.get("box", [0, 0, 0, 0])[2] > 0
            ),
            5,
        )
        expect.that(said, f"no notice {NO_SESSION!r}")
        b.close()
    cli.kill()
    # No display, an existing session: it attaches in this terminal (connect-attach, Q3 A, 2026-12-06), so with stdin
    # not a terminal the session is found and then attach's terminal check refuses.
    env = suite.host.client_env()
    boltty_on_path(env, suite.pin_bin)
    try:
        done = subprocess.run(
            [str(suite.cli), "connect", "gate", "build"],
            env=env,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            timeout=30,
            check=False,
        )
        lines = done.stderr.split("\n")
        expect.equal(
            "'build' without a display or a terminal",
            (done.returncode, done.stdout, lines[0], len(lines) > 1 and lines[1].startswith("usage: boltty-cli")),
            (2, "", ATTACH_NEEDS_TERMINAL, True),
        )
    except subprocess.TimeoutExpired:
        expect.that(False, "connect gate build without a display still ran after 30 s")
    # Bad session names are refused before anything connects.
    for arguments, code, stderr in (
        (["connect", "gate", ""], 2, SESSION_BAD),
        (["connect", "gate", "a\x01b"], 2, SESSION_BAD),
        (["connect", "gate", "-x"], 2, SESSION_BAD),
        (["connect", "gate", "-"], 2, SESSION_BAD),
    ):
        try:
            done = subprocess.run(
                [str(suite.cli), *arguments],
                env=env,
                stdin=subprocess.DEVNULL,
                capture_output=True,
                text=True,
                timeout=30,
                check=False,
            )
            expect.equal(f"{arguments[2]!r} without a display", (done.returncode, done.stderr), (code, stderr))
        except subprocess.TimeoutExpired:
            expect.that(False, f"connect gate {arguments[2]!r} still ran after 30 s")
    # Help after the host (or after a session): connect's help, exit 0, no ssh and no window, even with a display.
    folder = suite.work / "w21-help/bin"
    folder.mkdir(parents=True, exist_ok=True)
    starts = folder.parent / "starts"
    stand_in = folder / "boltty"
    stand_in.write_text(f"#!/bin/sh\necho started >> {starts}\n", encoding="utf-8")
    stand_in.chmod(0o700)
    xvfb, display = start_xvfb("400x300x24")
    suite.displays.append(xvfb)
    shown_env = dict(env, DISPLAY=display, PATH=f"{folder}:{suite.host.client_path}")
    boltty_on_path(shown_env, folder)
    calls = len(suite.host.timed_calls(window_only=False))
    for arguments in (["connect", "gate", "--help"], ["connect", "gate", "-h"], ["connect", "gate", "build", "--help"]):
        try:
            done = subprocess.run(
                [str(suite.cli), *arguments], env=shown_env, capture_output=True, text=True, timeout=30, check=False
            )
            expect.equal(f"{' '.join(arguments)}", (done.returncode, done.stdout, done.stderr), (0, CONNECT_HELP, ""))
        except subprocess.TimeoutExpired:
            expect.that(False, f"{' '.join(arguments)} still ran after 30 s")
    expect.equal("ssh calls for help", len(suite.host.timed_calls(window_only=False)) - calls, 0)
    expect.that(not starts.exists(), "help started a window")


def w22(suite: Suite, expect: Expect) -> None:
    b = suite.remote(suite.local(), "gate-newer")
    title = "gate-newer runs a newer boltty-server"
    dialog = wait(lambda: (b.screen("remote-dialog") or {}).get("title") == title and b.screen("remote-dialog"), 20)
    dialog = dialog or b.screen("remote-dialog") or {}
    expect.equal("title", dialog.get("title"), title)
    expect.equal("text", dialog.get("text"), NEWER_TEXT.format(window_version(suite.app)))
    labels = [c.get("label") for c in dialog.get("controls", [])]
    expect.equal("buttons", labels, ["Close"])
    close = control(b, "Close", "remote-dialog") or {}
    # The dialog's first record line can come before the one that gives its button the keyboard: up to 1 s.
    focus = wait(lambda: (b.screen("remote-dialog") or {}).get("focus") == close.get("id"), 1)
    expect.equal(
        "the keyboard",
        (b.screen("remote-dialog") or {}).get("focus") if not focus else close.get("id"),
        close.get("id"),
    )
    time.sleep(2)
    expect.that(not b.connected("gate-newer"), f"a too-new server was connected to: {remote_host(b)}")
    expect.that(not shown(b, "host-chip"), "a main window for a too-new server (host-chip drawn)")


def w23(suite: Suite, expect: Expect) -> None:
    b = suite.remote(suite.local(), "gate-older")
    need_value(wait(lambda: b.connected("gate-older"), 20), "B connected to gate-older")
    banner = wait(lambda: shown(b, "link-banner"), 5) or {}
    expect.equal("the banner", banner.get("text"), OLDER_TEXT)
    expect.that(control(b, "Dismiss", group="link-banner"), "no Dismiss button")


def w24(suite: Suite, expect: Expect) -> None:
    """boltty-cli connect and a window that fails at once: stand-ins for boltty first on PATH."""
    xvfb, display = start_xvfb("400x300x24")
    suite.displays.append(xvfb)
    for case, body, code, stderr in (
        ("fails", "echo x >&2\nexit 2\n", 1, f"x\n{WINDOW_FAILED}\n"),
        ("slow", "sleep 3\n", 0, ""),
    ):
        folder = suite.work / f"w24-{case}/bin"
        folder.mkdir(parents=True, exist_ok=True)
        stand_in = folder / "boltty"
        stand_in.write_text("#!/bin/sh\n" + body, encoding="utf-8")
        stand_in.chmod(0o700)
        env = dict(suite.host.client_env(), DISPLAY=display, PATH=f"{folder}:{suite.host.client_path}")
        boltty_on_path(env, folder)
        try:
            done = subprocess.run(
                [str(suite.cli), "connect", "gate"], env=env, capture_output=True, text=True, timeout=20, check=False
            )
            expect.equal(f"a window that {case}", (done.returncode, done.stdout, done.stderr), (code, "", stderr))
        except subprocess.TimeoutExpired:
            expect.that(False, f"a window that {case}: boltty-cli still ran after 20 s")


CHECKS: list[tuple[str, str, Callable[[Suite, Expect], None]]] = [
    ("W1", "connect-entry", w1),
    ("W2", "picker-rows", w2),
    ("W3", "picker-refusals", w3),
    ("W4", "new-window", w4),
    ("W5", "host-side-tabs", w5),
    ("W6", "host-top-tabs", w6),
    ("W7", "greyed-tools", w7),
    ("W8", "hidden-answer", w8),
    ("W9", "cancel-connecting", w9),
    ("W14", "restarted-server", w14),
    ("W15", "retries-cannot-ask", w15),
    ("W16", "close-leaves-running", w16),
    ("W17", "app-menu-disconnect", w17),
    ("W18", "stop-server", w18),
    ("W19", "no-server", w19),
    ("W20", "cli-connect", w20),
    ("W21", "sessions", w21),
    ("W22", "server-too-new", w22),
    ("W23", "server-older", w23),
    ("W24", "window-fails", w24),
]
LINK = [("W10", "link-lost"), ("W11", "typing-while-down"), ("W12", "quiet-retries"), ("W13", "same-server-back")]


def main() -> int:
    parser = argparse.ArgumentParser(description="The remote window gate.")
    parser.add_argument("--app", type=Path, required=True)
    parser.add_argument("--server", type=Path)
    parser.add_argument("--cli", type=Path)
    parser.add_argument("--fault")
    parser.add_argument("--only", default="")
    parser.add_argument("--keep", action="store_true")
    args = parser.parse_args()
    if unknown := {name.strip() for name in args.only.split(",") if name.strip()} - {number for number, *_ in [*CHECKS, *LINK]}:
        parser.error(f"unknown checks: {', '.join(sorted(unknown))}")
    take_lock(Path(__file__).resolve(), sys.argv[1:])
    # A stopped run still ends what it started: SIGTERM becomes an ordinary exit, so the cleanup below runs.
    signal.signal(signal.SIGTERM, lambda number, frame: sys.exit(143))
    only = {name.strip() for name in args.only.split(",") if name.strip()}
    suite = Suite(args)
    try:
        for number, name, check in CHECKS[:9]:
            if not only or number in only:
                suite.run(number, name, check)
        if not only or only & {n for n, _ in LINK}:
            expects = {number: Expect() for number, _ in LINK}
            try:
                link_sequence(suite, expects)
            except (Fail, chrome_harness.Fail) as error:
                for item in expects.values():
                    item.problems.append(f"the sequence stopped: {error}")
            except Exception as error:  # noqa: BLE001  (a harness fault must show as such)
                for item in expects.values():
                    item.problems.append(f"HARNESS ERROR {error!r}")
            finally:
                suite.tidy()
            for number, name in LINK:
                if only and number not in only:
                    continue
                problems = expects[number].problems
                suite.results[number] = not problems
                print(
                    f"FAIL {number} {name}: {'; '.join(problems)[:900]}" if problems else f"PASS {number} {name}",
                    flush=True,
                )
        for number, name, check in CHECKS[9:]:
            if not only or number in only:
                suite.run(number, name, check)
    finally:
        suite.close()
    failed = [number for number, ok in suite.results.items() if not ok]
    if failed or not suite.results:
        print(f"{GATE}: FAIL {' '.join(failed) or 'nothing ran'}", flush=True)
        return 1
    print(f"{GATE}: PASS", flush=True)
    return 0


if __name__ == "__main__":
    sys.exit(main())
