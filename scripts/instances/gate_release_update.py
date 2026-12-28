#!/usr/bin/env python3
"""Gate for the update of a running server of an earlier release (--old-bin DIR) to this build.

Usage:
  gate_release_update.py --old-bin DIR [--runs-old-bin DIR] [--app WINDOW] [--bin DIR] [--only V1,V3]
                         [--fault NAME] [--manual-ok] [--keep]

V1 to V6 need a release before 2.7.0, whose servers do not hand over the commands started by `run` (2.6.4).

  V1  carried     the earlier release's server has a shell with a variable set, a runner session with two logged runs, a
                  session that shows a program, and one terminal of this build and one of that release attached to it.
                  update-server says "3 shells kept running."; the pid stays, the shell still has its variable, this
                  build's terminal stays attached and its keys reach the program once, the runner session is still
                  one, its old records stay and a new one follows, and the hello says this build's state format.
  V2  not-back    the same server then updated to the earlier release: exit 1, "... Nothing changed.", the same pid and
                  image, the shell, the attached terminal and a run that goes are as before, and the run's caller gets
                  its output and exit status.
  V3  runs-refused  with one run going and one waiting in `job` on the earlier release's server, update-server and server
                  restart of this build exit 1, name them ("job: 1 running, 1 waiting") and --drop-runs, and change
                  nothing: same image, both callers get their output and exit status. With no run left the update goes.
  V4  runs-dropped  the same, and update-server --drop-runs updates: the command that ran goes on to its end, the one
                  that waited never starts.
  V5  window-refuses  the same two runs, and a window of this build on that server: Update the session server from the
                  command palette puts V3's text for update-server, on one line, in the notice; Update and Restart in
                  Settings > Servers put it on the server's card, after "boltty-cli: " and with their own command. The
                  image stays, and both callers get their output and exit status.
  V6  other-window  the two runs are in a tab of one window, and Update the session server is picked in another, which
                  has a tab of its own: refused with the same text as in V5, the image stays.
  V7  runs-go-over  (--runs-old-bin DIR, a release from 2.7.0 on; MANUAL without it) that release's server has the shell, the
                  runner session with one run going, whose caller is that release's, and one waiting, whose caller is this
                  build's, and one attached terminal of each. update-server keeps the 3 shells and the pid; both
                  terminals stay attached and the first one's keys reach the program once; both callers still wait, then
                  get their own output and exit status, and each run has one record.

Planted faults (--fault): update-loses-old-runs fails V3, V5 and V6 (the update never looks); runs-not-followed and
runs-queue-dropped, which gate_runs_handover.py runs, fail V7 too.

Prints "PASS Vn name" or "FAIL Vn name: why", then "gate-release-update: PASS" (exit 0) or "... FAIL ..." (exit 1).
"""

from __future__ import annotations

import argparse
import sys
import time
from pathlib import Path
from types import SimpleNamespace

HERE = Path(__file__).resolve().parent
for _folder in (HERE, HERE.parent, HERE.parent / "sessions"):
    if str(_folder) not in sys.path:
        sys.path.insert(0, str(_folder))

import gate_attach_update as attach_gate
import gate_runs_handover as runs_gate
import instance_kit as kit
from gate_sessions_p2b import Attached
from gate_update_runs import AGENTS, same
from instance_kit import Bins, Fail, Manual, RpcConn, Sandbox, server_pid_of, until
from instances_part_b_kit import InstanceWindow

REFUSED = (
    "2 commands started by run have not ended (job: 1 running, 1 waiting). Nothing changed. "
    "Wait for them or interrupt them, then try again."
)
GIVE_UP = (
    "--drop-runs. A command that runs goes on without its result and its log record; those that wait never start."
)


class Rig(runs_gate.Rig):
    """The instance `agents` on the earlier release's server, with the sessions `sh`, `job` and `alpha`."""

    def __init__(self, sb: Sandbox, old: Path) -> None:
        super().__init__(sb)
        self.old = old
        self.program = runs_gate.installed(sb, old / "boltty-server")
        self.clients: list[Attached] = []
        self.ok("new", "-d", "-s", "sh")
        self.ok("send", "sh", "--text", "KEPT=before-the-update", "--keys", "Enter")
        got = self.cli("run", "job", "--new", "--", "sh", "-c", "echo first-run; exit 3")
        same("a run on the earlier server", (got.returncode, got.stdout), (3, "first-run\n"))
        same("another one", self.cli("run", "job", "--", "sh", "-c", "echo second-run").returncode, 0)
        recorder = sb.work / "recorder.py"
        recorder.write_text(attach_gate.RECORDER, encoding="utf-8")
        self.keys = sb.work / "keys.log"
        self.ok("new", "-d", "-s", "alpha", "--", sys.executable, str(recorder), str(self.keys), "alpha-was-here")
        until(self.keys.exists, "the recorder did not start", 5)
        self.pid = server_pid_of(self.sock)

    def attach(self, binary: Path) -> Attached:
        client = Attached(binary, [*AGENTS, "attach", "alpha"], {**self.sb.env(), "TERM": "xterm-256color"}, 24, 80)
        self.clients.append(client)
        if not client.shows("alpha-was-here"):
            raise Fail(f"attach did not show the pane: {client.screen().lines()}")
        return client

    def hello(self) -> dict[str, object]:
        with RpcConn.connect_owner(self.sock) as conn:
            return conn.call(3, "hello")

    def shell_kept(self, mark: str) -> None:
        self.ok("send", "sh", "--text", f"echo {mark}-$KEPT", "--keys", "Enter")
        until(lambda: f"{mark}-before-the-update" in self.ok("capture", "sh"), "the shell lost its variable", 5)

    def typed(self, client: Attached, text: str, want: bytes) -> None:
        client.write(text)
        until(lambda: len(self.keys.read_bytes()) >= len(want), "the attached terminal's keys did not arrive", 5)
        time.sleep(0.3)
        same("keys the program got", self.keys.read_bytes(), want)

    def close(self) -> None:
        for client in self.clients:
            client.close()
        super().close()


