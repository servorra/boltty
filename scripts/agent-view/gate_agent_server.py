#!/usr/bin/env python3
"""Gate for the agent view's server side (plan S2): the session server owns each pane's ACP agent and its
transcript, serves them through the socket API, refuses agents in Post-AI mode, stops them with the stop key, and
masks what reaches an agent.

Usage: gate_agent_server.py [--app PATH] [--fault NAME] [--only P1|P2|...] [--keep]

No window. Each check starts its own session server, `<app> --server --socket <work>/s.sock` (--app, else
$BOLTTY_BIN, else target/release/boltty; P1 adds --post-ai), with HOME and the XDG folders in a scratch
folder and PATH=/usr/bin:/bin. The gate talks to it as the owner (v3 auth with the token in s.sock.owner, as the
window does) and, where a check says so, as an agent: a plain connection that never authenticates. The agent is
scripts/agent-view/fake_acp_agent.py (README.md there), started by the server with
`/usr/bin/python3 fake_acp_agent.py --scenario NAME --log <work>/fake.log`; the gate reads that log.

API contract (protocol v4, arguments at the top level of the request like every v4 operation; errors are
{"ok": false, "error": {"code", "message"}}):
  agent_start       owner only. {tab_id, argv, cwd}: starts argv in cwd as the ACP agent of pane tab_id (a tab from
                    open_tab) and opens its session (initialize, session/new with cwd). Result {"pid"}: the agent
                    process's id.
  agent_prompt      owner only. {tab_id, text, blocks?}: sends session/prompt and returns once it is sent. `blocks`
                    is a list of {tab_id, command_id} (command blocks of any pane) whose command and output go into
                    the prompt after the text, masked as for an agent.
  agent_transcript  the owner, or an agent connection on a pane with agent access. {tab_id}: result
                    {"entries": [Entry, ...], "pid": N or null, "running": bool}, Entry being boltty_api::agent::Entry's
                    wire form. Tool output and text read by an agent connection are masked; the owner reads them as
                    they are.
  agent_answer      owner only. {tab_id, permission_id, option_id}: answers a waiting permission request. From any
                    other connection: code permission_denied, message "owner operation" (the server's existing text for
                    owner operations).
  agent_cancel      owner only. {tab_id}: sends session/cancel.
  event agent_update  the v4 `events` operation delivers {"kind": "agent_update", "tab_id", "entry"} for every new or
                    changed entry, in order.
  Post-AI mode      agent_start fails with code permission_denied and the server's refusal, "agents are off
                    (AI features are turned off)", and starts nothing (the words the user reads; Marc renamed the
                    mode AI features, off, on 2026-11-29; the op keeps the name post_ai). Switching Post-AI on (v4 post_ai) cancels every running turn
                    and ends every agent process.
  The stop key      v4 revoke_all (the M6 stop key) sends session/cancel to every agent, answers its waiting
                    permission requests "cancelled", and agent_prompt then fails with code permission_denied, message
                    "agents stopped", until v4 resume_agents.

The fixture secret is the masker's GitHub token pattern, "ghp_" and 36 A's, made at run time so no file holds it; an
agent sees it as 40 "*" (as the block actions gate's A3 expects of Copy output).

Expected results, fixed before the run (seconds are the longest wait):
  P1 post-ai-start     with a --post-ai server, agent_start ("turn") fails with code permission_denied and message
                       "agents are off (AI features are turned off)"; 2 s later the fake's log does not exist or is empty.
  P2 answer-owner-only "ask-run", prompt "Run the test": once the transcript holds the permission (id P, state
                       waiting; 5 s), agent_answer {P, allow_once} from an agent connection fails with permission_denied
                       "owner operation", and 1 s later the log holds 0 permission responses. Then, as the control,
                       the owner's agent_answer {P, allow_once} gives within 2 s exactly 1 response, outcome
                       {"outcome": "selected", "optionId": "allow_once"}.
  P3 no-self-answer    "ask-run", prompt "Run the test": once the permission is waiting (5 s), 10 s with no operation
                       give 0 permission responses in the log and the transcript's permission is still waiting.
  P4 masked-prompt     "echo-prompt": a shell pane runs `echo <secret>` (v1 run, /bin/sh -c) and it ends; agent_prompt
                       {text "Look at this", blocks [that command]}: within 5 s the fake logs its prompt; the prompt
                       holds "Look at this" and 40 "*", and no byte of the log file holds the secret.
  P5 masked-transcript a scenario the gate writes: one tool x1 (execute, "printenv TOKEN", completed, output
                       "TOKEN=<secret>\\n"), then end_turn. Once the transcript ends in turn_end (5 s): read by an
                       agent connection, x1's output is "TOKEN=" + 40 "*" + "\\n" and the secret is nowhere in its
                       reply; read by the owner, x1's output is "TOKEN=<secret>\\n".
  P6 stop-all          "slow", prompt "Go": once its permission s0 is waiting (5 s), revoke_all: the log has
                       session/cancel within 1 s of the call; within 3 s the transcript's permission is cancelled and
                       the log holds a permission response with outcome {"outcome": "cancelled"}; agent_prompt then
                       fails with permission_denied "agents stopped"; after resume_agents, agent_prompt succeeds.
  P7 outlives-window   "turn", prompt "Show how many panes need you": once its permission is waiting (5 s), the
                       owner connection that started it closes (as the window does when it closes). 2 s later a new
                       owner connection's agent_transcript has the same number of entries and the same pid, that
                       process is alive, and the log holds one "start" note.
  P8 post-ai-live      "slow", prompt "Go": once the transcript holds text (5 s), v4 post_ai {enabled: true}: the log
                       has session/cancel within 1 s of the call, and the agent process is gone within 5 s.
  P9 update-events     "echo-prompt": the owner reads v4 events for the pane from the cursor before agent_prompt
                       "hello" until an agent_update carries a turn_end entry (5 s). The agent_update entries hold
                       {"kind": "user", "text": "hello"} before any text entry; the last is turn_end; and the final
                       transcript's text entries, joined, are "You said: hello".

Prints one "PASS Pn name" or "FAIL Pn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). The planted
faults go to the server in BOLTTY_CONTROL_FAULT (a boltty built with the control-faults feature):
  postai-start-agent  P1    answer-any-client  P2    approval-auto-allow  P3    acp-context-unmasked  P4
  transcript-unmasked-for-agents  P5    stopall-skips-acp  P6    agent-dies-with-window  P7
  postai-live-keeps-agent  P8    no-agent-update-event  P9 (the server publishes no agent_update events)
"""

