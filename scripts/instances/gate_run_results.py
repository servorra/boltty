#!/usr/bin/env python3
"""Gate: every command that `boltty-cli run` started can be asked for by its id (R1 to R9).

Usage:
  gate_run_results.py [--app WINDOW] [--bin DIR] [--old-bin DIR] [--only R1,R3] [--fault NAME]
                      [--manual-ok] [--keep]

`run --no-wait`, and `run -t` when it gives up, print the run's id alone on one line of standard error; `run
--result SESSION ID` waits for that run and gives its own output and status. An id is opaque: 1 to 64 letters,
digits, `.`, `_`, `:` or `-`, not starting with `-`. Every check runs inside a private sandbox (HOME, XDG folders,
runtime folder) and never touches the user's own server.

Checks, expected results fixed before the build:
  R1  no-wait-prints-id     `run job --new --no-wait` exits 0 with nothing on standard output and one id on standard
                            error; two runs have two ids.
  R2  each-its-own          two such runs that exit 11 and 12: each id gives its own output and status, twice in a
                            row, also asked for while the second still waits; without an id the latest (12).
  R3  timeout-prints-id     `run -t 1` exits 124, standard output is exactly `[still running after 1 s; last line:
                            begun; boltty-cli run --result job]`, standard error the id; the id then gives the whole
                            output and status 7, also after a later run.
  R4  after-a-rename        after `rename job later`: `--result later ID` works, `--result job ID` exits 1 with `no
                            session named job`; once another session is named job, with `no run ID in session job`.
                            A caller that waited through the rename gets its run's output and status.
  R5  bad-ids               an unknown id, an id of another session, an empty one, one of 5,000 characters: exit 1 or
                            2, nothing on standard output, and for the first two exactly `boltty-cli: no run ID in
                            session job`; escape codes in an id are not written to the terminal; a third word or a
                            command after the id is bad use, exit 2, and runs nothing.
  R6  last-16-kept          of 18 runs that ended the third (16 back) answers with its own output; the first is `no
                            run ID in session job`, exit 1.
  R7  id-not-reused         after `update-server` an earlier id still gives its own run's result, also once new runs
                            have ended, and the ids of new runs are none of the earlier ones.
  R8  as-before             a plain run prints nothing on standard error; `--result job` gives the latest run;
                            `--result` for a session with no run, or no session, exits 1 with today's words.
  R9  old-and-new           (--old-bin DIR, an earlier release; MANUAL without it) that release's client and this
                            server, and this client and that server: run, `--no-wait` and `--result job` work; the
                            id this client prints gives that run on that server too.

Planted faults (BOLTTY_CONTROL_FAULT), each failing the checks named:
  run-id-not-printed   R1 to R7, R9
  run-result-latest    R2 to R7, R9 (`--result SESSION ID` gives the latest run)
  run-id-reused        R7 (ids start again after an update)
  run-wait-by-name     R4 (a waiting caller asks by the session's name, as before)

Prints "PASS Rn name", "FAIL Rn name: why" or "MANUAL Rn name: why" per check, then "gate-run-results: PASS"
(exit 0) or "gate-run-results: FAIL ..." (exit 1).
"""

from __future__ import annotations

import argparse
import re
import shlex
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import instance_kit as kit
from instance_kit import Bins, Fail, Manual, Sandbox, until

AGENTS = ("--instance", "agents")
ID_LINE = re.compile(r"([A-Za-z0-9._:][A-Za-z0-9._:-]{0,63})\n")


def same(label: str, got: object, want: object) -> None:
    if got != want:
        raise Fail(f"{label}: got {got!r}, want {want!r}")


class Rig:
    """A private Light instance `agents`."""

    def __init__(self, sb: Sandbox) -> None:
        self.sb = sb
        sb.write_config({}, instances=[{"name": "agents", "profile": "light"}])

    def cli(self, *args: str, binary: Path | None = None) -> subprocess.CompletedProcess[str]:
        return self.sb.cli(*AGENTS, *args, binary=binary)

    def queued(self, session: str, script: str, binary: Path | None = None) -> str:
        """Queues `sh -c script` in `session` and gives the id printed."""
        got = self.cli("run", session, "--new", "--no-wait", "--", "sh", "-c", script, binary=binary)
        found = ID_LINE.fullmatch(got.stderr)
        if got.returncode != 0 or got.stdout or not found:
            raise Fail(f"run --no-wait: exit {got.returncode}, {got.stdout!r}, {got.stderr!r}; want one id on stderr")
        return found[1]

    def result(self, session: str, run: str, output: str, status: int, binary: Path | None = None) -> None:
        got = self.cli("run", "--result", session, run, binary=binary)
        same(f"--result {session} {run}", (got.returncode, got.stdout, got.stderr), (status, output, ""))

    def missing(self, session: str, run: str) -> None:
        got = self.cli("run", "--result", session, run)
        want = f"boltty-cli: no run {run} in session {session}\n"
        same(f"--result {session} {run}", (got.returncode, got.stdout, got.stderr), (1, "", want))

    def gate_file(self, name: str) -> Path:
        return self.sb.work / name


