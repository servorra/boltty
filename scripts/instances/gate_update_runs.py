#!/usr/bin/env python3
"""Gate: a session server update never loses a command that `boltty-cli run` started (U1 to U11).

Usage:
  gate_update_runs.py [--app WINDOW] [--bin DIR] [--old-bin DIR] [--only U1,U3] [--fault NAME]
                      [--manual-ok] [--keep]

While commands started by `run` go or wait, an update that keeps the shells is refused and changes nothing. Every
check runs inside a private sandbox (HOME, XDG folders, runtime folder) and never touches the user's own server.

The refusal is the server's own (`update_server` answers code `update_refused`), so every way to ask gets it: the
commands `update-server` and `server restart`, a window's button, a unit's reload and older clients. Its message:

  1 command started by run has not ended (job: 1 running). Nothing changed. Wait for it or interrupt it, then try
  again.
  2 commands started by run have not ended (job: 1 running, 1 waiting). Nothing changed. Wait for them or interrupt
  them, then try again.

each on one line; with several sessions `(a: 1 running, 1 waiting; b: 1 running)`.

Sessions come in tab order under their present names; one with no command going or waiting is not named, and
neither is a count of 0.

Checks, expected results fixed before the build:
  U1  update-refused        one run going and one waiting in `job`: `update-server` exits 1, prints nothing on
                            standard output and exactly `boltty-cli: ` and the message on standard error; the server
                            process is the same and was not replaced. Both callers then get their own output and
                            status (3 and 4), commands.log holds one record of each, and the same update now exits 0.
  U2  restart-refused       the same two runs: `server restart` exits 1 with the message and, as its second line,
                            `To end the shells and start afresh: boltty-cli --instance agents server reset`.
  U3  refused-by-server     one run going on `main`: the v3 operation `update_server` answers `update_refused` with
                            the exact message, and the same connection still answers.
  U4  sessions-named        `a` (one going, one waiting), `idle` (a run that ended) and `b`, renamed to `b2` while
                            its run goes: the message names a and b2, not idle.
  U5  caller-gone           a run whose caller was killed, and one started with `--no-wait`, still hold the update
                            back; `run --result` then gives each its output and status.
  U6  others-do-not-hold    a shell session with a command going, a session started as `new -- sleep`, and runner
                            sessions whose runs ended: the update goes ahead, exit 0, `3 shells kept running.`, and
                            all three programs' sessions are still there.
  U7  end-shells-goes-ahead `update-server --end-shells` with a run going ends the shells as asked: exit 0,
                            `Its shells were ended.`, and the run's caller does not exit 0.
  U8  interrupted-is-over   a run interrupted with `send --keys C-c` has ended (130): the update goes ahead.
  U9  no-run-unrecorded     runs started one after another while updates are asked for without a pause, until 5
                            updates went through: every command that ran has exactly one record in commands.log, with
                            its own status, and every caller that exits as its command did got that command's output.
  U10 old-client            (--old-bin DIR, an earlier release; MANUAL without it) that release's `boltty-cli
                            update-server` is refused by this server with the same line.
  U11 readers-not-cut       a run printed 3 MB and ended; a caller has read the first part of it when `update-server`
                            is asked for, and reads the rest with pauses of 0.1 s: it gets all of it, and then the
                            update goes ahead, exit 0. A caller that stops reading half way holds it back for no more
                            than 5 s.

Planted faults (BOLTTY_CONTROL_FAULT), each failing the checks named:
  update-ignores-runs       U1 to U5, U9, U10, U11 (the update goes ahead, as before)
  update-counts-ended-runs  U1, U4, U6, U8, U9, U11 (a run that ended still counts as going)
  update-forgets-waiting    U1, U2, U4 (only runs going are counted)
  run-start-during-update   U9 (a run asked for while the server is replaced is taken and then lost)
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
from instance_kit import Bins, Fail, Manual, RpcConn, Sandbox, server_pid_of, until

AGENTS = ("--instance", "agents")
RESET_HINT = "To end the shells and start afresh: boltty-cli --instance agents server reset"
UPDATED = re.compile(r"The session server runs \S+\. (\d+) shells? kept running\.\n")
RACE_UPDATES = 5
# About 3 MB, which a caller reads in three parts (U11).
READ_LINES = 430_000
RACE_SECONDS = 40.0


def message(total: int, sessions: str) -> str:
    """The refusal for `total` commands in `sessions`, as the server words it."""
    what = "1 command started by run has" if total == 1 else f"{total} commands started by run have"
    them = "it" if total == 1 else "them"
    return f"{what} not ended ({sessions}). Nothing changed. Wait for {them} or interrupt {them}, then try again."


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


def replaced(pid: int) -> bool:
    """Whether the server process took over from an earlier image of itself."""
    return b"--take-over" in Path(f"/proc/{pid}/cmdline").read_bytes()


def updated(result: subprocess.CompletedProcess[str], shells: int, label: str) -> None:
    found = UPDATED.fullmatch(result.stdout)
    if result.returncode != 0 or not found or int(found[1]) != shells:
        raise Fail(f"{label}: exit {result.returncode}, {result.stdout!r}, {result.stderr!r}; want {shells} kept")


def check_u1(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        first, second = rig.two()
        pid = server_pid_of(rig.sock)
        got = rig.cli("update-server")
        want = f"boltty-cli: {message(2, 'job: 1 running, 1 waiting')}\n"
        same("update-server", (got.returncode, got.stdout, got.stderr), (1, "", want))
        same("server pid", server_pid_of(rig.sock), pid)
        same("server replaced", replaced(pid), False)
        rig.release("one", "two")
        rig.ended(first, "one", 3)
        rig.ended(second, "two", 4)
        until(lambda: "== exit 4 in" in rig.log(), "no record of the second run in commands.log", 5)
        text = rig.log()
        same("records of exit 3 and 4", (text.count("== exit 3 in"), text.count("== exit 4 in")), (1, 1))
        updated(rig.cli("update-server"), 1, "update-server once both ended")


def check_u2(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        first, second = rig.two()
        pid = server_pid_of(rig.sock)
        got = rig.cli("server", "restart")
        want = f"boltty-cli: {message(2, 'job: 1 running, 1 waiting')}\n{RESET_HINT}\n"
        same("server restart", (got.returncode, got.stdout, got.stderr), (1, "", want))
        same("server pid and replaced", (server_pid_of(rig.sock), replaced(pid)), (pid, False))
        rig.release("one", "two")
        rig.ended(first, "one", 3)
        rig.ended(second, "two", 4)


def check_u3(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        caller = rig.call("job", "one", 3, instance=())
        rig.going("one")
        with RpcConn.connect_owner(sb.socket_path("main")) as conn:
            reply = conn.raw_call(3, "update_server")
            error = reply.get("error") or {}
            same(
                "update_server",
                (reply.get("ok"), error.get("code"), error.get("message")),
                (False, "update_refused", message(1, "job: 1 running")),
            )
            same("the same connection", bool(conn.call(3, "hello").get("server_pid")), True)
        rig.release("one")
        rig.ended(caller, "one", 3)


def check_u4(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        rig.call("a", "one", 0)
        rig.going("one")
        same("the idle session's run", rig.cli("run", "idle", "--new", "--", "true").returncode, 0)
        rig.call("b", "three", 0)
        rig.going("three")
        rig.call("a", "two", 0)
        rig.waiting("a")
        same("rename b b2", rig.cli("rename", "b", "b2").returncode, 0)
        got = rig.cli("update-server")
        want = f"boltty-cli: {message(3, 'a: 1 running, 1 waiting; b2: 1 running')}\n"
        same("update-server", (got.returncode, got.stdout, got.stderr), (1, "", want))
        rig.release("one", "two", "three")


def check_u5(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        caller = rig.call("job", "one", 3)
        rig.going("one")
        caller.kill()
        caller.wait(5)
        quiet = rig.cli("run", "other", "--new", "--no-wait", "--", "sh", "-c", rig.script("two", 4))
        same("run --no-wait", quiet.returncode, 0)
        rig.going("two")
        got = rig.cli("update-server")
        want = f"boltty-cli: {message(2, 'job: 1 running; other: 1 running')}\n"
        same("update-server", (got.returncode, got.stdout, got.stderr), (1, "", want))
        rig.release("one", "two")
        for session, name, status in (("job", "one", 3), ("other", "two", 4)):
            result = rig.cli("run", "--result", session)
            same(f"--result {session}", (result.returncode, result.stdout), (status, f"{name}-begun\n{name}-done\n"))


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
    """A run that ended no longer counts, but its caller may still be reading the output, part by part."""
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


def check_u10(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    if ns.old_bin is None:
        raise Manual("needs --old-bin DIR, an earlier release's programs")
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        caller = rig.call("job", "one", 3)
        rig.going("one")
        got = rig.cli("update-server", binary=ns.old_bin / "boltty-cli")
        want = f"boltty-cli: {message(1, 'job: 1 running')}\n"
        same("the older update-server", (got.returncode, got.stdout, got.stderr), (1, "", want))
        rig.release("one")
        rig.ended(caller, "one", 3)


CHECKS = [
    ("U1", "update-refused", check_u1),
    ("U2", "restart-refused", check_u2),
    ("U3", "refused-by-server", check_u3),
    ("U4", "sessions-named", check_u4),
    ("U5", "caller-gone", check_u5),
    ("U6", "others-do-not-hold", check_u6),
    ("U7", "end-shells-goes-ahead", check_u7),
    ("U8", "interrupted-is-over", check_u8),
    ("U9", "no-run-unrecorded", check_u9),
    ("U10", "old-client", check_u10),
    ("U11", "readers-not-cut", check_u11),
]


def _extra_args(parser: argparse.ArgumentParser) -> None:
    parser.add_argument("--old-bin", type=Path, help="U10: a folder with an earlier release's boltty-cli")


def main() -> int:
    parser = kit.make_arg_parser("Gate for updates while commands started by run go or wait", extra=_extra_args)
    ns = parser.parse_args()
    return kit.run_suite("gate-update-runs", "BOLTTY_UPDATE_RUNS_WORK", "boltty-update-runs-", CHECKS, ns)


if __name__ == "__main__":
    sys.exit(main())