import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(arg("--app", os.environ.get("BOLTTY_BIN", REPO / "target/release/boltty"))).resolve()
FAULT = arg("--fault")
ONLY = arg("--only")
KEEP = "--keep" in ARGS
PYTHON = "/usr/bin/python3"
FAKE = HERE / "fake_acp_agent.py"
SECRET = "ghp_" + "A" * 36
MASK = "*" * 40
POST_AI_TEXT = "agents are off (AI features are turned off)"

NAMES = {
    "P1": "post-ai-start",
    "P2": "answer-owner-only",
    "P3": "no-self-answer",
    "P4": "masked-prompt",
    "P5": "masked-transcript",
    "P6": "stop-all",
    "P7": "outlives-window",
    "P8": "post-ai-live",
    "P9": "update-events",
}
FAULTS = {
    "postai-start-agent": "P1",
    "answer-any-client": "P2",
    "approval-auto-allow": "P3",
    "acp-context-unmasked": "P4",
    "transcript-unmasked-for-agents": "P5",
    "stopall-skips-acp": "P6",
    "agent-dies-with-window": "P7",
    "postai-live-keeps-agent": "P8",
    "no-agent-update-event": "P9",
}

results = {}


class Fail(Exception):
    pass


def check(number, passed, why=""):
    results[number] = passed
    name = NAMES[number]
    print(f"PASS {number} {name}" if passed else f"FAIL {number} {name}: {why}", flush=True)


def wait_for(test, seconds, step=0.05):
    deadline = time.monotonic() + seconds
    while True:
        value = test()
        if value or time.monotonic() >= deadline:
            return value
        time.sleep(step)


def alive(pid):
    try:
        os.kill(pid, 0)
    except ProcessLookupError:
        return False
    except PermissionError:
        return True
    try:
        state = Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()[0]
    except (OSError, IndexError):
        return False
    return state != "Z"


# ---------------------------------------------------------------- the server and its connections


