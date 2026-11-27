#!/usr/bin/env python3
"""Check that gates starting private X displays at the same moment never share or lose one.

Usage: check_parallel_displays.py [--fault old-picker] [--starts N]

N processes (8 by default) wait at a barrier, then each starts a private Xvfb at once, keeps it for 2 s and stops it.
Expected, fixed before the run: every process gets a display; the N displays are all different; for each, the
listening abstract socket @/tmp/.X11-unix/X<N> belongs to that process's own Xvfb, so no gate drives another gate's
server. Prints each start's display, then PASS or FAIL.

--fault old-picker starts displays the way the harnesses did before boltty_gate_app.start_xvfb: pick the first number
that looks free, start Xvfb on it and take whatever its -displayfd reports. Processes then pick the same number, the
Xvfbs that lose it exit, and their processes are left with no display: the check must FAIL.
"""

import multiprocessing
import os
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import boltty_gate_app as gate_app  # scripts/, the harnesses' shared helpers

ARGS = sys.argv[1:]
FAULT = ARGS[ARGS.index("--fault") + 1] if "--fault" in ARGS else None
STARTS = int(ARGS[ARGS.index("--starts") + 1]) if "--starts" in ARGS else 8
SCREEN = "320x240x24"
HOLD_SECONDS = 2.0


def old_start():
    """The pick-then-start of the harnesses before start_xvfb."""
    abstract = gate_app.abstract_x_displays()
    number = next(n for n in range(100, 200) if gate_app.display_free(n, abstract))
    read_end, write_end = os.pipe()
    process = subprocess.Popen(
        [
            "Xvfb",
            f":{number}",
            "-displayfd",
            str(write_end),
            "-screen",
            "0",
            SCREEN,
            "-nolisten",
            "tcp",
        ],
        pass_fds=(write_end,),
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    os.close(write_end)
    display = ":" + os.read(read_end, 32).decode().strip()
    os.close(read_end)
    return process, display


def socket_owner(display, pid):
    """Whether process `pid` holds the listening abstract socket of `display` (@/tmp/.X11-unix/X<N>), the one X
    clients connect to: then the display is that process's server."""
    name = f"@/tmp/.X11-unix/X{display[1:]}"
    inodes = {
        line.split()[6]
        for line in Path("/proc/net/unix").read_text().splitlines()[1:]
        if line.split()[-1] == name and line.split()[5] == "01"
    }
    try:
        held = {os.readlink(f"/proc/{pid}/fd/{fd}") for fd in os.listdir(f"/proc/{pid}/fd")}
    except OSError:
        return False
    return any(f"socket:[{inode}]" in held for inode in inodes)


def start(barrier, results):
    barrier.wait()
    process, display = (
        old_start() if FAULT == "old-picker" else gate_app.start_xvfb(SCREEN)
    )
    owned = display != ":" and socket_owner(display, process.pid)
    results.put((os.getpid(), display, process.pid, owned))
    time.sleep(HOLD_SECONDS)
    if process.poll() is None:
        process.terminate()
    process.wait(timeout=10)


def main():
    barrier = multiprocessing.Barrier(STARTS)
    results = multiprocessing.Queue()
    workers = [
        multiprocessing.Process(target=start, args=(barrier, results))
        for _ in range(STARTS)
    ]
    for worker in workers:
        worker.start()
    got = [results.get(timeout=60) for _ in workers]
    for worker in workers:
        worker.join(timeout=30)
    problems = []
    displays = [display for _, display, _, _ in got]
    for _, display, xvfb, owned in got:
        if display == ":":
            problems.append(f"Xvfb {xvfb} reported no display")
        elif not owned:
            problems.append(f"{display} is not served by this start's Xvfb {xvfb}")
    shared = sorted({d for d in displays if d != ":" and displays.count(d) > 1})
    if shared:
        problems.append(f"displays given to more than one start: {shared}")
    for _, display, xvfb, owned in sorted(got, key=lambda g: g[1]):
        print(f"  {display} xvfb {xvfb} {'its own' if owned else 'NOT its own'}")
    print("PASS" if not problems else "FAIL: " + "; ".join(problems))
    return 0 if not problems else 1


if __name__ == "__main__":
    sys.exit(main())