def updated_rig(rig: Rig) -> Attached:
    client = rig.attach(rig.sb.bins.cli)
    rig.attach(rig.old / "boltty-cli")
    runs_gate.install(rig.program, rig.sb.bins.server)
    rig.update(3)
    attach_gate.stays(client, "after the update")
    return client


def check_v1(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb, ns.old_bin)
        try:
            before = rig.hello()
            client = updated_rig(rig)
            after = rig.hello()
            same("the server's pid", (before["server_pid"], after["server_pid"]), (rig.pid, rig.pid))
            same("another image", before["image"] != after["image"], True)
            same("state_format", (before["state_format"], after["state_format"]), (7, ns.state_format))
            rig.shell_kept("after")
            rig.typed(client, "k", b"k")
            got = rig.cli("run", "job", "--", "sh", "-c", "echo third-run; exit 5")
            same("a run in the runner session", (got.returncode, got.stdout, got.stderr), (5, "third-run\n", ""))
            for text, status in (("first-run", 3), ("second-run", 0), ("third-run", 5)):
                rig.recorded(f"echo {text}", status)
        finally:
            rig.close()


def check_v2(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb, ns.old_bin)
        try:
            client = updated_rig(rig)
            image = rig.hello()["image"]
            caller = rig.call("job", "one", 6)
            rig.going("one")
            runs_gate.install(rig.program, rig.old / "boltty-server")
            got = rig.cli("update-server")
            if got.returncode != 1 or got.stdout or not got.stderr.rstrip("\n").endswith("Nothing changed."):
                raise Fail(f"an update to the earlier release: exit {got.returncode}, {got.stdout!r}, {got.stderr!r}")
            same("pid and image", (server_pid_of(rig.sock), rig.hello()["image"]), (rig.pid, image))
            rig.shell_kept("still")
            attach_gate.stays(client, "after the refused update")
            rig.typed(client, "k", b"k")
            rig.release("one")
            rig.ended(caller, "one", 6)
        finally:
            rig.close()


def check_v3(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb, ns.old_bin)
        try:
            runs_gate.install(rig.program, sb.bins.server)
            first, second = rig.two()
            image = rig.hello()["image"]
            for words in (("update-server",), ("server", "restart")):
                got = rig.cli(*words)
                command = " ".join(words)
                want = f"boltty-cli: {REFUSED}\nTo go ahead anyway: boltty-cli --instance agents {command} {GIVE_UP}\n"
                same(f"{command} with runs", (got.returncode, got.stdout, got.stderr), (1, "", want))
            same("the image", rig.hello()["image"], image)
            rig.release("one", "two")
            rig.ended(first, "one", 3)
            rig.ended(second, "two", 4)
            rig.update(3)
        finally:
            rig.close()


def check_v4(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb, ns.old_bin)
        try:
            runs_gate.install(rig.program, sb.bins.server)
            rig.two()
            got = rig.cli("update-server", "--drop-runs")
            same("update-server --drop-runs", (got.returncode, got.stderr), (0, ""))
            same("state_format", rig.hello()["state_format"], ns.state_format)
            rig.release("one", "two")
            until(lambda: "one-done" in rig.ok("capture", "job").split(), "the command that ran did not go on", 5)
            time.sleep(1)
            same("the one that waited began", (sb.work / "two.begun").exists(), False)
        finally:
            rig.close()


def said(command: str) -> str:
    """The refusal as a window shows it, on one line."""
    return f"{REFUSED} To go ahead anyway: boltty-cli --instance agents {command} {GIVE_UP}"


class Windows:
    """Windows of this build on the instance `agents`."""

    def __init__(self, sb: Sandbox) -> None:
        self.place = SimpleNamespace(
            work=sb.work, env=sb.env(), home=sb.home, app=sb.bins.boltty, config_path=sb.config_path(), windows=[]
        )

    def open(self) -> InstanceWindow:
        window = InstanceWindow(self.place, instance="agents")
        self.place.windows.append(window)
        return window

    def close(self) -> None:
        for window in self.place.windows:
            window.close()


