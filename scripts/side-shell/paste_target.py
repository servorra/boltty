#!/usr/bin/env python3
"""A full-screen program that is not an agent, for the side-shell gate's "Paste into pane" checks.

It takes the alternate screen and raw mode, turns bracketed paste on, draws one banner line, writes
$HOME/target-ready once it is up, and appends every byte it reads to $HOME/target-got. It never echoes anything, so
its screen stays the banner whatever it receives. A file $HOME/target-quit ends it.
"""

import os
import select
import sys
import termios
import tty
from pathlib import Path

HOME = Path(os.environ["HOME"])
BANNER = b"PASTE-TARGET-SCREEN"

fd = sys.stdin.fileno()
old = termios.tcgetattr(fd)
got = HOME / "target-got"
quit_file = HOME / "target-quit"
try:
    tty.setraw(fd)
    os.write(1, b"\x1b[?1049h\x1b[?2004h\x1b[H\x1b[2J" + BANNER)
    got.write_bytes(b"")
    (HOME / "target-ready").write_text(str(os.getpid()), encoding="utf-8")
    while not quit_file.exists():
        if select.select([fd], [], [], 0.1)[0]:
            data = os.read(fd, 65536)
            if not data:
                break
            with got.open("ab") as stream:
                stream.write(data)
finally:
    os.write(1, b"\x1b[?2004l\x1b[?1049l")
    termios.tcsetattr(fd, termios.TCSADRAIN, old)
