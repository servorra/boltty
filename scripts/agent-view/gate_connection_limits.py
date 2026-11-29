#!/usr/bin/env python3
"""Gate for the session server's connection limits (crates/boltty-api/src/lib.rs, AGENT_CONNECTIONS and
ALL_CONNECTIONS): agent connections are capped at 32, connections that may become the owner are not, and every
connection together is capped at 1024. A window opens two owner connections per pane, so with owners counted against
32 it could not open more than about 10 tabs.

Usage: gate_connection_limits.py [--app PATH] [--fault NAME] [--keep]

No window. Each check starts its own session server with gate_agent_server.py's kit (scratch HOME and XDG folders,
PATH=/usr/bin:/bin). The gate's own connections are owner-eligible: the gate is not a program in a pane. An agent's
connections come from a helper the server runs in a pane (`run`), so the server sees a peer that descends from the
pane's process, which is never owner-eligible. The helper opens its connections one after another, sends each a
version 1 `hello`, and writes for each whether it was answered ("ok") or closed with no answer ("refused") to a JSON
file; it keeps them open until a stop file appears.

Expected results, fixed before the run:
  C1 owners     with the helper holding one agent connection: 60 tabs opened through the owner API (open_tab), and
                for each tab two more owner connections (auth with the owner token, then hello), all held open
                together (121 owner connections): every open_tab answers with a tab id, every connection's hello is
                answered, list_tabs lists all 60; the helper's connection is still answered after them.
  C2 agents     a fresh server: the helper opens 33 connections: the first 32 are "ok", the 33rd "refused"; with
                those 32 held, a new owner connection's auth and hello are still answered.

Planted fault (BOLTTY_CONTROL_FAULT, a boltty-gpui built with control-faults): owners-count-as-agents (every
connection counts against the agents' 32, as before the fix) must fail C1. It fails C2 too, and must: the gate's own
owner connection then takes one of the agents' 32, so the agent gets only 31.

Prints one "PASS Cn name" or "FAIL Cn name: why" line per check, then PASS (exit 0) or FAIL (exit 1).
"""

import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import gate_agent_server as kit

FAULT = kit.FAULT
NAMES = {"C1": "owners", "C2": "agents"}
FAULTS = {"owners-count-as-agents": "C1"}
results = {}

HELPER = r'''
import json, socket, sys, time
from pathlib import Path
path, count, out, stop = sys.argv[1], int(sys.argv[2]), Path(sys.argv[3]), Path(sys.argv[4])
held, states = [], []
for n in range(count):
    s = socket.socket(socket.AF_UNIX)
    s.settimeout(3)
    try:
        s.connect(path)
        s.sendall(b'{"v":1,"id":"1","op":"hello"}\n')
        reply = s.makefile("rb").readline()
        states.append("ok" if reply.strip().startswith(b"{") else "refused")
    except OSError:
        states.append("refused")
    held.append(s)
out.write_text(json.dumps(states))
deadline = time.monotonic() + 120
while not stop.exists() and time.monotonic() < deadline:
    time.sleep(0.1)
# The first connection once more, to show it is still served.
try:
    held[0].sendall(b'{"v":1,"id":"2","op":"hello"}\n')
    again = held[0].makefile("rb").readline()
    (out.parent / (out.name + ".again")).write_text("ok" if again.strip().startswith(b"{") else "closed")
except OSError:
    (out.parent / (out.name + ".again")).write_text("closed")
'''


def check(number, passed, why=""):
    results[number] = passed
    print(f"PASS {number} {NAMES[number]}" if passed else f"FAIL {number} {NAMES[number]}: {why}", flush=True)


class Helper:
    """The helper in a pane of `server`, opening `count` agent connections."""

    def __init__(self, server, owner, count, name):
        self.out = server.work / f"{name}.json"
        self.stop = server.work / f"{name}.stop"
        script = server.work / "helper.py"
        script.write_text(HELPER)
        self.tab = kit.pane(owner)
        owner.call(1, "run", tab_id=self.tab, argv=[kit.PYTHON, str(script), str(server.sock), str(count),
                                                     str(self.out), str(self.stop)], cwd=str(server.home))

    def states(self, seconds=20):
        if not kit.wait_for(self.out.exists, seconds):
            raise kit.Fail(f"the helper wrote no result within {seconds} s")
        return json.loads(self.out.read_text())

    def again(self):
        self.stop.write_text("")
        again = Path(str(self.out) + ".again")
        kit.wait_for(again.exists, 5)
        return again.read_text() if again.exists() else "no answer"


def answered(conn):
    try:
        conn.call(3, "hello")
        return True
    except (kit.Fail, OSError, ValueError):
        return False


def c1():
    wrong = []
    server = kit.Server()
    try:
        owner = server.owner()
        helper = Helper(server, owner, 1, "agent-peer")
        if helper.states() != ["ok"]:
            wrong.append(f"the agent peer's connection: {helper.states()}")
        tabs, refused = [], 0
        for _ in range(60):
            try:
                tabs.append(owner.call(1, "open_tab", rows=24, cols=80)["tab_id"])
            except (kit.Fail, OSError) as error:
                wrong.append(f"open_tab {len(tabs) + 1}: {error}")
                break
            for _ in range(2):
                try:
                    if not answered(server.owner()):
                        refused += 1
                except (kit.Fail, OSError):
                    refused += 1
        if refused:
            wrong.append(f"{refused} of {2 * len(tabs)} owner connections refused or unanswered")
        listed = len(owner.call(1, "list_tabs")["tabs"])
        if len(tabs) != 60 or listed < 61:
            wrong.append(f"{len(tabs)} tabs opened, list_tabs lists {listed} (60 and the helper's pane)")
        again = helper.again()
        if again != "ok":
            wrong.append(f"the agent peer's connection after them: {again}")
    except kit.Fail as error:
        wrong.append(str(error))
    finally:
        server.close()
    check("C1", not wrong, "; ".join(wrong))


def c2():
    wrong = []
    server = kit.Server()
    try:
        owner = server.owner()
        helper = Helper(server, owner, 33, "agents")
        states = helper.states()
        if states != ["ok"] * 32 + ["refused"]:
            wrong.append(f"the agent's 33 connections: {states.count('ok')} ok, then {states[32:]}; "
                         "want 32 ok and the 33rd refused")
        try:
            if not answered(server.owner()):
                wrong.append("a new owner connection is not answered while 32 agents are connected")
        except (kit.Fail, OSError) as error:
            wrong.append(f"a new owner connection while 32 agents are connected: {error}")
        helper.again()
    except kit.Fail as error:
        wrong.append(str(error))
    finally:
        server.close()
    check("C2", not wrong, "; ".join(wrong))


def main():
    if FAULT is not None and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    if not kit.APP.is_file():
        print(f"FAIL: no boltty-gpui at {kit.APP}")
        return 1
    # Both checks run under a fault too, so a run shows the fault fails its own check and no other.
    c1()
    c2()
    passed = all(results.values())
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
