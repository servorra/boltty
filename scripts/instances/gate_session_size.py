#!/usr/bin/env python3
"""Gate: a size for sessions nobody is attached to, `new --size WxH` and `run --new --size WxH` (Z1 to Z9).

Usage:
  gate_session_size.py [--app WINDOW] [--bin DIR] [--old-bin DIR] [--only Z1,Z3] [--fault NAME]
                       [--manual-ok] [--keep]

WxH is columns x rows, each 1 to 1000, at most 250,000 cells together (the server's own limit). Anything else is
bad use: exit 2, `--size takes COLUMNSxROWS, each 1 to 1000 and at most 250000 cells` on standard error, and nothing
is made. The size is read by a program in the pane (`stty size`, rows first). Every check runs inside a private
sandbox (HOME, XDG folders, runtime folder) and never touches the user's own server.

Checks, expected results fixed before the build:
  Z1  new-size            `new -d -s wide --size 200x50 -- PROGRAM`: the program finds `50 200` at its start; so does a
                          shell session.
  Z2  run-size            `run job --new --size 132x43 -- stty size` prints `43 132`; the next run without --size too;
                          `--new --size 90x30` on that session runs the command and the session keeps 43 132.
  Z3  limits              1x1, 1000x250 and 250x1000 are taken as given.
  Z4  bad-sizes           0x0, 0x24, 80x0, 1001x1, 1x1001, 1000x251, 99999x1, axb, 80, 80x, x24, 80x24x1, -80x24,
                          +80x24, 8e1x24, 80*24, a number past 64 bits, spaces, other scripts' digits and an empty
                          value: refused by new and by run as above, no session made, no command run; `--size` as the
                          last word is bad use too.
  Z5  run-needs-new       `run job --size 90x30` without --new: exit 2 and nothing runs, whether job exists or not.
  Z6  attach-then-detach  a 200x50 session attached from a terminal of 100x30 becomes 29 100 (the status line takes a
                          row) and stays so once detached, as a session without --size does.
  Z7  as-before           without --size a detached session and a run have 24 80.
  Z8  update-keeps-size   after `update-server` a run in a 132x43 session still prints `43 132`.
  Z9  old-server          (--old-bin DIR, an earlier release; MANUAL without it) this client on that release's
                          server: --size gives the size asked for, or fails and runs nothing; never another size.

Planted faults (BOLTTY_CONTROL_FAULT), each failing the checks named:
  size-ignored       Z1, Z2, Z3, Z6, Z8, Z9 (sessions are made 80x24)
  size-swapped       Z1, Z2, Z3, Z6, Z8, Z9 (rows and columns the wrong way round)
  size-not-checked   Z4 (a bad size makes a session of 80x24)

Prints "PASS Zn name", "FAIL Zn name: why" or "MANUAL Zn name: why" per check, then "gate-session-size: PASS"
(exit 0) or "gate-session-size: FAIL ..." (exit 1).
"""

from __future__ import annotations

import argparse
import shlex
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
for _folder in (HERE, HERE.parent, HERE.parent / "sessions"):
    if str(_folder) not in sys.path:
        sys.path.insert(0, str(_folder))

import instance_kit as kit
from gate_sessions_p2b import Attached
from instance_kit import Bins, Fail, Manual, Sandbox, until

AGENTS = ("--instance", "agents")
SENTENCE = "--size takes COLUMNSxROWS, each 1 to 1000 and at most 250000 cells"
BAD_SIZES = (
    "0x0", "0x24", "80x0", "1001x1", "1x1001", "1000x251", "99999x1", "axb", "80", "80x", "x24", "80x24x1", "-80x24",
    "+80x24", "80x+24", "8e1x24", "80*24", "99999999999999999999999x1", " 80x24", "80x24 ", "80 x 24",
    "\u0668\u0660x\u0662\u0664", "",
)  # fmt: skip


def same(label: str, got: object, want: object) -> None:
    if got != want:
        raise Fail(f"{label}: got {got!r}, want {want!r}")


class Rig:
    """A private Light instance `agents`."""

    def __init__(self, sb: Sandbox) -> None:
        self.sb = sb
        sb.write_config({}, instances=[{"name": "agents", "profile": "light"}])

    def cli(self, *args: str) -> subprocess.CompletedProcess[str]:
        return self.sb.cli(*AGENTS, *args)

    def new(self, name: str, *options: str) -> str:
        """Starts session `name` with a program that writes the size it finds at its start; gives that size."""
        out = self.sb.work / f"{name}.size"
        script = f"stty size > {shlex.quote(str(out))}; exec sleep 50"
        made = self.cli("new", "-d", "-s", name, *options, "--", "sh", "-c", script)
        if made.returncode != 0:
            raise Fail(f"new {' '.join(options)}: exit {made.returncode}, {made.stderr.strip()[:200]!r}")
        until(lambda: out.exists() and out.read_text().endswith("\n"), f"{name} wrote no size", 5)
        return out.read_text().strip()

    def run(self, *options: str) -> tuple[int, str]:
        got = self.cli("run", "job", *options, "--", "stty", "size")
        return got.returncode, got.stdout or got.stderr[:200]

    def shell_size(self, name: str, number: int) -> str:
        """The size a shell session's pane has now."""
        out = self.sb.work / f"{name}.{number}"
        text = f"stty size > {out}"
        same("send", self.cli("send", name, "--text", text, "--keys", "Enter").returncode, 0)
        until(lambda: out.exists() and out.read_text().endswith("\n"), f"{name}'s shell wrote no size", 5)
        return out.read_text().strip()


