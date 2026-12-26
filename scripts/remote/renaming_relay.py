#!/usr/bin/env python3
"""Runs a remote command with one word in its traffic replaced by another of the same length, both ways.

Usage: renaming_relay.py OWN NAMED COMMAND...

What COMMAND writes reaches the client with OWN replaced by NAMED; what the client sends reaches COMMAND with NAMED
replaced by OWN. So a real session server on the host works in OWN while the window is told of NAMED, as a hostile
host's server could tell it. The lengths must be equal: the lanes' frames count their bytes.
"""

from __future__ import annotations

import os
import select
import subprocess
import sys
import threading

HOLD_S = 0.05


def relay(source: int, target: int, old: bytes, new: bytes) -> None:
    """Copies until the end of `source`. A chunk that ends within `old` waits for the next one, for HOLD_S at most."""
    held = b""
    while True:
        if held and not select.select([source], [], [], HOLD_S)[0]:
            os.write(target, held)
            held = b""
            continue
        chunk = os.read(source, 65536)
        data = (held + chunk).replace(old, new)
        held = b""
        if chunk:
            for size in range(len(old) - 1, 0, -1):
                if data.endswith(old[:size]):
                    data, held = data[:-size], data[-size:]
                    break
        while data:
            data = data[os.write(target, data) :]
        if not chunk:
            os.close(target)
            return


def main() -> int:
    own, named = (word.encode() for word in sys.argv[1:3])
    if len(own) != len(named):
        raise SystemExit("the two words must have the same length")
    command = subprocess.Popen(sys.argv[3:], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    threading.Thread(target=relay, args=(0, os.dup(command.stdin.fileno()), named, own), daemon=True).start()
    command.stdin.close()
    relay(command.stdout.fileno(), 1, own, named)
    return command.wait()


if __name__ == "__main__":
    sys.exit(main())