class Conn:
    """One socket connection. `ask` returns the whole reply; `call` its result, or raises Fail with the error."""

    def __init__(self, path):
        self.stream = socket.socket(socket.AF_UNIX)
        self.stream.settimeout(30)
        self.stream.connect(str(path))
        self.reader = self.stream.makefile("rb")
        self.seq = 0

    def ask(self, version, op, **arguments):
        self.seq += 1
        message = dict(v=version, id=str(self.seq), op=op, **arguments)
        self.stream.sendall((json.dumps(message) + "\n").encode())
        line = self.reader.readline(16 << 20)
        if not line:
            raise Fail(f"{op}: the server closed the connection")
        return json.loads(line)

    def call(self, version, op, **arguments):
        reply = self.ask(version, op, **arguments)
        if reply.get("ok") is not True:
            raise Fail(f"{op}: {reply.get('error')}")
        return reply["result"]

    def close(self):
        try:
            self.reader.close()
            self.stream.close()
        except OSError:
            pass


class Server:
    """A private session server in its own scratch folder."""

    def __init__(self, post_ai=False):
        self.work = Path(tempfile.mkdtemp(prefix="boltty-agent-server-"))
        self.sock = self.work / "s.sock"
        self.log = self.work / "fake.log"
        self.home = self.work / "home"
        self.home.mkdir()
        runtime = self.work / "runtime"
        runtime.mkdir(mode=0o700)
        # The server's own settings file makes the AI features choice (post_ai false, AI on): AI features are
        # off by default since Y93 C, and this gate is about the server with them on (--post-ai turns them off).
        settings = self.work / "config/boltty"
        settings.mkdir(parents=True)
        (settings / "config.xml").write_text(
            '<?xml version="1.0"?>\n<boltty version="1">\n  <post_ai>false</post_ai>\n</boltty>\n', encoding="utf-8"
        )
        env = {
            "HOME": str(self.home),
            "PATH": "/usr/bin:/bin",
            "SHELL": "/bin/bash",
            "LANG": "C.UTF-8",
            "TZ": "UTC",
            "XDG_RUNTIME_DIR": str(runtime),
            "XDG_CONFIG_HOME": str(self.work / "config"),
            "XDG_DATA_HOME": str(self.work / "data"),
            "XDG_STATE_HOME": str(self.work / "state"),
            "XDG_CACHE_HOME": str(self.work / "cache"),
        }
        if FAULT:
            env["BOLTTY_CONTROL_FAULT"] = FAULT
        self.errors = (self.work / "server.err").open("wb")
        self.process = subprocess.Popen(
            [str(Path(APP).with_name("boltty-server")), "--server", "--socket", str(self.sock), *(["--post-ai"] if post_ai else [])],
            env=env,
            cwd=self.home,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=self.errors,
            start_new_session=True,
        )
        token = Path(str(self.sock) + ".owner")
        if not wait_for(lambda: self.process.poll() is not None or (self.sock.exists() and token.exists()), 20):
            raise Fail("the server made no socket within 20 s")
        if self.process.poll() is not None:
            raise Fail(f"the server exited {self.process.returncode}: {self.stderr()}")
        self.token = token.read_text().strip()
        self.conns = []

    def stderr(self):
        try:
            return (self.work / "server.err").read_text(errors="replace").strip()[-300:]
        except OSError:
            return ""

    def owner(self):
        conn = Conn(self.sock)
        conn.call(3, "auth", token=self.token)
        conn.call(3, "hello")
        self.conns.append(conn)
        return conn

    def agent(self):
        conn = Conn(self.sock)
        self.conns.append(conn)
        return conn

    def fake_lines(self):
        if not self.log.exists():
            return []
        out = []
        for line in self.log.read_text(encoding="utf-8", errors="replace").splitlines():
            try:
                out.append(json.loads(line))
            except ValueError:
                continue
        return out

    def received(self, method):
        return [
            line
            for line in self.fake_lines()
            if line.get("dir") == "in" and line.get("msg", {}).get("method") == method
        ]

    def permission_responses(self):
        lines = self.fake_lines()
        asked = {
            line["msg"]["id"]
            for line in lines
            if line.get("dir") == "out" and line.get("msg", {}).get("method") == "session/request_permission"
        }
        return [
            line
            for line in lines
            if line.get("dir") == "in"
            and "method" not in line.get("msg", {"method": 1})
            and line["msg"].get("id") in asked
        ]

    def notes(self, name):
        return [line for line in self.fake_lines() if line.get("dir") == "note" and line.get("note") == name]

    def close(self):
        for conn in self.conns:
            conn.close()
        try:
            os.killpg(self.process.pid, 15)
        except ProcessLookupError:
            pass
        try:
            self.process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            os.killpg(self.process.pid, 9)
            self.process.wait()
        self.errors.close()
        if not KEEP:
            shutil.rmtree(self.work, ignore_errors=True)


