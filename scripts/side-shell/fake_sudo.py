#!/usr/bin/env python3
"""Stand-in for sudo asking for a password in cooked echo-off mode.

Writes the received password only to $FAKE_SUDO_OUT so the gate can verify delivery
without the password ever appearing on stdout, in terminal output, or in logs.
"""

import os
import sys
import termios
from pathlib import Path


def main() -> None:
    fd = sys.stdin.fileno()
    saved = termios.tcgetattr(fd) if os.isatty(fd) else None
    try:
        if saved is not None:
            attrs = termios.tcgetattr(fd)
            attrs[3] = (attrs[3] | termios.ICANON) & ~termios.ECHO
            termios.tcsetattr(fd, termios.TCSANOW, attrs)
        os.write(1, b"[sudo] password for dev: ")
        line = sys.stdin.readline().rstrip("\r\n")
    finally:
        if saved is not None:
            termios.tcsetattr(fd, termios.TCSADRAIN, saved)
    out_path = os.environ.get("FAKE_SUDO_OUT")
    if out_path:
        Path(out_path).write_text(line, encoding="utf-8")
    os.write(1, b"\nfake-sudo: ok\n")


if __name__ == "__main__":
    main()
