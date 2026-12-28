#!/usr/bin/env python3
"""Gate: commands started by `boltty-cli run`, and those still waiting, go on through a server update (H1 to H18).

Usage:
  gate_runs_handover.py [--app WINDOW] [--bin DIR] [--old-bin DIR] [--only H1,H3] [--fault NAME]
                        [--manual-ok] [--keep]

`update-server` and `server restart` do not wait for runs. The command that goes keeps going, the waiting ones follow
in their order, each has one record in commands.log, and every caller gets its command's output and status as if
nothing had happened: it connects again, for up to 10 s, to the same server process and asks by the run's id. When
that process is gone, or knows nothing of the run since its shells were ended, the caller exits 1 with

  boltty-cli: the session server went away; whether the command ended is not known

and never starts its command again. A `run_start` carries a `key` (1 to 64 letters, digits or dashes) that the caller
makes up; a key the server has seen gives the run it already has. A session holds at most 256 waiting runs and 16 MiB
of waiting commands (their words, each with one byte more). Every check runs inside a private sandbox (HOME, XDG
folders, runtime folder) and never touches the user's own server.

Checks, expected results fixed before the build:
  H1  goes-on            one run going, one waiting, two updates: each exits 0; the callers then get their own output
                         and status (3 and 4); commands.log has one record of each.
  H2  output-once        three updates while a run prints 10,000 numbered lines: its caller prints each once, in
                         order, and exits 6.
  H3  queue-order        a blocked run with three waiting in `a`, one with two waiting in `b`, an update: b's run in
                         their order while a is still blocked, then a's in theirs.
  H4  ends-meanwhile     runs of 0 to 100 ms one after another during 30 updates: every caller gets its own output and
                         status, every command ran once and has one record.
  H5  starts-meanwhile   the same with three callers at a time in three sessions, each starting run after run.
  H6  key                `run_start` twice with one key: one run, also with an update between; another key: another
                         run; a key of 65 characters: refused, nothing runs.
  H7  results-kept       17 runs, an update: `run --result` gives the last 16 as they were; the first: exit 1, `boltty-cli:
                         no run ID in session job`.
  H8  timeout            `run -t 2`, an update after 1 s: exit 124 after 2 s (at most 1.5 s more), with the note and
                         the id; `--result` with it gives the output and status later.
  H9  rename-interrupt   the session renamed right after the update: the caller still gets its result; a run interrupted
                         after an update ends with 130.
  H10 masked             a secret printed half before and half after an update is in no output, result or log.
  H11 variables          a waiting run with a variable set has it after the update; the value is in no file meanwhile.
  H12 update-fails       the new program refuses the state: `update-server` exits 1 with `Nothing changed.`; the run,
                         the waiting one, their callers and new runs go on.
  H13 server-killed      the server is killed and another starts on the same socket: within 12 s the callers exit 1 with
                         the line above; the command that went ran once, the waiting one never.
  H14 shells-ended       `update-server --end-shells` with a run going: within 12 s its caller has what the command
                         printed and 129 (it was hung up), or exits 1 with the line above.
  H15 limits             the 257th waiting run, and the one that passes 16 MiB: exit 1 (the socket: an error), nothing
                         queued; an update with either queue full exits 0 and every waiting command then runs, in order.
  H16 old-and-new        (--old-bin DIR, an earlier release; MANUAL without it) `run` works on that release's server;
                         updated to this one, its runner session still is one; this server with a run going, updated to
                         that release: exit 1, `Nothing changed.`, and the run's caller gets its result.
  H17 old-client         (--old-bin DIR) that release's caller ends when the server updates, as before; its command goes
                         on and has its record.
  H18 taken-is-run       runs asked for on the socket without a pause, every 10 ms, during 10 updates: each one the server
                         took (it gave an id) runs exactly once; one it refused with server_updating never runs.
  H19 cut-anywhere       `run` through a go-between that closes the connection once instead of passing on the caller's
                         1st, 2nd, 3rd ... request, as an update that comes just then does, until a call has fewer
                         requests than that: every call gives the command's output and status, and it ran once.

Planted faults (BOLTTY_CONTROL_FAULT), each failing at least the checks named:
  runs-queue-dropped       H1, H3, H15 (waiting runs are not handed over)
  runs-not-followed        H1, H4 (the new server does not wait for the run that goes)
  run-record-twice         H1, H4 (the old and the new server both write a run's record)
  run-asked-again-blindly  H6 (a key seen before starts another run)
  run-output-from-start    H2 (a caller that asks again gets the output from its start once more)
  run-follows-any-server   H13 (the caller takes any server that answers)
  run-env-on-disk          H11 (the state is also written to a file)
  runs-limit-ignored       H15
  run-start-during-update  H18, and H5 when a run happens to start in the gap (a run asked for while the server is
                           replaced is taken and then lost)

Prints "PASS Hn name", "FAIL Hn name: why" or "MANUAL Hn name: why" per check, then "gate-runs-handover: PASS"
(exit 0) or "gate-runs-handover: FAIL ..." (exit 1).
"""

