"""A minimal ACP client for the gates' own checks of the fake agent (check_fake_agent.py): it starts an agent, speaks
JSON-RPC over its stdio, records every line it gets with its time and line number, and answers the agent's requests
by a policy the caller sets. It is a test tool, not Boltty's client (crates/boltty-acp)."""

import json
import os
import subprocess
import sys
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
FAKE = HERE / "fake_acp_agent.py"
NO_CAPABILITIES = {
    "fs": {"readTextFile": False, "writeTextFile": False},
    "terminal": False,
}


class Client:
    def __init__(self, scenario, log, env=None, answer=None, answer_after=0.0):
        """Starts the fake agent on `scenario`, logging to `log`. `answer` is the option id given to every permission
        request (`answer_after` seconds after it arrives), or None to leave them open."""
        self.answer = answer
        self.answer_after = answer_after
        self.lines = []  # (time, line number, parsed message or None, raw text)
        self.lock = threading.Lock()
        self.responses = {}
        self.next_id = 1
        self.permissions = []  # (time, request message)
        self.answered_ids = set()
        self.process = subprocess.Popen(
            [sys.executable, str(FAKE), "--scenario", scenario, "--log", str(log)],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            env={**os.environ, **(env or {})},
            text=True,
            encoding="utf-8",
        )
        self.reader = threading.Thread(target=self.read, daemon=True)
        self.reader.start()

    def read(self):
        for number, line in enumerate(self.process.stdout, start=1):
            raw = line.rstrip("\n")
            try:
                message = json.loads(raw)
            except ValueError:
                message = None
            with self.lock:
                self.lines.append((time.time(), number, message, raw))
            if isinstance(message, dict):
                self.handle(message)

    def handle(self, message):
        if "method" not in message:
            self.responses[message.get("id")] = message
            return
        if "id" not in message:
            return
        if message["method"] == "session/request_permission":
            self.permissions.append((time.time(), message))
            if self.answer is not None:
                outcome = {"outcome": "selected", "optionId": self.answer}
                threading.Timer(
                    self.answer_after, self.answer_permission, [message["id"], outcome]
                ).start()
        else:
            self.send(
                {
                    "id": message["id"],
                    "error": {"code": -32601, "message": "method not found"},
                }
            )

    def answer_permission(self, request_id, outcome):
        if request_id in self.answered_ids:
            return
        self.answered_ids.add(request_id)
        self.send({"id": request_id, "result": {"outcome": outcome}})

    def send(self, message):
        try:
            self.process.stdin.write(json.dumps({"jsonrpc": "2.0", **message}) + "\n")
            self.process.stdin.flush()
        except (BrokenPipeError, ValueError, OSError):
            pass

    def call(self, method, params, timeout=5.0):
        request_id = self.next_id
        self.next_id += 1
        self.send({"id": request_id, "method": method, "params": params})
        return self.wait_response(request_id, timeout)

    def wait_response(self, request_id, timeout):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            if request_id in self.responses:
                return self.responses[request_id]
            if self.process.poll() is not None and not self.reader.is_alive():
                return None
            time.sleep(0.005)
        return None

    def start_session(self, cwd):
        self.call(
            "initialize", {"protocolVersion": 1, "clientCapabilities": NO_CAPABILITIES}
        )
        return self.call("session/new", {"cwd": str(cwd), "mcpServers": []})["result"][
            "sessionId"
        ]

    def prompt(self, session, text):
        """Sends a prompt and returns its request id (the response comes when the turn ends)."""
        request_id = self.next_id
        self.next_id += 1
        self.send(
            {
                "id": request_id,
                "method": "session/prompt",
                "params": {
                    "sessionId": session,
                    "prompt": [{"type": "text", "text": text}],
                },
            }
        )
        return request_id

    def cancel(self, session):
        """Sends session/cancel and answers every open permission request with cancelled, as ACP asks of a client."""
        self.send({"method": "session/cancel", "params": {"sessionId": session}})
        for _, request in self.permissions:
            self.answer_permission(request["id"], {"outcome": "cancelled"})
        return time.time()

    def updates(self):
        with self.lock:
            return [
                (t, m["params"]["update"])
                for t, _, m, _ in self.lines
                if isinstance(m, dict) and m.get("method") == "session/update"
            ]

    def close(self):
        try:
            self.process.stdin.close()
        except OSError:
            pass
        try:
            self.process.wait(5)
        except subprocess.TimeoutExpired:
            self.process.kill()
            self.process.wait()
        self.reader.join(2)


def read_log(path):
    if not Path(path).exists():
        return []
    return [
        json.loads(line)
        for line in Path(path).read_text(encoding="utf-8").splitlines()
        if line.strip()
    ]
