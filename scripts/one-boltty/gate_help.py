#!/usr/bin/env python3
"""Gate for `--help` and `-h` on every Boltty program and every boltty-cli command.

Usage: gate_help.py --bin DIR [--only HP1,HP2,...] [--fault NAME]

--bin is the folder holding boltty, boltty-cli and boltty-server (a pin; built with control-faults for the fault).
Every program runs in an empty environment (`env -i` style: a scratch HOME and runtime folder, PATH=/usr/bin:/bin, no
display, standard input closed), so nothing here touches a real session server or settings file.

Expected results, worked out before the fix:
  HP1 cli    `boltty-cli` and each command below, with `--help` and with `-h`: exit 0, usage text on standard output
             (the word "usage", and the command's own last word, or "boltty-cli" for the bare program), nothing on
             standard error. The commands: agent, attach, connect, edit, history, hook, import-colors, server,
             server status, server stop, server restart, update-server, terminal-colors, terminal-colors import, mcp,
             +logo, new, has, ls, rename, kill, detach, send, capture, wait, close, switch, access.
  HP2 other  `boltty-server --help` and `-h`, and `boltty --help` and `-h` (the window program, which must not try to
             open a window): exit 0, usage text on standard output, nothing on standard error.
  HP3 quiet  after HP1 and HP2 ran, the scratch home and runtime folders hold no file: no help request started a
             server, wrote a setting or left a socket.
  HP4 errors a help flag does not swallow real mistakes: `boltty-cli history --bogus`, `boltty-cli server bogus` and
             `boltty-cli nonsense --help` each exit 2 with nothing on standard output and a message on standard error.
  HP5 mcp    `boltty-cli mcp --help` and `-h`: exit 0, nothing on standard error, and standard output is only the
             usage header and the `mcp` line (matching how `help_text()` formats `connect --help`), not the full
             top-level usage.
  HP6 sess   `close`, `switch` and `access` each have a one-line indented description in sessions' usage
             (`boltty-cli new|close|switch|access --help` and `-h`) and appear in the top-level `boltty-cli --help`
             and `-h`, exit 0, nothing on standard error.

Planted faults (BOLTTY_CONTROL_FAULT in the programs):
  help-skipped           boltty-cli answers `COMMAND --help` as if help were an ordinary argument (HP1).
  help-mcp-full          `boltty-cli mcp --help` prints the full top-level usage instead of only the mcp line (HP5).
  help-sessions-omitted  `close`, `switch` and `access` are omitted from sessions' usage and top-level help (HP6).

Prints "PASS HPn name" or "FAIL HPn name: why" per check, then PASS (exit 0) or FAIL (exit 1).
"""

from __future__ import annotations

import argparse
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

CHECKS = ("HP1", "HP2", "HP3", "HP4", "HP5", "HP6")
NAMES = {
    "HP1": "cli",
    "HP2": "other",
    "HP3": "quiet",
    "HP4": "errors",
    "HP5": "mcp",
    "HP6": "sessions",
}
# fault -> the checks it must fail (gate-final.sh reads this map).
FAULTS = {
    "help-skipped": ("HP1",),
    "help-mcp-full": ("HP5",),
    "help-sessions-omitted": ("HP6",),
}
FLAGS = ("--help", "-h")
MCP_USAGE = (
    "usage: boltty-cli COMMAND\n"
    "  mcp [--socket PATH] [--config PATH] [--post-ai]: the agent-only MCP server\n"
)
SESSION_EXTRA = ("close", "switch", "access")
COMMANDS = (
    "",
    "agent",
    "attach",
    "connect",
    "edit",
    "history",
    "hook",
    "import-colors",
    "server",
    "server status",
    "server stop",
    "server restart",
    "update-server",
    "terminal-colors",
    "terminal-colors import",
    "mcp",
    "+logo",
    "new",
    "has",
    "ls",
    "rename",
    "kill",
    "detach",
    "send",
    "capture",
    "wait",
    "close",
    "switch",
    "access",
)
LIMIT = 15


class Rig:
    """The empty environment every program runs in, and the folders it may write to."""

    def __init__(self, bin_dir: Path, fault: str | None) -> None:
        self.bin = bin_dir
        self.root = Path(tempfile.mkdtemp(prefix="boltty-help-"))
        self.home = self.root / "home"
        self.runtime = self.root / "run"
        self.home.mkdir()
        self.runtime.mkdir(mode=0o700)
        self.env = {
            "HOME": str(self.home),
            "XDG_CONFIG_HOME": str(self.home / ".config"),
            "XDG_RUNTIME_DIR": str(self.runtime),
            "PATH": "/usr/bin:/bin",
        }
        if fault:
            self.env["BOLTTY_CONTROL_FAULT"] = fault

    def run(self, program: str, *args: str) -> tuple[int, str, str]:
        """(exit code, standard output, standard error); 124 and a note when the program does not end."""
        try:
            done = subprocess.run(
                [str(self.bin / program), *args],
                env=self.env,
                stdin=subprocess.DEVNULL,
                capture_output=True,
                text=True,
                timeout=LIMIT,
                check=False,
            )
        except subprocess.TimeoutExpired:
            return 124, "", f"no end within {LIMIT} s"
        return done.returncode, done.stdout, done.stderr

    def files(self) -> list[str]:
        """Every file below the scratch folders (a socket counts)."""
        return sorted(
            str(path.relative_to(self.root))
            for path in self.root.rglob("*")
            if not path.is_dir()
        )

    def close(self) -> None:
        shutil.rmtree(self.root, ignore_errors=True)