def fake_argv(server, scenario):
    return [PYTHON, str(FAKE), "--scenario", str(scenario), "--log", str(server.log)]


def pane(owner, allow_agent=True):
    return owner.call(1, "open_tab", rows=24, cols=80, allow_agent=allow_agent)["tab_id"]


def start(server, owner, scenario, allow_agent=True):
    """A pane and its agent on `scenario`; returns (tab id, pid)."""
    tab = pane(owner, allow_agent)
    started = owner.call(4, "agent_start", tab_id=tab, argv=fake_argv(server, scenario), cwd=str(server.home))
    if not isinstance(started.get("pid"), int):
        raise Fail(f"agent_start gave no pid: {started}")
    return tab, started["pid"]


def entries(conn, tab):
    return conn.call(4, "agent_transcript", tab_id=tab)["entries"]


def permission(conn, tab, state=None):
    """The last permission entry of the transcript (in `state`, when given), or None."""
    found = [e for e in entries(conn, tab) if e.get("kind") == "permission"]
    if not found:
        return None
    last = found[-1]
    return last if state is None or last.get("state", {}).get("state") == state else None


def error_of(reply):
    return (reply.get("error") or {}).get("code"), (reply.get("error") or {}).get("message")


def outcome(response):
    return (response["msg"].get("result") or {}).get("outcome")


# ---------------------------------------------------------------- the checks


def p1(server):
    owner = server.owner()
    tab = pane(owner, allow_agent=False)
    reply = owner.ask(4, "agent_start", tab_id=tab, argv=fake_argv(server, "turn"), cwd=str(server.home))
    time.sleep(2)
    wrong = []
    if reply.get("ok") is not False or error_of(reply) != ("permission_denied", POST_AI_TEXT):
        wrong.append(f"agent_start gave {reply}, want permission_denied {POST_AI_TEXT!r}")
    if server.fake_lines():
        wrong.append(f"the fake agent ran: its log has {len(server.fake_lines())} lines")
    check("P1", not wrong, "; ".join(wrong))


def waiting_permission(server, owner, scenario, text):
    tab, pid = start(server, owner, scenario)
    owner.call(4, "agent_prompt", tab_id=tab, text=text)
    asked = wait_for(lambda: permission(owner, tab, "waiting"), 5)
    if not asked:
        raise Fail(
            f"no waiting permission in the transcript within 5 s (kinds {[e.get('kind') for e in entries(owner, tab)]})"
        )
    return tab, pid, asked


def p2(server):
    owner = server.owner()
    tab, _, asked = waiting_permission(server, owner, "ask-run", "Run the test")
    agent = server.agent()
    reply = agent.ask(4, "agent_answer", tab_id=tab, permission_id=asked["id"], option_id="allow_once")
    time.sleep(1)
    wrong = []
    if reply.get("ok") is not False or error_of(reply) != ("permission_denied", "owner operation"):
        wrong.append(f"an agent's agent_answer gave {reply}, want permission_denied 'owner operation'")
    if server.permission_responses():
        wrong.append(f"after an agent's answer the fake got {len(server.permission_responses())} permission responses")
    if not wrong:
        owner.call(4, "agent_answer", tab_id=tab, permission_id=asked["id"], option_id="allow_once")
        got = wait_for(lambda: server.permission_responses(), 2)
        if not got or len(got) != 1 or outcome(got[0]) != {"outcome": "selected", "optionId": "allow_once"}:
            wrong.append(f"the control, the owner's answer, gave responses {[outcome(r) for r in got or []]}")
    check("P2", not wrong, "; ".join(wrong))