from __future__ import annotations

import argparse
import concurrent.futures
import contextlib
import hashlib
import json
import os
import re
import secrets
import shlex
import shutil
import signal
import socket
import subprocess
import sys
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import gate_update_runs
import instance_kit as kit
from gate_update_runs import AGENTS, same, updated
from instance_kit import Bins, Fail, Manual, RpcConn, Sandbox, server_pid_of, until

AWAY = "boltty-cli: the session server went away; whether the command ended is not known\n"
ID_LINE = re.compile(r"(\S+)\n")
UPDATES = 30
RACE_SECONDS = 60.0
QUEUE_RUNS = 256
QUEUE_BYTES = 16 * 1024 * 1024
# An installed program that does not take the state over.
REFUSING_SERVER = "#!/bin/sh\nexit 1\n"


class Rig(gate_update_runs.Rig):
    """The private Light instance `agents`, and callers of any release."""

    def start(self, *args: str, binary: Path | None = None) -> subprocess.Popen[str]:
        caller = subprocess.Popen(
            [str(binary or self.sb.bins.cli), *AGENTS, *args],
            env=self.sb.env(),
            cwd=self.sb.home,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        self.callers.append(caller)
        return caller

    def ok(self, *args: str) -> str:
        got = self.cli(*args)
        same(f"{shlex.join(args)[:60]}: exit and errors", (got.returncode, got.stderr), (0, ""))
        return got.stdout

    def update(self, shells: int = 1) -> None:
        updated(self.cli("update-server"), shells, "update-server")

    def queued(self, session: str, script: str) -> str:
        """Starts `script` with --no-wait and gives the run's id."""
        got = self.cli("run", session, "--new", "--no-wait", "--", "sh", "-c", script)
        found = ID_LINE.fullmatch(got.stderr)
        if got.returncode != 0 or got.stdout or not found:
            raise Fail(f"run --no-wait: exit {got.returncode}, {got.stdout!r}, {got.stderr!r}")
        return found[1]

    def result(self, session: str, run: str, output: str, status: int) -> None:
        got = self.cli("run", "--result", session, run)
        same(f"--result {session} {run}", (got.returncode, got.stdout, got.stderr), (status, output, ""))

    def records(self, text: str) -> list[str]:
        """The records in commands.log whose command has `text`."""
        return [record for record in self.log().split("\n== 20") if text in record]

    def recorded(self, text: str, status: int) -> None:
        until(lambda: self.records(text), f"no record of {text!r} in commands.log", 5)
        time.sleep(0.3)
        found = self.records(text)
        same(f"records of {text!r}", [f"== exit {status} in" in record for record in found], [True])

    def close(self) -> None:
        for caller in self.callers:
            if caller.poll() is None:
                caller.kill()
            caller.communicate()


def lines_of(path: Path) -> list[str]:
    return path.read_text(encoding="utf-8").split() if path.exists() else []


def installed(sb: Sandbox, server: Path) -> Path:
    """A private copy of `server`, started as the instance's server, that a check can replace."""
    path = kit.private_dir(sb.work / "installed") / "boltty-server"
    shutil.copy2(server, path)
    sb.start_server(instance="agents", binary=path)
    return path


def install(path: Path, server: Path | str) -> None:
    """Puts another program, or a script's text, in place of the installed one."""
    path.unlink()
    if isinstance(server, Path):
        shutil.copy2(server, path)
    else:
        path.write_text(server, encoding="utf-8")
        path.chmod(0o755)


def check_h1(rig: Rig, _ns: argparse.Namespace) -> None:
    first, second = rig.two()
    rig.update()
    rig.update()
    same("callers after two updates", (first.poll(), second.poll()), (None, None))
    rig.release("one", "two")
    rig.ended(first, "one", 3)
    rig.ended(second, "two", 4)
    rig.recorded("echo one-done", 3)
    rig.recorded("echo two-done", 4)


def check_h2(rig: Rig, _ns: argparse.Namespace) -> None:
    go = [rig.sb.work / f"go-{number}" for number in range(3)]
    script = "seq 1 2500; "
    for number, path in enumerate(go, 1):
        script += f"while [ ! -e {shlex.quote(str(path))} ]; do sleep 0.01; done; "
        script += f"seq {number * 2500 + 1} {number * 2500 + 2500}; "
    caller = rig.start("run", "job", "--new", "--", "sh", "-c", script + "exit 6")
    until(lambda: rig.cli("has", "job").returncode == 0, "no session job", 5)
    for path in go:
        time.sleep(0.2)
        path.touch()
        rig.update()
    out, err = caller.communicate(timeout=20)
    got = out.split("\n")
    want = [str(number) for number in range(1, 10_001)] + [""]
    if got != want:
        at = next(
            (i for i, pair in enumerate(zip(got, want, strict=False)) if pair[0] != pair[1]), min(map(len, (got, want)))
        )
        raise Fail(f"{len(got) - 1} lines, want 10000; they differ at line {at + 1}: {got[at : at + 3]}; {err[:120]!r}")
    same("exit and errors", (caller.returncode, err), (6, ""))


def check_h3(rig: Rig, _ns: argparse.Namespace) -> None:
    order = {name: rig.sb.work / f"order-{name}" for name in ("a", "b")}
    for session, count in (("a", 3), ("b", 2)):
        rig.queued(session, rig.script(session, 0))
        rig.going(session)
        for number in range(count):
            rig.queued(session, f"sleep 0.0{3 - number}; echo {number} >> {shlex.quote(str(order[session]))}")
    rig.update(2)
    rig.release("b")
    until(lambda: len(lines_of(order["b"])) == 2, "b's waiting runs did not run", 5)
    same("a's while it is blocked", lines_of(order["a"]), [])
    rig.release("a")
    until(lambda: len(lines_of(order["a"])) == 3, "a's waiting runs did not run", 5)
    time.sleep(0.3)
    same("the orders", [lines_of(order[name]) for name in ("a", "b")], [["0", "1", "2"], ["0", "1"]])


def race(rig: Rig, sessions: list[str]) -> None:
    """Callers start run after run, one caller in each session, while the server updates."""
    for session in sessions:
        same("first run", rig.cli("run", session, "--new", "--", "true").returncode, 0)
    stop = False
    results: list[tuple[str, int, subprocess.CompletedProcess[str]]] = []

    def runs(session: str) -> None:
        number = 0
        while not stop:
            number += 1
            name = f"{session}-{number}"
            ran = shlex.quote(str(rig.sb.work / f"ran-{name}"))
            script = f"echo x >> {ran}; sleep 0.{number * 7 % 101:03d}; echo out-{name}-; exit {number % 7 + 2}"
            results.append((name, number % 7 + 2, rig.cli("run", session, "--", "sh", "-c", script)))

    done = 0
    failed = ""
    deadline = time.monotonic() + RACE_SECONDS
    with concurrent.futures.ThreadPoolExecutor(len(sessions)) as pool:
        loops = [pool.submit(runs, session) for session in sessions]
        try:
            while done < UPDATES and not failed and time.monotonic() < deadline:
                got = rig.cli("update-server")
                done += got.returncode == 0
                failed = got.stderr
        finally:
            stop = True
        for loop in loops:
            loop.result(timeout=30)
    if done < UPDATES:
        raise Fail(f"only {done} of {UPDATES} updates went through: {failed[:200]!r}")
    wrong = []
    for name, status, got in results:
        want = (status, f"out-{name}-\n", "")
        if (got.returncode, got.stdout, got.stderr) != want:
            wrong.append(f"{name}: got {(got.returncode, got.stdout, got.stderr[:80])!r}, want {want!r}")
        elif (times := len(lines_of(rig.sb.work / f"ran-{name}"))) != 1:
            wrong.append(f"{name} ran {times} times")
    time.sleep(1)
    records = rig.log().split("\n== 20")
    for name, status, _ in results:
        own = [f"== exit {status} in" in record for record in records if f"echo out-{name}-;" in record]
        if own != [True]:
            wrong.append(f"{name} has {len(own)} records, {sum(own)} with its status")
    if wrong:
        raise Fail(f"{len(wrong)} faults in {len(results)} runs: {'; '.join(wrong[:4])}")


def check_h4(rig: Rig, _ns: argparse.Namespace) -> None:
    race(rig, ["job"])


def check_h5(rig: Rig, _ns: argparse.Namespace) -> None:
    race(rig, ["a", "b", "c"])


def check_h6(rig: Rig, _ns: argparse.Namespace) -> None:
    ran = rig.sb.work / "ran"
    same("first run", rig.cli("run", "job", "--new", "--", "true").returncode, 0)

    def start(key: str) -> dict[str, object]:
        argv = ["sh", "-c", f"echo {key[:8]} >> {shlex.quote(str(ran))}"]
        with RpcConn.connect_owner(rig.sock) as conn:
            return conn.raw_call(3, "run_start", session="job", cwd=str(rig.sb.home), argv=argv, env={}, key=key)

    def run_of(key: str) -> object:
        reply = start(key)
        if reply.get("ok") is not True:
            raise Fail(f"run_start with the key {key}: {reply.get('error')}")
        return reply["result"]["run"]  # type: ignore[index]

    first = run_of("key-one")
    same("the same key again", run_of("key-one"), first)
    until(lambda: lines_of(ran), "the run did not run", 5)
    rig.update()
    same("the same key after an update", run_of("key-one"), first)
    same("another key gives another run", run_of("key-two") != first, True)
    same("a key of 65 characters is taken", start("k" * 65).get("ok"), False)
    until(lambda: "key-two" in lines_of(ran), "the second run did not run", 5)
    time.sleep(0.3)
    same("what ran", lines_of(ran), ["key-one", "key-two"])


def check_h7(rig: Rig, _ns: argparse.Namespace) -> None:
    ids = [rig.queued("job", f"echo out-{number}; exit {number}") for number in range(1, 18)]
    rig.result("job", ids[-1], "out-17\n", 17)
    rig.update()
    for number, run in enumerate(ids[1:], 2):
        rig.result("job", run, f"out-{number}\n", number)
    got = rig.cli("run", "--result", "job", ids[0])
    want = (1, "", f"boltty-cli: no run {ids[0]} in session job\n")
    same("--result of the 17th back", (got.returncode, got.stdout, got.stderr), want)


def check_h8(rig: Rig, _ns: argparse.Namespace) -> None:
    begun = time.monotonic()
    caller = rig.start("run", "job", "--new", "-t", "2", "--", "sh", "-c", rig.script("slow", 7))
    rig.going("slow")
    time.sleep(max(0.0, begun + 1 - time.monotonic()))
    rig.update()
    out, err = caller.communicate(timeout=10)
    took = time.monotonic() - begun
    found = ID_LINE.fullmatch(err)
    if caller.returncode != 124 or not found or not out.startswith("[still running after 2 s; last line: slow-begun;"):
        raise Fail(f"run -t 2: exit {caller.returncode}, {out!r}, {err!r}")
    if not 2 <= took <= 3.5:
        raise Fail(f"run -t 2 took {took:.1f} s")
    rig.release("slow")
    rig.result("job", found[1], "slow-begun\nslow-done\n", 7)


def check_h9(rig: Rig, _ns: argparse.Namespace) -> None:
    caller = rig.call("job", "one", 9)
    rig.going("one")
    rig.update()
    rig.ok("rename", "job", "later")
    rig.release("one")
    rig.ended(caller, "one", 9)
    # One long sleep that takes the shell's place: a shell loop around short ones goes on when Ctrl+C comes just as one of
    # them ends (3 to 30 times in 1,500, with no Boltty near it).
    begun = shlex.quote(str(rig.sb.work / "two.begun"))
    caller = rig.start("run", "later", "--new", "--", "sh", "-c", f"echo two-begun; touch {begun}; exec sleep 60")
    rig.going("two")
    rig.update()
    rig.ok("send", "later", "--keys", "C-c")
    out, err = caller.communicate(timeout=10)
    same("the interrupted run", (caller.returncode, out.startswith("two-begun\n"), err), (130, True, ""))


def check_h10(rig: Rig, _ns: argparse.Namespace) -> None:
    halves = ("AKIA" + "Q7X2M9", "R4T8W3Z6K1")
    paths = [rig.sb.work / f"half-{number}" for number in range(2)]
    for path, half in zip(paths, halves, strict=True):
        path.write_text(half, encoding="utf-8")
    begun, go, first, last = (
        shlex.quote(str(path)) for path in (*(rig.sb.work / f"half.{e}" for e in ("begun", "go")), *paths)
    )
    script = (
        f"echo before; cat {first}; touch {begun}; while [ ! -e {go} ]; do sleep 0.02; done; "
        f"cat {last}; echo; echo after; exit 5"
    )
    caller = rig.start("run", "job", "--new", "--", "sh", "-c", script)
    rig.going("half")
    time.sleep(0.2)
    rig.update()
    rig.release("half")
    out, err = caller.communicate(timeout=10)
    same("exit and errors", (caller.returncode, err), (5, ""))
    if not out.startswith("before\n") or not out.endswith("after\n"):
        raise Fail(f"the output is not whole: {out!r}")
    until(lambda: rig.records("echo after"), "no record in commands.log", 5)
    logs = [path for path in rig.sb.logs_folder("agents").rglob("*") if path.is_file()]
    secret = "".join(halves)
    seen = [path.name for path in logs if secret.encode() in path.read_bytes()]
    same("the secret in the output and in logs", (secret in out, seen), (False, []))


def check_h11(rig: Rig, _ns: argparse.Namespace) -> None:
    value = secrets.token_hex(16)
    digest = hashlib.sha256(value.encode()).hexdigest()
    first = rig.call("job", "one", 0)
    rig.going("one")
    script = f'[ "$(printf %s "$GATE_VALUE" | sha256sum | cut -c1-64)" = {digest} ] && exit 3; exit 4'
    with RpcConn.connect_owner(rig.sock) as conn:
        argv = ["sh", "-c", script]
        env = {"GATE_VALUE": value, "PATH": os.environ["PATH"]}
        run = conn.call(3, "run_start", session="job", cwd=str(rig.sb.home), argv=argv, env=env)["run"]

    def holds_it() -> list[str]:
        files = [path for path in rig.sb.work.rglob("*") if path.is_file() and not path.is_symlink()]
        return [path.name for path in files if value.encode() in path.read_bytes()]

    rig.update()
    same("files with the value while it waits", holds_it(), [])
    rig.release("one")
    rig.ended(first, "one", 0)
    rig.result("job", str(run), "", 3)
    same("files with the value afterwards", holds_it(), [])


def check_h12(rig: Rig, _ns: argparse.Namespace) -> None:
    program = installed(rig.sb, rig.sb.bins.server)
    first, second = rig.two()
    install(program, REFUSING_SERVER)
    got = rig.cli("update-server")
    if got.returncode != 1 or got.stdout or not got.stderr.rstrip("\n").endswith("Nothing changed."):
        raise Fail(f"update-server: exit {got.returncode}, {got.stdout!r}, {got.stderr!r}")
    third = rig.call("job", "three", 5)
    rig.release("one", "two", "three")
    for caller, name, status in ((first, "one", 3), (second, "two", 4), (third, "three", 5)):
        rig.ended(caller, name, status)
        rig.recorded(f"echo {name}-done", status)


def away(callers: list[subprocess.Popen[str]], label: str) -> None:
    end = time.monotonic() + 12
    for number, caller in enumerate(callers, 1):
        try:
            out, err = caller.communicate(timeout=max(0.1, end - time.monotonic()))
        except subprocess.TimeoutExpired:
            raise Fail(f"{label}: caller {number} still waits after 12 s") from None
        same(f"{label}: caller {number}", (caller.returncode, out, err), (1, "", AWAY))


def check_h13(rig: Rig, _ns: argparse.Namespace) -> None:
    ran = rig.sb.work / "ran"
    rig.sb.start_server(instance="agents")
    callers = []
    for name in ("one", "two"):
        script = f"echo {name} >> {shlex.quote(str(ran))}; {rig.script(name, 0)}"
        callers.append(rig.start("run", "job", "--new", "--", "sh", "-c", script))
        if name == "one":
            rig.going("one")
    rig.waiting("job")
    os.kill(server_pid_of(rig.sock), signal.SIGKILL)
    end = time.monotonic() + 3
    while True:
        try:
            rig.sb.start_server(instance="agents")
            break
        except Fail as refused:
            if "cannot lock session server" not in str(refused) or time.monotonic() > end:
                raise
            time.sleep(0.05)
    away(callers, "the server killed")
    rig.release("one", "two")
    time.sleep(0.5)
    same("what ran", lines_of(ran), ["one"])


def check_h14(rig: Rig, _ns: argparse.Namespace) -> None:
    caller = rig.call("job", "one", 0)
    rig.going("one")
    same("update-server --end-shells: exit", rig.cli("update-server", "--end-shells").returncode, 0)
    out, err = caller.communicate(timeout=12)
    if (caller.returncode, out, err) not in ((129, "one-begun\n", ""), (1, "", AWAY)):
        raise Fail(f"the caller: exit {caller.returncode}, {out!r}, {err!r}")


def check_h15(rig: Rig, _ns: argparse.Namespace) -> None:
    ran = rig.sb.work / "ran"
    for session in ("many", "large"):
        rig.queued(session, rig.script(session, 0))
        rig.going(session)
    large = ["true", *["x" * 100_000] * 9]
    fits = QUEUE_BYTES // sum(len(word) + 1 for word in large)

    def start(conn: RpcConn, session: str, argv: list[str]) -> dict[str, object]:
        return conn.raw_call(3, "run_start", session=session, cwd=str(rig.sb.home), argv=argv, env={})

    with RpcConn.connect_owner(rig.sock, timeout=30) as conn:
        for number in range(QUEUE_RUNS):
            reply = start(conn, "many", ["sh", "-c", f"echo {number} >> {shlex.quote(str(ran))}"])
            same(f"waiting run {number + 1}", reply.get("error"), None)
        for number in range(fits):
            same(f"large run {number + 1}", start(conn, "large", large).get("error"), None)
        same("the large run over 16 MiB is taken", start(conn, "large", large).get("ok"), False)
    over = rig.cli("run", "many", "--no-wait", "--", "sh", "-c", f"echo over >> {shlex.quote(str(ran))}")
    if over.returncode != 1 or over.stdout or not re.match(r"boltty-cli: .*\b256\b", over.stderr):
        raise Fail(f"the 257th waiting run: exit {over.returncode}, {over.stdout!r}, {over.stderr!r}")
    rig.update(2)
    rig.release("many", "large")
    until(lambda: len(lines_of(ran)) >= QUEUE_RUNS, "the waiting runs did not all run", 60)
    with RpcConn.connect_owner(rig.sock) as conn:
        until(lambda: conn.call(3, "run_wait", session="large").get("done"), "the large runs did not end", 60)
        same("the last large run", conn.call(3, "run_wait", session="large").get("exit_code"), 0)
    time.sleep(0.3)
    same("what ran, in order", lines_of(ran) == [str(number) for number in range(QUEUE_RUNS)], True)


def check_h16(rig: Rig, ns: argparse.Namespace) -> None:
    if ns.old_bin is None:
        raise Manual("needs --old-bin DIR, an earlier release's programs")
    program = installed(rig.sb, ns.old_bin / "boltty-server")
    got = rig.cli("run", "job", "--new", "--", "sh", "-c", "echo old; exit 3")
    same("run on the older server", (got.returncode, got.stdout, got.stderr), (3, "old\n", ""))
    install(program, rig.sb.bins.server)
    rig.update()
    got = rig.cli("run", "job", "--", "sh", "-c", "echo new; exit 4")
    same("run in the older server's session", (got.returncode, got.stdout, got.stderr), (4, "new\n", ""))
    caller = rig.call("job", "one", 5)
    rig.going("one")
    install(program, ns.old_bin / "boltty-server")
    got = rig.cli("update-server")
    if got.returncode != 1 or got.stdout or not got.stderr.rstrip("\n").endswith("Nothing changed."):
        raise Fail(f"an update to the older release: exit {got.returncode}, {got.stdout!r}, {got.stderr!r}")
    rig.release("one")
    rig.ended(caller, "one", 5)


def check_h17(rig: Rig, ns: argparse.Namespace) -> None:
    if ns.old_bin is None:
        raise Manual("needs --old-bin DIR, an earlier release's programs")
    # Not left to the older client, which would start the server of its own release.
    rig.sb.start_server(instance="agents")
    script = rig.script("one", 3)
    caller = rig.start("run", "job", "--new", "--", "sh", "-c", script, binary=ns.old_bin / "boltty-cli")
    rig.going("one")
    rig.update()
    out, err = caller.communicate(timeout=12)
    if caller.returncode != 1 or out or "connection closed" not in err:
        raise Fail(f"the older caller: exit {caller.returncode}, {out!r}, {err!r}")
    rig.release("one")
    rig.recorded("echo one-done", 3)


def in_rig(check):  # type: ignore[no-untyped-def]
    def run(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
        with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
            rig = Rig(sb)
            try:
                check(rig, ns)
            finally:
                rig.close()

    return run


def check_h18(rig: Rig, _ns: argparse.Namespace) -> None:
    same("first run", rig.cli("run", "job", "--new", "--", "true").returncode, 0)
    marks = kit.private_dir(rig.sb.work / "marks")
    answers: list[str] = []
    stop = threading.Event()

    def ask() -> None:
        conn = None
        while not stop.is_set():
            try:
                conn = conn or RpcConn.connect_owner(rig.sock, 5)
                argv = ["sh", "-c", f"echo x >> {marks}/{len(answers)}"]
                reply = conn.raw_call(3, "run_start", session="job", argv=argv, cwd=str(rig.sb.home))
                answers.append("taken" if reply.get("ok") else str(reply["error"]["code"]))
            except (OSError, ValueError, Fail):
                # The answer went with the connection: the run may have been taken or not.
                answers.append("cut")
                conn = None
            time.sleep(0.01)

    asker = threading.Thread(target=ask, daemon=True)
    asker.start()
    try:
        for _ in range(10):
            time.sleep(0.2)
            got = rig.cli("update-server")
            same("update-server", (got.returncode, got.stderr), (0, ""))
        time.sleep(0.2)
    finally:
        stop.set()
        asker.join(20)
    same("other answers", set(answers) - {"taken", "cut", "server_updating"}, set())
    last = max(number for number, answer in enumerate(answers) if answer == "taken")
    with contextlib.suppress(Fail):
        until((marks / str(last)).exists, "the last run", 20)
    time.sleep(1)
    times = [len(lines_of(marks / str(number))) for number in range(len(answers))]
    allowed = {"taken": (1,), "cut": (0, 1), "server_updating": (0,)}
    wrong = [
        f"{number} ({answers[number]}) ran {ran} times"
        for number, ran in enumerate(times)
        if ran not in allowed[answers[number]]
    ]
    if wrong:
        raise Fail(f"{len(wrong)} of {len(answers)} runs: {', '.join(wrong[:5])}")
    if answers.count("taken") < 100:
        raise Fail(f"only {answers.count('taken')} runs were taken: nothing is said about the gap")


class GoBetween:
    """A socket in front of the server's, with its owner token, that closes a connection once: at request `cut`."""

    def __init__(self, server: Path, folder: Path, cut: int) -> None:
        self.server, self.cut, self.seen, self.lock = server, cut, [], threading.Lock()
        self.path = kit.private_dir(folder) / "s.sock"
        for name in (".owner", ".owner.lock"):
            copy = Path(f"{self.path}{name}")
            copy.write_bytes(Path(f"{server}{name}").read_bytes())
            copy.chmod(0o600)
        self.listener = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.listener.bind(str(self.path))
        self.path.chmod(0o600)
        self.listener.listen(16)
        threading.Thread(target=self._accept, daemon=True).start()

    def _accept(self) -> None:
        while True:
            try:
                caller, _ = self.listener.accept()
            except OSError:
                return
            threading.Thread(target=self._serve, args=(caller,), daemon=True).start()

    def _serve(self, caller: socket.socket) -> None:
        with caller, socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as server:
            server.connect(str(self.server))
            threading.Thread(target=self._answers, args=(server, caller), daemon=True).start()
            with contextlib.suppress(OSError), caller.makefile("rb") as requests:
                for line in requests:
                    with self.lock:
                        self.seen.append(str(json.loads(line).get("op") or "token"))
                        if len(self.seen) == self.cut:
                            break
                    server.sendall(line)
            for end in (server, caller):
                with contextlib.suppress(OSError):
                    end.shutdown(socket.SHUT_RDWR)

    @staticmethod
    def _answers(server: socket.socket, caller: socket.socket) -> None:
        with contextlib.suppress(OSError):
            while data := server.recv(65536):
                caller.sendall(data)
            caller.shutdown(socket.SHUT_RDWR)


def check_h19(rig: Rig, _ns: argparse.Namespace) -> None:
    same("first run", rig.cli("run", "job", "--new", "--", "true").returncode, 0)
    wrong: list[str] = []
    for cut in range(1, 40):
        between = GoBetween(rig.sock, rig.sb.work / f"b{cut}", cut)
        ran = rig.sb.work / f"cut-{cut}"
        script = f"echo x >> {shlex.quote(str(ran))}; echo out-{cut}; exit 7"
        got = subprocess.run(
            [str(rig.sb.bins.cli), "--socket", str(between.path), "run", "job", "--", "sh", "-c", script],
            env=rig.sb.env(),
            cwd=rig.sb.home,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            timeout=30,
            check=False,
        )
        between.listener.close()
        time.sleep(0.2)
        result, want = (got.returncode, got.stdout, got.stderr, len(lines_of(ran))), (7, f"out-{cut}\n", "", 1)
        if result != want:
            wrong.append(f"request {cut} ({between.seen[cut - 1 : cut]}) cut: got {result}, want {want}")
        if len(between.seen) < cut:
            break
    else:
        raise Fail("no call had fewer than 40 requests")
    print(f"note: H19: a call has {between.seen}", flush=True)
    if wrong:
        raise Fail("; ".join(wrong))


CHECKS = [
    ("H1", "goes-on", in_rig(check_h1)),
    ("H2", "output-once", in_rig(check_h2)),
    ("H3", "queue-order", in_rig(check_h3)),
    ("H4", "ends-meanwhile", in_rig(check_h4)),
    ("H5", "starts-meanwhile", in_rig(check_h5)),
    ("H6", "key", in_rig(check_h6)),
    ("H7", "results-kept", in_rig(check_h7)),
    ("H8", "timeout", in_rig(check_h8)),
    ("H9", "rename-interrupt", in_rig(check_h9)),
    ("H10", "masked", in_rig(check_h10)),
    ("H11", "variables", in_rig(check_h11)),
    ("H12", "update-fails", in_rig(check_h12)),
    ("H13", "server-killed", in_rig(check_h13)),
    ("H14", "shells-ended", in_rig(check_h14)),
    ("H15", "limits", in_rig(check_h15)),
    ("H16", "old-and-new", in_rig(check_h16)),
    ("H17", "old-client", in_rig(check_h17)),
    ("H18", "taken-is-run", in_rig(check_h18)),
    ("H19", "cut-anywhere", in_rig(check_h19)),
]


def _extra_args(parser: argparse.ArgumentParser) -> None:
    parser.add_argument("--old-bin", type=Path, help="H16, H17: a folder with an earlier release's programs")

# fault -> the checks it must fail, as the header says (gate-final.sh reads this map).
FAULTS = {
    "runs-queue-dropped": ("H1", "H3", "H15"),
    "runs-not-followed": ("H1", "H4"),
    "run-record-twice": ("H1", "H4"),
    "run-asked-again-blindly": ("H6",),
    "run-output-from-start": ("H2",),
    "run-follows-any-server": ("H13",),
    "run-env-on-disk": ("H11",),
    "runs-limit-ignored": ("H15",),
    "run-start-during-update": ("H18",),
}


def main() -> int:
    parser = kit.make_arg_parser("Gate for runs that go on through a server update", extra=_extra_args)
    ns = parser.parse_args()
    return kit.run_suite("gate-runs-handover", "BOLTTY_RUNS_HANDOVER_WORK", "boltty-runs-ho-", CHECKS, ns)


if __name__ == "__main__":
    sys.exit(main())
