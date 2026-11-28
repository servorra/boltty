#!/usr/bin/env python3
"""Gate for Boltty's bash integration in a nested bash: crates/boltty-core/src/shell/boltty.bash sourced from
~/.bashrc with the line the docs offer,

    [ -n "$BOLTTY_SHELL_DIR" ] && . "$BOLTTY_SHELL_DIR/boltty.bash"

Usage: gate_nested_bash.py [--fault double-load] [--keep]

The pane's bash is started exactly as the session server starts it (crates/boltty-core/src/shell.rs): `bash
--init-file <dir>/boltty.bash -i` on a pseudo-terminal, with BOLTTY_SHELL_DIR=<dir> and BOLTTY_TAB set, in a clean
environment (HOME a fixture folder, PATH=/usr/bin:/bin, TERM=xterm-256color). <dir> holds the repository's
boltty.bash as the server writes it. No mode file, so the prompt is classic: the fixture's PS1 between the marks.
The session API keeps no raw bytes, so the gate reads the pseudo-terminal itself: every OSC 133 mark, in order, as
the letter after "133;" (A, B, C or D).

The fixture's ~/.bashrc sets PS1 to "g> " and then holds the line above. Each step sends one line and reads until the
shell has printed its prompt and then nothing for 0.7 s (at most 10 s).

Expected marks, fixed before the run:
  S1 start       the pane's bash starting (it reads ~/.bashrc, which sources boltty.bash a second time): A B, once
                 each. No D: D closes only a command this shell started (its C), so a nested bash's first prompt
                 does not close the outer command it runs in.
  S2 outer       `echo s2-outer` in the pane's bash: C D A B, each once.
  S3 nested      `bash -i`: C (the outer command starts), then the nested bash's first prompt, which has the marks
                 only if BOLTTY_SHELL_DIR reached it and its ~/.bashrc line loaded boltty.bash: A B, and no D that
                 would close the outer command. In all C A B.
  S4 inner       `echo s4-inner` in the nested bash: C D A B, each once.
  S5 exit        `exit` ends the nested bash and the outer `bash -i` command: C D A B. The nested bash prints C as
                 `exit` starts (bash prints PS0 before every command, `exit` included) and no D; the outer prompt's
                 D, then A and B, close both, once each.
  S6 resourced   `. ~/.bashrc` in the pane's bash, then `echo s6-again`: the first gives C D A B; the second still
                 C D A B (sourcing the rc again adds no second precmd or C mark).
  S7 empty       an empty line (Enter alone) in the pane's bash: A B, no C and no D (no command ran).

Prints one "PASS Sn name" or "FAIL Sn name: why" line per step, then PASS (exit 0) or FAIL (exit 1). The planted
fault double-load copies boltty.bash without its load guard (the line testing __boltty_loaded and
__boltty_reading_rc): the pane's bash then loads the marks twice, and S2, S3 and S6 show a doubled C mark.
"""

import os
import pty
import re
import select
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
SOURCE = REPO / "crates" / "boltty-core" / "src" / "shell" / "boltty.bash"
GUARD = "if [[ -n ${__boltty_loaded-} || -n ${__boltty_reading_rc-} ]]; then return 0; fi\n"
RC_LINE = '[ -n "$BOLTTY_SHELL_DIR" ] && . "$BOLTTY_SHELL_DIR/boltty.bash"\n'
MARK = re.compile(rb"\x1b\]133;([ABCD])[^\x07\x1b]*(?:\x07|\x1b\\)")
QUIET_SECONDS = 0.7
STEP_SECONDS = 10.0

ARGS = sys.argv[1:]
FAULT = ARGS[ARGS.index("--fault") + 1] if "--fault" in ARGS else None
KEEP = "--keep" in ARGS

STEPS = [
    ("S1", "start", None, "AB"),
    ("S2", "outer", "echo s2-outer", "CDAB"),
    ("S3", "nested", "bash -i", "CAB"),
    ("S4", "inner", "echo s4-inner", "CDAB"),
    ("S5", "exit", "exit", "CDAB"),
    ("S6", "resourced", ". ~/.bashrc", "CDAB"),
    ("S6", "resourced", "echo s6-again", "CDAB"),
    ("S7", "empty", "", "AB"),
]


def integration(folder: Path) -> None:
    """Writes boltty.bash into the shell folder as the server does; under the fault, without its load guard."""
    text = SOURCE.read_text()
    if FAULT == "double-load":
        if text.count(GUARD) != 1:
            sys.exit(f"FAIL: the load guard line is not in {SOURCE} exactly once")
        text = text.replace(GUARD, "")
    elif FAULT is not None:
        sys.exit(f"FAIL: unknown fault {FAULT!r}")
    (folder / "boltty.bash").write_text(text)


def read_step(fd: int) -> bytes:
    """Reads until a prompt's B mark has come and then nothing for QUIET_SECONDS, or STEP_SECONDS pass."""
    got = b""
    deadline = time.monotonic() + STEP_SECONDS
    last = time.monotonic()
    while time.monotonic() < deadline:
        ready, _, _ = select.select([fd], [], [], 0.1)
        if ready:
            try:
                chunk = os.read(fd, 65536)
            except OSError:
                break
            if not chunk:
                break
            got += chunk
            last = time.monotonic()
        elif b"\x1b]133;B" in got and time.monotonic() - last >= QUIET_SECONDS:
            break
    return got


def main() -> int:
    work = Path(tempfile.mkdtemp(prefix="boltty-nested-bash-"))
    home, shell_dir = work / "home", work / "shell"
    home.mkdir()
    shell_dir.mkdir()
    (home / ".bashrc").write_text("PS1='g> '\n" + RC_LINE)
    integration(shell_dir)
    env = {
        "HOME": str(home),
        "PATH": "/usr/bin:/bin",
        "TERM": "xterm-256color",
        "LANG": "C.UTF-8",
        "BOLTTY_SHELL_DIR": str(shell_dir),
        "BOLTTY_TAB": "gate-tab",
    }
    leader, follower = pty.openpty()
    shell = subprocess.Popen(
        ["bash", "--init-file", str(shell_dir / "boltty.bash"), "-i"],
        stdin=follower,
        stdout=follower,
        stderr=follower,
        env=env,
        cwd=home,
        start_new_session=True,
    )
    os.close(follower)
    # Step number -> (name, first failure or None); S6 has two lines and fails on the first wrong one.
    results: dict[str, tuple[str, str | None]] = {}
    try:
        for number, name, line, expected in STEPS:
            if line is not None:
                os.write(leader, line.encode() + b"\r")
            marks = "".join(m.decode() for m in MARK.findall(read_step(leader)))
            failure = results.get(number, (name, None))[1]
            if failure is None and marks != expected:
                failure = f"after {line or 'the start'!r} the marks are {marks!r}, want {expected!r}"
            results[number] = (name, failure)
    finally:
        try:
            os.write(leader, b"exit\rexit\r")
        except OSError:
            pass
        try:
            shell.wait(timeout=3)
        except subprocess.TimeoutExpired:
            shell.kill()
            shell.wait()
        os.close(leader)
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)
    for number, (name, failure) in results.items():
        print(f"PASS {number} {name}" if failure is None else f"FAIL {number} {name}: {failure}")
    passed = all(failure is None for _, failure in results.values())
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1

if __name__ == "__main__":
    sys.exit(main())