def check_z1(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        same("the program's size", rig.new("wide", "--size", "200x50"), "50 200")
        same("new shell", rig.cli("new", "-d", "-s", "shell", "--size", "161x37").returncode, 0)
        same("the shell's size", rig.shell_size("shell", 1), "37 161")


def check_z2(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        same("run --new --size 132x43", rig.run("--new", "--size", "132x43"), (0, "43 132\n"))
        same("the next run", rig.run(), (0, "43 132\n"))
        same("--new --size 90x30 on it", rig.run("--new", "--size", "90x30"), (0, "43 132\n"))


def check_z3(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        for size, want in (("1x1", "1 1"), ("1000x250", "250 1000"), ("250x1000", "1000 250")):
            same(f"new --size {size}", rig.new(f"s{size}", "--size", size), want)


def check_z4(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        sb.start_server(instance="agents")
        mark = sb.work / "ran"
        touch = ("--", "touch", str(mark))
        wrong: list[str] = []
        for size in BAD_SIZES:
            for words in (("new", "-d", "-s", "bad", "--size", size), ("run", "bad", "--new", "--size", size)):
                got = rig.cli(*words, *touch)
                if got.returncode != 2 or got.stdout or SENTENCE not in got.stderr:
                    wrong.append(f"{words[0]} --size {size!r}: exit {got.returncode}, {got.stderr[:80]!r}")
        for words in (("new", "-d", "-s", "bad", "--size"), ("run", "bad", "--new", "--size")):
            got = rig.cli(*words)
            if got.returncode != 2:
                wrong.append(f"{words[0]} --size with no value: exit {got.returncode}")
        same("sessions made", rig.cli("ls").stdout, "")
        same("a command ran", mark.exists(), False)
        if wrong:
            raise Fail(f"{len(wrong)} wrong answers: {'; '.join(wrong[:4])}")


def check_z5(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        mark = sb.work / "ran"
        words = ("run", "job", "--size", "90x30", "--", "touch", str(mark))
        for label in ("no session job", "a session job"):
            got = rig.cli(*words)
            same(f"run --size without --new, {label}", (got.returncode, got.stdout, mark.exists()), (2, "", False))
            if "--new" not in got.stderr.split("\n")[0]:
                raise Fail(f"the refusal does not name --new: {got.stderr.splitlines()[:1]}")
            same("make job", rig.cli("run", "job", "--new", "--", "true").returncode, 0)


def check_z6(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        same("new shell", rig.cli("new", "-d", "-s", "shell", "--size", "200x50").returncode, 0)
        same("before", rig.shell_size("shell", 1), "50 200")
        env = {**sb.env(), "TERM": "xterm-256color"}
        client = Attached(bins.cli, [*AGENTS, "attach", "shell"], env, 30, 100)
        try:
            if not client.shows("shell"):
                raise Fail("attach drew nothing")
            same("attached", rig.shell_size("shell", 2), "29 100")
            client.write(b"\x00d")
            same("the client's exit", client.exited(5), 0)
        finally:
            client.close()
        same("detached", rig.shell_size("shell", 3), "29 100")


def check_z7(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        same("new without --size", rig.new("plain"), "24 80")
        same("run without --size", rig.run("--new"), (0, "24 80\n"))


def check_z8(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        same("run --new --size 132x43", rig.run("--new", "--size", "132x43"), (0, "43 132\n"))
        same("update-server", rig.cli("update-server").returncode, 0)
        same("a run after the update", rig.run(), (0, "43 132\n"))


def check_z9(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    if ns.old_bin is None:
        raise Manual("needs --old-bin DIR, an earlier release's programs")
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        sb.start_server(instance="agents", binary=ns.old_bin / "boltty-server")
        for words in (("new", "-d", "-s", "a", "--size", "132x43"), ("run", "b", "--new", "--size", "132x43")):
            out = sb.work / f"{words[0]}.size"
            got = rig.cli(*words, "--", "sh", "-c", f"stty size > {shlex.quote(str(out))}")
            if got.returncode == 0:
                until(lambda out=out: out.exists() and out.read_text().endswith("\n"), "no size written", 5)
                same(f"{words[0]} on the older server", out.read_text().strip(), "43 132")
            elif SENTENCE in got.stderr or not got.stderr or "--size" not in got.stderr.split("\n")[0]:
                raise Fail(f"{words[0]} on the older server: exit {got.returncode}, {got.stderr[:200]!r}")
            else:
                same(f"{words[0]} refused, its command ran", out.exists(), False)


CHECKS = [
    ("Z1", "new-size", check_z1),
    ("Z2", "run-size", check_z2),
    ("Z3", "limits", check_z3),
    ("Z4", "bad-sizes", check_z4),
    ("Z5", "run-needs-new", check_z5),
    ("Z6", "attach-then-detach", check_z6),
    ("Z7", "as-before", check_z7),
    ("Z8", "update-keeps-size", check_z8),
    ("Z9", "old-server", check_z9),
]


def _extra_args(parser: argparse.ArgumentParser) -> None:
    parser.add_argument("--old-bin", type=Path, help="Z9: a folder with an earlier release's programs")

# fault -> the checks it must fail, as the header says (gate-final.sh reads this map).
FAULTS = {
    "size-ignored": ("Z1", "Z2", "Z3", "Z6", "Z8", "Z9"),
    "size-swapped": ("Z1", "Z2", "Z3", "Z6", "Z8", "Z9"),
    "size-not-checked": ("Z4",),
}


def main() -> int:
    parser = kit.make_arg_parser("Gate for new --size and run --size", extra=_extra_args)
    ns = parser.parse_args()
    return kit.run_suite("gate-session-size", "BOLTTY_SESSION_SIZE_WORK", "boltty-size-", CHECKS, ns)


if __name__ == "__main__":
    sys.exit(main())
