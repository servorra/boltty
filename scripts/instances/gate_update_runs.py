#!/usr/bin/env python3
"""Gate: a session server update never loses a command that `boltty-cli run` started (U6 to U9, U11).

Usage:
  gate_update_runs.py [--app WINDOW] [--bin DIR] [--only U6,U9] [--fault NAME] [--manual-ok] [--keep]

What an update leaves alone, ends as asked or waits for. Commands that go or wait through an update are checked by
gate_runs_handover.py. Every check runs inside a private sandbox (HOME, XDG folders, runtime folder) and never touches
the user's own server.

Checks, expected results fixed before the build:
  U6  others-do-not-hold    a shell session with a command going, a session started as `new -- sleep`, and runner
                            sessions whose runs ended: the update goes ahead, exit 0, `3 shells kept running.`, and
                            all three programs' sessions are still there.
  U7  end-shells-goes-ahead `update-server --end-shells` with a run going ends the shells as asked: exit 0,
                            `Its shells were ended.`, and the run's caller does not exit 0.
  U8  interrupted-is-over   a run interrupted with `send --keys C-c` has ended (130): the update goes ahead.
  U9  no-run-unrecorded     runs started one after another while updates are asked for without a pause, until 5
                            updates went through: every command that ran has exactly one record in commands.log, with
                            its own status, and every caller that exits as its command did got that command's output.
  U11 readers-not-cut       a run printed 3 MB and ended; a caller has read the first part of it when `update-server`
                            is asked for, and reads the rest with pauses of 0.1 s: it gets all of it, and then the
                            update goes ahead, exit 0. A caller that stops reading half way holds it back for no more
                            than 5 s.

Planted faults (BOLTTY_CONTROL_FAULT), each failing the checks named:
  run-record-twice          U9 (the old and the new server both write a run's record)
  update-cuts-readers       U11 (an update does not wait for a caller still reading its output)

Prints "PASS Un name", "FAIL Un name: why" or "MANUAL Un name: why" per check, then "gate-update-runs: PASS"
(exit 0) or "gate-update-runs: FAIL ..." (exit 1).
"""

from __future__ import annotations

import argparse
import base64
import concurrent.futures
import re
import shlex
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import instance_kit as kit
from instance_kit import Bins, Fail, RpcConn, Sandbox, until

AGENTS = ("--instance", "agents")
UPDATED = re.compile(r"The session server runs \S+\. (\d+) shells? kept running\.\n")
RACE_UPDATES = 5
# About 3 MB, which a caller reads in three parts (U11).
READ_LINES = 430_000
RACE_SECONDS = 40.0


def same(label: str, got: object, want: object) -> None:
    if got != want:
        raise Fail(f"{label}: got {got!r}, want {want!r}")


