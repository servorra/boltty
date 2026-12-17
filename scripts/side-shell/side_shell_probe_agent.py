#!/usr/bin/env python3
"""Stand-in terminal agent for gate_side_shell.py.

Communicates with the gate through files in $HOME:
  ~/probe-ready         written at start: {"pid", "boltty_tab", "cwd"}
  ~/probe-got           raw bytes read from stdin, appended as they arrive
  ~/probe-ask.json      {"id", "argv", "limit"} to run a permission hook child
  ~/probe-reply-ID.json {"stdout", "stderr", "code", "seconds", "killed"}
  ~/probe-bp            "off" disables bracketed paste; "on" enables it
  ~/probe-cd            directory path to chdir into and report via OSC 7
  ~/probe-quit          exits cleanly and restores terminal modes
"""

import json
import os
import select
import socket
import subprocess
import sys
import termios
import time
import tty
from pathlib import Path

HOME = Path.home()
POLL_SECONDS = 0.05


def write_atomically(path: Path, text: str) -> None:
    tmp = path.with_name(path.name + ".tmp")
    tmp.write_text(text, encoding="utf-8")
    tmp.rename(path)


def emit_osc7(folder: str) -> None:
    host = socket.gethostname()
    os.write(1, f"\x1b]7;file://{host}{folder}\x07".encode())


def start_hook(ask: dict) -> tuple:
    proc = subprocess.Popen(
        ask["argv"],
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    return ask["id"], proc, time.monotonic(), float(ask.get("limit", 30))


def finish_hook(hook: tuple, killed: bool) -> None:
    ident, proc, started, _ = hook
    if killed:
        proc.kill()
    stdout, stderr = proc.communicate()
    reply = {
        "stdout": stdout,
        "stderr": stderr[-2000:],
        "code": proc.returncode,
        "seconds": round(time.monotonic() - started, 3),
        "killed": killed,
    }
    write_atomically(HOME / f"probe-reply-{ident}.json", json.dumps(reply))


def main() -> None:
    if os.isatty(1):
        os.write(1, b"\x1b[?2004h")
        emit_osc7(os.getcwd())
    write_atomically(
        HOME / "probe-ready",
        json.dumps({"pid": os.getpid(), "boltty_tab": os.environ.get("BOLTTY_TAB", ""), "cwd": os.getcwd()}),
    )
    print("side-shell probe agent ready", flush=True)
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
                bp_file = HOME / "probe-bp"
                if bp_file.exists():
                    mode = bp_file.read_text(encoding="utf-8").strip()
                    bp_file.unlink(missing_ok=True)
                    if os.isatty(1):
                        os.write(1, b"\x1b[?2004l" if mode == "off" else b"\x1b[?2004h")
                cd_file = HOME / "probe-cd"
                if cd_file.exists():
                    target = cd_file.read_text(encoding="utf-8").strip()
                    cd_file.unlink(missing_ok=True)
                    if target:
                        os.chdir(target)
                        if os.isatty(1):
                            emit_osc7(os.getcwd())
                for hook in list(hooks):
                    _, proc, started, limit = hook
                    over = time.monotonic() - started > limit
                    if proc.poll() is not None or over:
                        finish_hook(hook, killed=proc.poll() is None)
                        hooks.remove(hook)
    finally:
        for hook in hooks:
            finish_hook(hook, killed=True)
        if os.isatty(1):
            os.write(1, b"\x1b[?2004l")
        if saved is not None:
            termios.tcsetattr(stdin, termios.TCSADRAIN, saved)


if __name__ == "__main__":
    main()