def check_r1(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        first, second = rig.queued("job", "echo one"), rig.queued("job", "echo two")
        if first == second:
            raise Fail(f"two runs have the same id {first}")


def check_r2(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        go = rig.gate_file("go")
        first = rig.queued("job", "echo job-one; exit 11")
        second = rig.queued("job", f"while [ ! -e {shlex.quote(str(go))} ]; do sleep 0.02; done; echo job-two; exit 12")
        rig.result("job", first, "job-one\n", 11)
        go.touch()
        rig.result("job", second, "job-two\n", 12)
        rig.result("job", first, "job-one\n", 11)
        latest = rig.cli("run", "--result", "job")
        same("--result job", (latest.returncode, latest.stdout), (12, "job-two\n"))


def check_r3(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        go = rig.gate_file("go")
        script = f"echo begun; while [ ! -e {shlex.quote(str(go))} ]; do sleep 0.02; done; echo done; exit 7"
        got = rig.cli("run", "job", "--new", "-t", "1", "--", "sh", "-c", script)
        note = "[still running after 1 s; last line: begun; boltty-cli run --result job]\n"
        same("run -t 1", (got.returncode, got.stdout), (124, note))
        found = ID_LINE.fullmatch(got.stderr)
        if not found:
            raise Fail(f"run -t 1 printed {got.stderr!r} on standard error, want one id")
        later = rig.queued("job", "echo later; exit 8")
        go.touch()
        rig.result("job", found[1], "begun\ndone\n", 7)
        rig.result("job", later, "later\n", 8)
        rig.result("job", found[1], "begun\ndone\n", 7)


def check_r4(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        go, begun = rig.gate_file("go"), rig.gate_file("begun")
        run = rig.queued("job", "echo early; exit 11")
        script = (
            f"touch {shlex.quote(str(begun))}; while [ ! -e {shlex.quote(str(go))} ]; do sleep 0.02; done; "
            "echo waited; exit 9"
        )
        caller = subprocess.Popen(
            [str(bins.cli), *AGENTS, "run", "job", "--", "sh", "-c", script],
            env=sb.env(),
            cwd=sb.home,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        try:
            until(begun.exists, "the waiting run did not begin", 5)
            same("rename job later", rig.cli("rename", "job", "later").returncode, 0)
            rig.result("later", run, "early\n", 11)
            gone = rig.cli("run", "--result", "job", run)
            want = (1, "", "boltty-cli: no session named job\n")
            same("--result with the old name", (gone.returncode, gone.stdout, gone.stderr), want)
            same("a new session job", rig.cli("run", "job", "--new", "--", "sh", "-c", "exit 5").returncode, 5)
            rig.missing("job", run)
            go.touch()
            out, err = caller.communicate(timeout=15)
        finally:
            if caller.poll() is None:
                caller.kill()
                caller.communicate()
        same("the caller through the rename", (caller.returncode, out, err), (9, "waited\n", ""))


def check_r5(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        own = rig.queued("job", "echo own; exit 3")
        rig.queued("other", "echo spare")
        foreign = rig.queued("other", "echo foreign; exit 4")
        rig.result("job", own, "own\n", 3)
        rig.result("other", foreign, "foreign\n", 4)
        rig.missing("job", "nope")
        rig.missing("job", foreign)
        for bad in ("", "x" * 5000, "a\x1b]0;title\x07b"):
            got = rig.cli("run", "--result", "job", bad)
            if got.returncode not in (1, 2) or got.stdout or "\x1b" in got.stderr or "\x07" in got.stderr:
                raise Fail(f"--result job {bad[:20]!r}: exit {got.returncode}, {got.stdout!r}, {got.stderr[:200]!r}")
        mark = rig.gate_file("ran")
        for words in ((own, "extra"), (own, "--", "touch", str(mark))):
            got = rig.cli("run", "--result", "job", *words)
            same(f"--result job {' '.join(words)}", (got.returncode, got.stdout), (2, ""))
        same("a command after --result ran", mark.exists(), False)


def check_r6(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        ids = [rig.queued("job", f"echo out-{number}; exit {number}") for number in range(1, 19)]
        rig.result("job", ids[17], "out-18\n", 18)
        rig.result("job", ids[2], "out-3\n", 3)
        rig.missing("job", ids[0])


def check_r7(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        early = [rig.queued("job", f"echo early-{number}") for number in range(3)]
        rig.result("job", early[2], "early-2\n", 0)
        moved = rig.cli("update-server")
        same("update-server", (moved.returncode, moved.stderr), (0, ""))
        rig.result("job", early[0], "early-0\n", 0)
        new = [rig.queued("job", f"echo new-{number}") for number in range(3)]
        if set(early) & set(new):
            raise Fail(f"ids used again after an update: {sorted(set(early) & set(new))}")
        rig.result("job", new[0], "new-0\n", 0)
        rig.result("job", early[0], "early-0\n", 0)


def check_r8(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        for word, status in (("one", 5), ("two", 6)):
            got = rig.cli("run", "job", "--new", "--", "sh", "-c", f"echo {word}; exit {status}")
            same(f"run {word}", (got.returncode, got.stdout, got.stderr), (status, f"{word}\n", ""))
        got = rig.cli("run", "--result", "job")
        same("--result job", (got.returncode, got.stdout, got.stderr), (6, "two\n", ""))
        gone = rig.cli("run", "--result", "nothing")
        want = (1, "", "boltty-cli: no session named nothing\n")
        same("--result of no session", (gone.returncode, gone.stdout, gone.stderr), want)
        same("new shell", rig.cli("new", "-d", "-s", "shell").returncode, 0)
        shell = rig.cli("run", "--result", "shell")
        if shell.returncode == 0 or shell.stdout or not shell.stderr:
            raise Fail(f"--result of a shell session: exit {shell.returncode}, {shell.stdout!r}, {shell.stderr!r}")


def check_r9(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    if ns.old_bin is None:
        raise Manual("needs --old-bin DIR, an earlier release's programs")
    old_cli, old_server = ns.old_bin / "boltty-cli", ns.old_bin / "boltty-server"
    for label, server, client in (("old client", None, old_cli), ("old server", old_server, None)):
        with Sandbox(work / label.split()[1], bins, ns.fault, keep=ns.keep) as sb:
            rig = Rig(sb)
            sb.start_server(instance="agents", binary=server)
            got = rig.cli("run", "job", "--new", "--", "sh", "-c", "echo one; exit 3", binary=client)
            same(f"{label}: run", (got.returncode, got.stdout, got.stderr), (3, "one\n", ""))
            if client is None:
                run = rig.queued("job", "echo two; exit 4")
                rig.queued("job", "echo three; exit 5")
                rig.result("job", run, "two\n", 4)
            else:
                quiet = rig.cli("run", "job", "--no-wait", "--", "sh", "-c", "echo three; exit 5", binary=client)
                same(f"{label}: run --no-wait", (quiet.returncode, quiet.stdout), (0, ""))
            last = rig.cli("run", "--result", "job", binary=client)
            same(f"{label}: --result job", (last.returncode, last.stdout), (5, "three\n"))


CHECKS = [
    ("R1", "no-wait-prints-id", check_r1),
    ("R2", "each-its-own", check_r2),
    ("R3", "timeout-prints-id", check_r3),
    ("R4", "after-a-rename", check_r4),
    ("R5", "bad-ids", check_r5),
    ("R6", "last-16-kept", check_r6),
    ("R7", "id-not-reused", check_r7),
    ("R8", "as-before", check_r8),
    ("R9", "old-and-new", check_r9),
]


def _extra_args(parser: argparse.ArgumentParser) -> None:
    parser.add_argument("--old-bin", type=Path, help="R9: a folder with an earlier release's programs")

# fault -> the checks it must fail, as the header says (gate-final.sh reads this map).
FAULTS = {
    "run-id-not-printed": ("R1", "R2", "R3", "R4", "R5", "R6", "R7", "R9"),
    "run-result-latest": ("R2", "R3", "R4", "R5", "R6", "R7", "R9"),
    "run-id-reused": ("R7",),
    "run-wait-by-name": ("R4",),
}


def main() -> int:
    parser = kit.make_arg_parser("Gate for run ids and run --result SESSION ID", extra=_extra_args)
    ns = parser.parse_args()
    return kit.run_suite("gate-run-results", "BOLTTY_RUN_RESULTS_WORK", "boltty-run-results-", CHECKS, ns)


if __name__ == "__main__":
    sys.exit(main())
