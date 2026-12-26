#!/usr/bin/python3
"""The restore-agents gate's stand-in program, installed under several names (gate-agent, gate-prog, gate-wrap).

Every start appends one JSON line to $GATE_START_LOG: the name it was started as, its arguments, its folder, its pid
and the conversation it opened. `--resume ID` opens conversation ID, `--continue` the folder's latest one, anything
else a new one. Its conversations are empty files in $HOME/.gate-agent/conversations/<folder, slashes as dashes>/.

While it runs it announces its open conversation in $GATE_SESSIONS/<pid>.json, except with `--unannounced`; the line
`quit` ends it, and `new` opens a new conversation, as an agent's own command for that does. `--ignore-hangup` keeps
it alive when its terminal goes away. gate-wrap runs `gate-agent` with its own arguments and waits for it, as a
wrapper script does.
"""

import json
import os
import signal
import subprocess
import sys
import time
import uuid
from pathlib import Path


def announce(conversation: str) -> None:
    folder = Path(os.environ["GATE_SESSIONS"])
    folder.mkdir(mode=0o700, parents=True, exist_ok=True)
    temp = folder / f".{os.getpid()}.tmp"
    temp.write_text(json.dumps({"pid": os.getpid(), "sessionId": conversation, "cwd": os.getcwd()}), encoding="utf-8")
    temp.chmod(0o600)
    temp.rename(folder / f"{os.getpid()}.json")


def main() -> int:
    name, arguments = Path(sys.argv[0]).name, sys.argv[1:]
    if name == "gate-wrap":
        return subprocess.run(["gate-agent", *arguments], check=False).returncode
    if "--ignore-hangup" in arguments:
        signal.signal(signal.SIGHUP, signal.SIG_IGN)
    store = Path.home() / ".gate-agent/conversations" / os.getcwd().replace("/", "-")
    store.mkdir(parents=True, exist_ok=True)
    latest = max(store.iterdir(), key=lambda p: p.stat().st_mtime_ns, default=None)
    if "--resume" in arguments[:-1]:
        conversation = arguments[arguments.index("--resume") + 1]
    elif "--continue" in arguments and latest:
        conversation = latest.name
    else:
        conversation = str(uuid.uuid4())
    if "/" not in conversation and len(conversation) < 200:
        (store / conversation).touch()
    line = {"name": name, "argv": arguments, "cwd": os.getcwd(), "pid": os.getpid(), "conversation": conversation}
    log = os.open(os.environ["GATE_START_LOG"], os.O_WRONLY | os.O_APPEND | os.O_CREAT, 0o600)
    os.write(log, (json.dumps(line) + "\n").encode())
    announced = name == "gate-agent" and "--unannounced" not in arguments
    if announced:
        announce(conversation)
    print(f"{name} ready", flush=True)
    while True:
        try:
            said = sys.stdin.readline()
        except OSError:
            said = ""
        if not said:
            if "--ignore-hangup" in arguments:
                time.sleep(3600)
            return 0
        if said.strip() == "quit":
            (Path(os.environ["GATE_SESSIONS"]) / f"{os.getpid()}.json").unlink(missing_ok=True)
            return 0
        if said.strip() == "new" and announced:
            conversation = str(uuid.uuid4())
            (store / conversation).touch()
            announce(conversation)
            print(f"now {conversation}", flush=True)


if __name__ == "__main__":
    sys.exit(main())