def help_wrong(
    code: int, said: str, err: str, word: str, label: str
) -> str | None:
    """Why `label`'s answer is not a help text, or None when it is."""
    if code != 0:
        return f"{label}: exit {code}, stderr {err.strip()[:100]!r}"
    if "usage" not in said.lower():
        return f"{label}: no usage text on standard output ({said.strip()[:80]!r})"
    if word and word not in said:
        return f"{label}: the text does not name {word!r}"
    if err.strip():
        return f"{label}: standard error holds {err.strip()[:100]!r}"
    return None


def hp1(rig: Rig) -> list[str]:
    wrong = []
    for command in COMMANDS:
        words = command.split()
        for flag in FLAGS:
            label = " ".join(["boltty-cli", *words, flag])
            code, said, err = rig.run("boltty-cli", *words, flag)
            problem = help_wrong(
                code, said, err, words[-1] if words else "boltty-cli", label
            )
            if problem:
                wrong.append(problem)
    return wrong


def hp2(rig: Rig) -> list[str]:
    wrong = []
    for program in ("boltty-server", "boltty"):
        for flag in FLAGS:
            code, said, err = rig.run(program, flag)
            problem = help_wrong(code, said, err, program, f"{program} {flag}")
            if problem:
                wrong.append(problem)
    return wrong


def hp3(rig: Rig) -> list[str]:
    left = rig.files()
    return [f"files left by the help requests: {left[:6]}"] if left else []


def hp4(rig: Rig) -> list[str]:
    wrong = []
    for args in (
        ("history", "--bogus"),
        ("server", "bogus"),
        ("nonsense", "--help"),
    ):
        code, said, err = rig.run("boltty-cli", *args)
        label = "boltty-cli " + " ".join(args)
        if code != 2 or said.strip() or not err.strip():
            wrong.append(
                f"{label}: exit {code}, stdout {said.strip()[:60]!r}, stderr {err.strip()[:60]!r}; "
                "want exit 2, nothing on stdout, a message on stderr"
            )
    return wrong


def hp5(rig: Rig) -> list[str]:
    wrong = []
    for flag in FLAGS:
        label = f"boltty-cli mcp {flag}"
        code, said, err = rig.run("boltty-cli", "mcp", flag)
        if code != 0 or err.strip():
            wrong.append(
                f"{label}: exit {code}, stderr {err.strip()[:100]!r}; want exit 0 and empty stderr"
            )
            continue
        if said != MCP_USAGE:
            wrong.append(f"{label}: got {said!r}; want {MCP_USAGE!r}")
    return wrong


def hp6(rig: Rig) -> list[str]:
    wrong = []
    for flag in FLAGS:
        top_label = f"boltty-cli {flag}"
        code, top, err = rig.run("boltty-cli", flag)
        if code != 0 or err.strip():
            wrong.append(
                f"{top_label}: exit {code}, stderr {err.strip()[:100]!r}; want exit 0 and empty stderr"
            )
        else:
            for cmd in SESSION_EXTRA:
                if not re.search(rf"(?m)^  .*\b{cmd}\b", top):
                    wrong.append(f"{top_label}: top-level usage does not list {cmd!r}")
        for entry in ("new", *SESSION_EXTRA):
            label = f"boltty-cli {entry} {flag}"
            code, said, err = rig.run("boltty-cli", entry, flag)
            if code != 0 or err.strip():
                wrong.append(
                    f"{label}: exit {code}, stderr {err.strip()[:100]!r}; want exit 0 and empty stderr"
                )
                continue
            if not said.startswith("usage: boltty-cli COMMAND [--socket PATH] ..."):
                wrong.append(f"{label}: unexpected header {said.splitlines()[:1]!r}")
                continue
            for cmd in SESSION_EXTRA:
                if not re.search(rf"(?m)^  {cmd}(?: [^:\n]+)?: \S", said):
                    wrong.append(
                        f"{label}: sessions usage lacks a one-line description for {cmd!r}"
                    )
    return wrong


BODIES = {
    "HP1": hp1,
    "HP2": hp2,
    "HP3": hp3,
    "HP4": hp4,
    "HP5": hp5,
    "HP6": hp6,
}


def main() -> int:
    parser = argparse.ArgumentParser(description="--help and -h on every Boltty program and command.")
    parser.add_argument("--bin", type=Path, required=True)
    parser.add_argument("--only", default="")
    parser.add_argument("--fault", choices=sorted(FAULTS))
    args = parser.parse_args()
    only = [c for c in args.only.split(",") if c]
    if set(only) - set(CHECKS):
        parser.error(f"unknown checks {sorted(set(only) - set(CHECKS))}")
    chosen = only or (list(FAULTS[args.fault]) if args.fault else list(CHECKS))
    # HP3 reads what HP1 and HP2 left behind, so they run first whenever it does.
    order = [c for c in CHECKS if c in chosen or (c in ("HP1", "HP2") and "HP3" in chosen)]
    rig = Rig(args.bin, args.fault)
    failed = False
    try:
        for check in order:
            wrong = BODIES[check](rig)
            if check not in chosen:
                continue
            if wrong:
                failed = True
                print(f"FAIL {check} {NAMES[check]}: {len(wrong)} wrong; first: {wrong[0]}", flush=True)
                for line in wrong[1:6]:
                    print(f"  {line}", flush=True)
            else:
                print(f"PASS {check} {NAMES[check]}", flush=True)
    finally:
        rig.close()
    print("FAIL" if failed else "PASS")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
