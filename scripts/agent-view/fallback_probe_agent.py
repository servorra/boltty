#!/usr/bin/env python3
"""A stand-in for a terminal agent without the Agent Client Protocol, for gate_agent_fallback.py.

Started in a pane from an agent tool (its command is this file), it behaves as such an agent does where the gate
needs it, with everything it sees written to files in $HOME:

  ~/probe-ready         written at start: {"pid", "boltty_tab"} (the pane's BOLTTY_TAB)
  ~/probe-got           every byte the agent reads from its terminal, appended as it arrives (raw mode, so a key
                        reaches it at once); it stays empty unless something types into the pane
  ~/probe-ask.json      written by the gate: {"id", "argv", "limit"}. The agent runs argv as its permission hook,
                        a child of the agent inheriting the pane's environment, with no stdin, and kills it after
                        `limit` seconds
  ~/probe-reply-ID.json written when that hook ends: {"stdout", "stderr", "code", "seconds", "killed"}
  ~/probe-quit          written by the gate: the agent restores its terminal and exits

Files the gate writes are renamed into place, and so are the agent's, so neither side reads half a file.
"""

import json
import os
import select
import subprocess
import sys
import termios
import time
import tty
from pathlib import Path

HOME = Path.home()
POLL_SECONDS = 0.05


def write_atomically(path, text):
    temporary = path.with_name(path.name + ".tmp")
    temporary.write_text(text, encoding="utf-8")
    temporary.rename(path)


def start_hook(ask):
    """Starts the hook the gate asked for; returns (id, process, start time, limit)."""
    process = subprocess.Popen(
        ask["argv"],
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    return ask["id"], process, time.monotonic(), float(ask.get("limit", 30))


def finish_hook(hook, killed):
    ident, process, started, _ = hook
    if killed:
        process.kill()
    stdout, stderr = process.communicate()
    reply = {
        "stdout": stdout,
        "stderr": stderr[-2000:],
        "code": process.returncode,
        "seconds": round(time.monotonic() - started, 3),
        "killed": killed,
    }
    write_atomically(HOME / f"probe-reply-{ident}.json", json.dumps(reply))


def main():
    write_atomically(
        HOME / "probe-ready", json.dumps({"pid": os.getpid(), "boltty_tab": os.environ.get("BOLTTY_TAB", "")})
    )
    print("probe agent ready", flush=True)
    stdin = sys.stdin.fileno()
    saved = termios.tcgetattr(stdin) if os.isatty(stdin) else None
    if saved is not None:
        tty.setraw(stdin)
    hooks = []
    try:
        with (HOME / "probe-got").open("ab") as got:
            while not (HOME / "probe-quit").exists():
                ready, _, _ = select.select([stdin], [], [], POLL_SECONDS)
                if ready:
                    data = os.read(stdin, 4096)
                    if not data:
                        break
                    got.write(data)
                    got.flush()
                ask_file = HOME / "probe-ask.json"
                if ask_file.exists():
                    taken = ask_file.with_name("probe-ask.taken.json")
                    ask_file.rename(taken)
                    hooks.append(start_hook(json.loads(taken.read_text(encoding="utf-8"))))
                for hook in list(hooks):
                    _, process, started, limit = hook
                    over = time.monotonic() - started > limit
                    if process.poll() is not None or over:
                        finish_hook(hook, killed=process.poll() is None)
                        hooks.remove(hook)
    finally:
        for hook in hooks:
            finish_hook(hook, killed=True)
        if saved is not None:
            termios.tcsetattr(stdin, termios.TCSADRAIN, saved)


if __name__ == "__main__":
    main()