def shown_text(window: InstanceWindow, landmark: str) -> str:
    """What `landmark` says now, of the server `agents` where it names one."""
    lines = [line for line in window.lines_of(landmark) if line.get("instance", "agents") == "agents"]
    return str(lines[0].get("text") or "") if lines else ""


def says(window: InstanceWindow, landmark: str, label: str, want: str) -> None:
    end = time.monotonic() + 10
    while shown_text(window, landmark) != want and time.monotonic() < end:
        time.sleep(0.1)
    same(label, shown_text(window, landmark), want)


def picks_update(window: InstanceWindow) -> None:
    name = "Update the session server"
    row = next((row for row in window.open_palette(name) if row.get("label") == name), None)
    if row is None:
        raise Fail(f"the palette has no {name!r}")
    window.click_control(row)


def check_v5(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb, ns.old_bin)
        windows = Windows(sb)
        try:
            runs_gate.install(rig.program, sb.bins.server)
            first, second = rig.two()
            image = rig.hello()["image"]
            window = windows.open()
            picks_update(window)
            says(window, "notice", "the notice", said("update-server"))
            window.open_settings("Servers")
            for button, command in (("Update", "update-server"), ("Restart", "server restart")):
                control = window.scroll_settings_to_control(button, group="instance-card:agents")
                if control is None:
                    raise Fail(f"the card of agents has no {button}")
                window.click_control(control)
                says(window, "server-card-note", f"the card after {button}", f"boltty-cli: {said(command)}")
            same("the image", rig.hello()["image"], image)
            rig.release("one", "two")
            rig.ended(first, "one", 3)
            rig.ended(second, "two", 4)
        finally:
            windows.close()
            rig.close()


def check_v6(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb, ns.old_bin)
        windows = Windows(sb)
        try:
            runs_gate.install(rig.program, sb.bins.server)
            first, second = rig.two()
            image = rig.hello()["image"]
            # The first window takes the sessions that are in none; the second begins with a tab of its own.
            windows.open()
            other = windows.open()
            with RpcConn.connect_owner(rig.sock) as conn:
                groups = conn.call(3, "windows_list")["windows"]
            same("tabs of the two windows", sorted(len(group["tabs"]) for group in groups), [1, 3])
            picks_update(other)
            says(other, "notice", "the notice", said("update-server"))
            same("the image", rig.hello()["image"], image)
            rig.release("one", "two")
            rig.ended(first, "one", 3)
            rig.ended(second, "two", 4)
        finally:
            windows.close()
            rig.close()


def check_v7(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    if ns.runs_old_bin is None:
        raise Manual("needs --runs-old-bin DIR, the programs of a release from 2.7.0 on")
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb, ns.runs_old_bin)
        try:
            script = rig.script("one", 3)
            first = rig.start("run", "job", "--", "sh", "-c", script, binary=rig.old / "boltty-cli")
            rig.going("one")
            second = rig.start("run", "job", "--", "sh", "-c", rig.script("two", 4))
            rig.waiting("job")
            before = rig.hello()
            clients = [rig.attach(sb.bins.cli), rig.attach(rig.old / "boltty-cli")]
            runs_gate.install(rig.program, sb.bins.server)
            rig.update(3)
            after = rig.hello()
            same("the server's pid", (before["server_pid"], after["server_pid"]), (rig.pid, rig.pid))
            same("another image", before["image"] != after["image"], True)
            for client, whose in zip(clients, ("this build's", "the earlier release's"), strict=True):
                attach_gate.stays(client, f"{whose} terminal after the update")
            rig.typed(clients[0], "k", b"k")
            rig.shell_kept("after")
            same("the callers still wait", (first.poll(), second.poll()), (None, None))
            rig.release("one", "two")
            rig.ended(first, "one", 3)
            rig.ended(second, "two", 4)
            rig.recorded("echo one-done", 3)
            rig.recorded("echo two-done", 4)
        finally:
            rig.close()


CHECKS = [
    ("V1", "carried", check_v1),
    ("V2", "not-back", check_v2),
    ("V3", "runs-refused", check_v3),
    ("V4", "runs-dropped", check_v4),
    ("V5", "window-refuses", check_v5),
    ("V6", "other-window", check_v6),
    ("V7", "runs-go-over", check_v7),
]


def _extra_args(parser: argparse.ArgumentParser) -> None:
    parser.add_argument("--old-bin", type=Path, required=True, help="the earlier release's programs")
    parser.add_argument("--runs-old-bin", type=Path, help="V7: the programs of a release from 2.7.0 on")
    parser.add_argument("--state-format", type=int, default=10, help="the state format of the build under test")

# fault -> the checks it must fail, as the header says (gate-final.sh reads this map).
FAULTS = {
    "update-loses-old-runs": ("V3", "V5", "V6"),
}


def main() -> int:
    parser = kit.make_arg_parser("Gate for an update from an earlier release", extra=_extra_args)
    ns = parser.parse_args()
    return kit.run_suite("gate-release-update", "BOLTTY_RELEASE_UPDATE_WORK", "boltty-release-up-", CHECKS, ns)


if __name__ == "__main__":
    sys.exit(main())