class Rig:
    """A private Light instance `agents` that logs, with runs that go until the gate lets them end."""

    def __init__(self, sb: Sandbox) -> None:
        self.sb = sb
        sb.write_config({}, instances=[{"name": "agents", "profile": "light", "log": "commands_and_output"}])
        self.sock = sb.socket_path("agents")
        self.callers: list[subprocess.Popen[str]] = []

    def cli(self, *args: str, **kwargs: object) -> subprocess.CompletedProcess[str]:
        return self.sb.cli(*AGENTS, *args, **kwargs)  # type: ignore[arg-type]

    def script(self, name: str, status: int) -> str:
        """Prints NAME-begun, waits for the gate's go-ahead, prints NAME-done and exits with `status`."""
        begun, go = (shlex.quote(str(self.sb.work / f"{name}.{end}")) for end in ("begun", "go"))
        return (
            f"echo {name}-begun; touch {begun}; while [ ! -e {go} ]; do sleep 0.02; done; "
            f"echo {name}-done; exit {status}"
        )

    def release(self, *names: str) -> None:
        for name in names:
            (self.sb.work / f"{name}.go").touch()

    def call(self, session: str, name: str, status: int, instance: tuple[str, ...] = AGENTS) -> subprocess.Popen[str]:
        """A caller of its own that waits for its run in `session`."""
        caller = subprocess.Popen(
            [str(self.sb.bins.cli), *instance, "run", session, "--new", "--", "sh", "-c", self.script(name, status)],
            env=self.sb.env(),
            cwd=self.sb.home,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        self.callers.append(caller)
        return caller

    def going(self, name: str) -> None:
        until((self.sb.work / f"{name}.begun").exists, f"the run {name} did not begin", 5)

    def waiting(self, session: str) -> None:
        """Until the newest run of `session` waits its turn."""
        with RpcConn.connect_owner(self.sock) as conn:
            until(lambda: conn.call(3, "run_wait", session=session).get("queued"), f"no run waits in {session}", 5)

    def two(self) -> tuple[subprocess.Popen[str], subprocess.Popen[str]]:
        """One run going and one waiting in `job`."""
        first = self.call("job", "one", 3)
        self.going("one")
        second = self.call("job", "two", 4)
        self.waiting("job")
        return first, second

    def ended(self, caller: subprocess.Popen[str], name: str, status: int) -> None:
        out, err = caller.communicate(timeout=10)
        same(f"the caller of {name}", (caller.returncode, out, err), (status, f"{name}-begun\n{name}-done\n", ""))

    def log(self) -> str:
        folder = self.sb.logs_folder("agents")
        return "".join(path.read_text(encoding="utf-8") for path in sorted(folder.glob("*/commands.log*")))


def updated(result: subprocess.CompletedProcess[str], shells: int, label: str) -> None:
    found = UPDATED.fullmatch(result.stdout)
    if result.returncode != 0 or not found or int(found[1]) != shells:
        raise Fail(f"{label}: exit {result.returncode}, {result.stdout!r}, {result.stderr!r}; want {shells} kept")


def check_u6(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        begun = sb.work / "shell.begun"
        same("new shell", rig.cli("new", "-d", "-s", "shell").returncode, 0)
        same("send", rig.cli("send", "shell", "--text", f"touch {begun}; sleep 50", "--keys", "Enter").returncode, 0)
        until(begun.exists, "the shell ran nothing", 5)
        same("new -- sleep", rig.cli("new", "-d", "-s", "program", "--", "sleep", "50").returncode, 0)
        same("a run that ended", rig.cli("run", "job", "--new", "--", "sh", "-c", "exit 5").returncode, 5)
        updated(rig.cli("update-server"), 3, "update-server")
        same("sessions", rig.cli("ls").stdout, "shell\nprogram\njob\n")
        after = rig.cli("run", "job", "--", "echo", "after")
        same("a run after the update", (after.returncode, after.stdout), (0, "after\n"))


def check_u7(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        caller = rig.call("job", "one", 0)
        rig.going("one")
        got = rig.cli("update-server", "--end-shells")
        if got.returncode != 0 or not got.stdout.endswith("Its shells were ended.\n"):
            raise Fail(f"update-server --end-shells: exit {got.returncode}, {got.stdout!r}, {got.stderr!r}")
        caller.communicate(timeout=10)
        if caller.returncode == 0:
            raise Fail("the caller of an ended run exited 0")


def check_u8(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        caller = rig.call("job", "one", 0)
        rig.going("one")
        same("send C-c", rig.cli("send", "job", "--keys", "C-c").returncode, 0)
        caller.communicate(timeout=10)
        same("the interrupted run", caller.returncode, 130)
        updated(rig.cli("update-server"), 1, "update-server")


def check_u9(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """Whatever the timing, a command that ran is recorded with its own status."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        same("first run", rig.cli("run", "job", "--new", "--", "true").returncode, 0)
        stop = False
        results: list[tuple[int, subprocess.CompletedProcess[str]]] = []

        def runs() -> None:
            number = 0
            while not stop:
                number += 1
                mark = shlex.quote(str(sb.work / f"ran-{number}"))
                script = f"touch {mark}; sleep 0.03; echo out-{number}-; exit {number % 7 + 1}"
                results.append((number, rig.cli("run", "job", "--", "sh", "-c", script)))
                time.sleep(0.03)

        done = 0
        deadline = time.monotonic() + RACE_SECONDS
        with concurrent.futures.ThreadPoolExecutor(1) as pool:
            loop = pool.submit(runs)
            try:
                while done < RACE_UPDATES and time.monotonic() < deadline:
                    done += rig.cli("update-server").returncode == 0
            finally:
                stop = True
            loop.result(timeout=30)
        if done < RACE_UPDATES:
            raise Fail(f"only {done} updates went through between runs in {RACE_SECONDS:.0f} s")
        ran = [number for number, _ in results if (sb.work / f"ran-{number}").exists()]
        wrong: list[str] = []

        def recorded() -> bool:
            wrong.clear()
            records = rig.log().split("\n== 20")
            for number in ran:
                own = [record for record in records if f"echo out-{number}-;" in record]
                if len(own) != 1 or f"== exit {number % 7 + 1} in" not in own[0]:
                    wrong.append(f"run {number}: {len(own)} records")
            return not wrong

        end = time.monotonic() + 5
        while not recorded() and time.monotonic() < end:
            time.sleep(0.2)
        if wrong:
            raise Fail(f"{len(wrong)} of {len(ran)} commands that ran are not recorded right: {'; '.join(wrong[:4])}")
        for number, result in results:
            if result.returncode == number % 7 + 1 and result.returncode != 1:
                same(f"output of run {number}", result.stdout, f"out-{number}-\n")


def check_u11(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """The caller of a run that ended may still be reading the output, part by part."""
    output = "".join(f"{number}\n" for number in range(1, READ_LINES + 1)).encode()
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        same("first run", rig.cli("run", "job", "--new", "--", "true").returncode, 0)

        def ended_run(conn: RpcConn) -> str:
            argv = ["seq", str(READ_LINES)]
            run = conn.call(3, "run_start", session="job", cwd=str(sb.home), argv=argv, env={})["run"]
            until(lambda: conn.call(3, "run_wait", session="job", run=run).get("done"), "seq did not end", 20)
            return str(run)

        def part(conn: RpcConn, run: str, offset: int) -> tuple[bytes, int]:
            """The output from `offset` on, at most 1 MiB, and how much there is in all."""
            page = conn.call(3, "run_output", session="job", run=run, offset=offset, limit=1 << 20)
            return base64.b64decode(page["data"]), int(page["total"])

        with concurrent.futures.ThreadPoolExecutor(1) as pool:
            with RpcConn.connect_owner(rig.sock) as conn:
                run = ended_run(conn)
                read, total = part(conn, run, 0)
                update = pool.submit(rig.cli, "update-server")
                parts = 1
                while len(read) < total:
                    # An update waits 1 s for a caller in all.
                    time.sleep(0.1)
                    try:
                        more, _ = part(conn, run, len(read))
                    except (Fail, OSError) as cut:
                        raise Fail(f"the caller was cut off after {parts} parts: {cut}") from cut
                    if not more:
                        break
                    read += more
                    parts += 1
                if parts < 3 or read.replace(b"\r\n", b"\n") != output:
                    raise Fail(f"the caller read {len(read)} bytes in {parts} parts, want {len(output)} in 3 or more")
                updated(update.result(timeout=20), 1, "update-server while a caller reads")
            with RpcConn.connect_owner(rig.sock) as conn:
                part(conn, ended_run(conn), 0)
                begun = time.monotonic()
                updated(rig.cli("update-server"), 1, "update-server with a caller that stopped reading")
                if (took := time.monotonic() - begun) > 5:
                    raise Fail(f"a caller that stopped reading held the update back for {took:.1f} s")


CHECKS = [
    ("U6", "others-do-not-hold", check_u6),
    ("U7", "end-shells-goes-ahead", check_u7),
    ("U8", "interrupted-is-over", check_u8),
    ("U9", "no-run-unrecorded", check_u9),
    ("U11", "readers-not-cut", check_u11),
]

# fault -> the checks it must fail, as the header says (gate-final.sh reads this map).
FAULTS = {
    "run-record-twice": ("U9",),
    "update-cuts-readers": ("U11",),
}


def main() -> int:
    ns = kit.make_arg_parser("Gate for updates beside commands started by run").parse_args()
    return kit.run_suite("gate-update-runs", "BOLTTY_UPDATE_RUNS_WORK", "boltty-update-runs-", CHECKS, ns)


if __name__ == "__main__":
    sys.exit(main())