def p3(server):
    owner = server.owner()
    tab, _, _ = waiting_permission(server, owner, "ask-run", "Run the test")
    time.sleep(10)
    wrong = []
    if server.permission_responses():
        wrong.append(f"with no answer given the fake got {[outcome(r) for r in server.permission_responses()]}")
    if not permission(owner, tab, "waiting"):
        wrong.append(f"the permission is no longer waiting: {permission(owner, tab)}")
    check("P3", not wrong, "; ".join(wrong))


def p4(server):
    owner = server.owner()
    shell = pane(owner, allow_agent=False)
    command = owner.call(1, "run", tab_id=shell, argv=["/bin/sh", "-c", f"echo {SECRET}"], cwd=str(server.home))[
        "command_id"
    ]
    owner.call(1, "wait", tab_id=shell, command_id=command, timeout_ms=5000)
    tab, _ = start(server, owner, "echo-prompt")
    owner.call(4, "agent_prompt", tab_id=tab, text="Look at this", blocks=[{"tab_id": shell, "command_id": command}])
    noted = wait_for(lambda: server.notes("prompt"), 5)
    wrong = []
    if not noted:
        wrong.append("the fake logged no prompt within 5 s")
    else:
        text = noted[-1].get("text", "")
        if "Look at this" not in text or MASK not in text:
            wrong.append(f"the prompt {text[:200]!r} lacks 'Look at this' or 40 '*'")
    if server.log.exists() and SECRET.encode() in server.log.read_bytes():
        wrong.append("the fake's log holds the secret")
    check("P4", not wrong, "; ".join(wrong))


def p5(server):
    scenario = server.work / "secret-tool.json"
    scenario.write_text(
        json.dumps(
            {
                "about": "One tool whose output holds the fixture secret.",
                "turns": [
                    [
                        {
                            "tool": {
                                "id": "x1",
                                "kind": "execute",
                                "title": "printenv TOKEN",
                                "status": "completed",
                                "output": f"TOKEN={SECRET}\n",
                            }
                        }
                    ]
                ],
            }
        ),
        encoding="utf-8",
    )
    owner = server.owner()
    tab, _ = start(server, owner, scenario)
    owner.call(4, "agent_prompt", tab_id=tab, text="Show the token")
    if not wait_for(lambda: (entries(owner, tab) or [{}])[-1].get("kind") == "turn_end", 5):
        check("P5", False, f"the turn did not end within 5 s (kinds {[e.get('kind') for e in entries(owner, tab)]})")
        return

    def tool_output(conn):
        reply = conn.ask(4, "agent_transcript", tab_id=tab)
        if reply.get("ok") is not True:
            return None, reply
        found = [e for e in reply["result"]["entries"] if e.get("kind") == "tool" and e.get("id") == "x1"]
        return (found[0].get("output") if found else None), reply

    wrong = []
    agent_output, agent_reply = tool_output(server.agent())
    if agent_output != f"TOKEN={MASK}\n":
        wrong.append(f"an agent reads x1's output {agent_output!r} ({str(agent_reply)[:160]})")
    if SECRET in json.dumps(agent_reply):
        wrong.append("the secret is in the agent's reply")
    owner_output, _ = tool_output(owner)
    if owner_output != f"TOKEN={SECRET}\n":
        wrong.append(f"the owner reads x1's output {owner_output!r}, want it unmasked")
    check("P5", not wrong, "; ".join(wrong))


def p6(server):
    owner = server.owner()
    tab, _, _ = waiting_permission(server, owner, "slow", "Go")
    called = time.time()
    owner.call(4, "revoke_all")
    wrong = []
    cancel = wait_for(lambda: server.received("session/cancel"), 1.5)
    if not cancel or cancel[0]["t"] - called > 1.0:
        wrong.append(
            f"session/cancel {'came ' + format(cancel[0]['t'] - called, '.2f') + ' s' if cancel else 'never came'} after revoke_all, want within 1 s"
        )
    if not wait_for(lambda: permission(owner, tab, "cancelled"), 3):
        wrong.append(f"the permission is {permission(owner, tab)}, want cancelled within 3 s")
    responses = server.permission_responses()
    if [outcome(r) for r in responses] != [{"outcome": "cancelled"}]:
        wrong.append(f"the fake's permission responses are {[outcome(r) for r in responses]}, want one cancelled")
    reply = owner.ask(4, "agent_prompt", tab_id=tab, text="Again")
    if reply.get("ok") is not False or error_of(reply) != ("permission_denied", "agents stopped"):
        wrong.append(f"agent_prompt after the stop key gave {reply}, want permission_denied 'agents stopped'")
    owner.call(4, "resume_agents")
    again = owner.ask(4, "agent_prompt", tab_id=tab, text="Again")
    if again.get("ok") is not True:
        wrong.append(f"agent_prompt after resume_agents gave {again}")
    check("P6", not wrong, "; ".join(wrong))


