"""Ending what a gate started: every process of this user that names one of the gate's own folders.

A gate's helpers can outlive the objects that started them: a server that the ssh bridge starts keeps running after
the bridge ends, and a `setsid -f` helper leaves its pane's process group. Both still name the gate's folder in their
command line, working folder, program path or environment, which is how they are found here.
"""

from __future__ import annotations

import os
import pwd
import signal
import time
from pathlib import Path


def processes_under(folders: list[Path]) -> list[int]:
    """This user's processes (not this program or its parents) whose command line, working folder, program or
    environment names one of `folders`. A process whose HOME is the user's real home is never one of them: a gate's
    servers, panes and helpers all run with a private HOME, and the user's own session server and shells do not."""
    marks = [str(folder).encode() for folder in folders]
    own_home = f"HOME={pwd.getpwuid(os.getuid()).pw_dir}\0".encode()
    spared = {os.getpid()}
    pid = os.getppid()
    while pid > 1:
        spared.add(pid)
        try:
            pid = int(Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()[1])
        except (OSError, ValueError, IndexError):
            break
    found = []
    for entry in Path("/proc").iterdir():
        if not entry.name.isdigit() or int(entry.name) in spared:
            continue
        try:
            if entry.stat().st_uid != os.getuid():
                continue
            seen = [(entry / "cmdline").read_bytes(), (entry / "environ").read_bytes()]
        except OSError:
            continue
        for link in ("cwd", "exe"):
            try:
                seen.append(os.readlink(entry / link).encode())
            except OSError:
                pass
        environ = seen[1]
        if environ.startswith(own_home) or b"\0" + own_home in environ:
            continue
        if any(mark in text for mark in marks for text in seen):
            found.append(int(entry.name))
    return found


def end_processes_under(folders: list[Path], grace: float = 2.0) -> list[int]:
    """SIGTERM to every process `processes_under` finds, SIGKILL to those still there after `grace` seconds.
    Returns the pids that were found."""
    pids = processes_under(folders)
    for pid in pids:
        try:
            os.kill(pid, signal.SIGTERM)
        except ProcessLookupError:
            pass
    deadline = time.monotonic() + grace
    while time.monotonic() < deadline and any(Path(f"/proc/{pid}").exists() for pid in pids):
        time.sleep(0.05)
    for pid in processes_under(folders):
        try:
            os.kill(pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
    return pids