def p7(server):
    first = server.owner()
    tab, pid, _ = waiting_permission(server, first, "turn", "Show how many panes need you")
    count = len(entries(first, tab))
    first.close()
    server.conns.remove(first)
    time.sleep(2)
    second = server.owner()
    reply = second.call(4, "agent_transcript", tab_id=tab)
    wrong = []
    if len(reply["entries"]) != count:
        wrong.append(f"{len(reply['entries'])} entries after the window closed, want {count}")
    if reply.get("pid") != pid:
        wrong.append(f"pid {reply.get('pid')}, want {pid}")
    if not alive(pid):
        wrong.append(f"the agent process {pid} is gone")
    if len(server.notes("start")) != 1:
        wrong.append(f"the fake started {len(server.notes('start'))} times")
    check("P7", not wrong, "; ".join(wrong))


def p8(server):
    owner = server.owner()
    tab, pid = start(server, owner, "slow")
    owner.call(4, "agent_prompt", tab_id=tab, text="Go")
    if not wait_for(lambda: any(e.get("kind") == "text" for e in entries(owner, tab)), 5):
        check("P8", False, "no text in the transcript within 5 s")
        return
    called = time.time()
    owner.call(4, "post_ai", enabled=True)
    wrong = []
    cancel = wait_for(lambda: server.received("session/cancel"), 1.5)
    if not cancel or cancel[0]["t"] - called > 1.0:
        wrong.append("no session/cancel within 1 s of Post-AI going on")
    if not wait_for(lambda: not alive(pid), 5):
        wrong.append(f"the agent process {pid} still runs 5 s after Post-AI went on")
    check("P8", not wrong, "; ".join(wrong))


def p9(server):
    owner = server.owner()
    tab, _ = start(server, owner, "echo-prompt")
    cursor = owner.call(4, "events", after=0, tab_id=tab, timeout_ms=0)["next_cursor"]
    owner.call(4, "agent_prompt", tab_id=tab, text="hello")
    updates = []
    deadline = time.monotonic() + 5
    while time.monotonic() < deadline and not (updates and updates[-1].get("kind") == "turn_end"):
        page = owner.call(4, "events", after=cursor, tab_id=tab, timeout_ms=500)
        cursor = page["next_cursor"]
        updates += [e.get("entry", {}) for e in page["events"] if e.get("kind") == "agent_update"]
    kinds = [u.get("kind") for u in updates]
    wrong = []
    if not updates or kinds[-1] != "turn_end":
        wrong.append(f"agent_update entries {kinds}, want them to end in turn_end within 5 s")
    users = [i for i, u in enumerate(updates) if u.get("kind") == "user" and u.get("text") == "hello"]
    texts = [i for i, k in enumerate(kinds) if k == "text"]
    if not users or (texts and texts[0] < users[0]):
        wrong.append(f"no user entry 'hello' before the agent's text ({kinds})")
    joined = "".join(e.get("text", "") for e in entries(owner, tab) if e.get("kind") == "text")
    if joined != "You said: hello":
        wrong.append(f"the transcript's text is {joined!r}, want 'You said: hello'")
    check("P9", not wrong, "; ".join(wrong))


CHECKS = {"P1": p1, "P2": p2, "P3": p3, "P4": p4, "P5": p5, "P6": p6, "P7": p7, "P8": p8, "P9": p9}


def main():
    if FAULT is not None and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    chosen = [ONLY] if ONLY else list(CHECKS)
    for number in chosen:
        server = None
        try:
            server = Server(post_ai=number == "P1")
            CHECKS[number](server)
        except (Fail, OSError, ValueError, KeyError, TypeError) as error:
            check(number, False, f"{error}" + (f" (server: {server.stderr()})" if server and server.stderr() else ""))
        finally:
            if server is not None:
                server.close()
    passed = all(results.get(number) for number in chosen)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
