#!/usr/bin/env python3
"""A fake coding agent that speaks the Agent Client Protocol (ACP) over stdio, with no model and no network.

Usage: fake_acp_agent.py --scenario NAME|PATH [--log PATH]

It answers `initialize`, `session/new`, `session/prompt` and `session/cancel` as an ACP agent does, and plays a
scenario file (scenarios/NAME.json, or a path) for each prompt: text chunks, tool calls and their updates, diffs,
permission requests, raw lines, sleeps, requests to the client, and an exit. Every line it receives and sends is
logged to --log or $FAKE_ACP_LOG as JSON lines with the time. README.md describes the interface, the scenario steps
and the log format; it is the contract the gates are written against.

$FAKE_ACP_FAULT plants a fault in the fake itself, so that check_fake_agent.py can prove its checks (README.md lists
them).
"""

import argparse
import json
import os
import sys
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
PROTOCOL_VERSION = 1
FAULT = os.environ.get("FAKE_ACP_FAULT", "")


class Log:
    """JSON lines, one per message received or sent and one per note, each with the time (Unix seconds)."""

    def __init__(self, path):
        self.file = open(path, "a", encoding="utf-8") if path else None  # noqa: SIM115 (open for the whole run)
        self.lock = threading.Lock()

    def write(self, record):
        if self.file is None:
            return
        record = {"t": round(time.time(), 6), **record}
        with self.lock:
            self.file.write(json.dumps(record, ensure_ascii=False) + "\n")
            self.file.flush()

    def note(self, note, **fields):
        self.write({"dir": "note", "note": note, **fields})


class Agent:
    def __init__(self, scenario, log):
        self.scenario = scenario
        self.log = log
        self.out_lock = threading.Lock()
        self.next_id = 1
        self.waiting = {}  # id of a request we sent -> [Event, response]
        self.cwd = None
        self.session = None
        self.turns = 0
        self.cancelled = threading.Event()
        self.prompt_id = None
        self.prompt_text = ""
        self.sent_lines = 0

    # ---------------------------------------------------------------- wire

    def send_line(self, line, logged):
        with self.out_lock:
            sys.stdout.write(line + "\n")
            sys.stdout.flush()
            self.sent_lines += 1
        self.log.write({"dir": "out", **logged})

    def send(self, message):
        message = {"jsonrpc": "2.0", **message}
        self.send_line(json.dumps(message, ensure_ascii=False), {"msg": message})

    def reply(self, request_id, result=None, error=None):
        if error is not None:
            self.send({"id": request_id, "error": error})
        else:
            self.send({"id": request_id, "result": result})

    def update(self, update):
        self.send(
            {
                "method": "session/update",
                "params": {"sessionId": self.session, "update": update},
            }
        )

    def request(self, method, params, wait=True, timeout=None):
        """Sends a request to the client; with `wait`, returns its response (None when none came in time)."""
        with self.out_lock:
            request_id = self.next_id
            self.next_id += 1
        slot = [threading.Event(), None]
        self.waiting[request_id] = slot
        self.send({"id": request_id, "method": method, "params": params})
        if not wait:
            return slot
        slot[0].wait(timeout)
        return slot[1]

    # ---------------------------------------------------------------- reading

    def serve(self):
        for line in sys.stdin:
            text = line.rstrip("\n")
            try:
                message = json.loads(text)
            except ValueError:
                if FAULT != "log-drops-in":
                    self.log.write({"dir": "in", "raw": text})
                continue
            if FAULT != "log-drops-in":
                self.log.write({"dir": "in", "msg": message})
            self.dispatch(message)
        self.log.note("stdin closed")

    def dispatch(self, message):
        method = message.get("method")
        if method is None:
            slot = self.waiting.pop(message.get("id"), None)
            if slot is not None:
                slot[1] = message
                slot[0].set()
            return
        params = message.get("params") or {}
        request_id = message.get("id")
        if method == "initialize":
            self.reply(
                request_id,
                {
                    "protocolVersion": PROTOCOL_VERSION,
                    "agentCapabilities": {
                        "loadSession": False,
                        "promptCapabilities": {
                            "image": False,
                            "audio": False,
                            "embeddedContext": False,
                        },
                    },
                    "authMethods": [],
                },
            )
        elif method == "session/new":
            self.cwd = params.get("cwd")
            self.session = "fake-session-1"
            self.reply(request_id, {"sessionId": self.session})
        elif method == "session/prompt":
            self.prompt_id = request_id
            self.prompt_text = "".join(
                block.get("text", "")
                for block in params.get("prompt", [])
                if block.get("type") == "text"
            )
            self.cancelled.clear()
            threading.Thread(target=self.play_turn, daemon=True).start()
        elif method == "session/cancel":
            self.log.note("cancel received")
            self.cancelled.set()
        elif request_id is not None:
            self.reply(
                request_id,
                error={"code": -32601, "message": f"method not found: {method}"},
            )

    # ---------------------------------------------------------------- playing a turn

    def play_turn(self):
        turns = self.scenario["turns"]
        steps = turns[min(self.turns, len(turns) - 1)]
        self.turns += 1
        self.play(steps)
        if self.cancelled.is_set():
            # The client answers the open permission requests with cancelled; give it a moment to do so.
            deadline = time.monotonic() + 2
            while (
                any(not slot[0].is_set() for slot in self.waiting.values())
                and time.monotonic() < deadline
            ):
                time.sleep(0.01)
            self.reply(self.prompt_id, {"stopReason": "cancelled"})
        else:
            self.reply(
                self.prompt_id,
                {"stopReason": self.scenario.get("stop_reason", "end_turn")},
            )

    def text(self, value):
        """A scenario string with {cwd}, {home} and {prompt} filled in."""
        return (
            value.replace("{cwd}", self.cwd or "")
            .replace("{home}", str(Path.home()))
            .replace("{prompt}", self.prompt_text)
        )

    def stopped(self):
        return self.cancelled.is_set() and FAULT != "ignore-cancel"

    def play(self, steps):
        for step in steps:
            if self.stopped():
                return
            kind, value = next(iter(step.items()))
            getattr(self, "step_" + kind.replace("-", "_"))(value)

    def step_say(self, text):
        self.update(
            {
                "sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": self.text(text)},
            }
        )

    def step_say_repeat(self, spec):
        count = spec["count"]
        if FAULT == "flood-short" and spec.get("flood"):
            count -= 1
        every = 0 if FAULT == "slow-fast" else spec.get("every_ms", 0) / 1000
        for index in range(1, count + 1):
            if self.stopped():
                return
            self.step_say(spec["text"].replace("{i}", str(index)))
            if every:
                time.sleep(every)

    def step_echo_prompt(self, prefix):
        said = "something else" if FAULT == "echo-wrong" else self.prompt_text
        self.log.note("prompt", text=self.prompt_text)
        self.step_say(prefix + said)

    def tool_fields(self, spec):
        fields = {"toolCallId": spec["id"]}
        for key in ("title", "kind", "status", "rawInput"):
            if key in spec:
                fields[key] = (
                    self.text(spec[key]) if isinstance(spec[key], str) else spec[key]
                )
        if "locations" in spec:
            fields["locations"] = [{"path": self.text(p)} for p in spec["locations"]]
        if "output" in spec:
            fields["content"] = [
                {
                    "type": "content",
                    "content": {"type": "text", "text": self.output(spec["output"])},
                }
            ]
        return fields

    def output(self, text):
        if FAULT == "ansi-clean":
            return "".join(ch for ch in text if ch >= " " or ch == "\n")
        return self.text(text)

    def step_tool(self, spec):
        if FAULT == "turn-short" and spec.get("kind") == "read":
            return
        self.update({"sessionUpdate": "tool_call", **self.tool_fields(spec)})

    def step_tool_update(self, spec):
        self.update({"sessionUpdate": "tool_call_update", **self.tool_fields(spec)})

    def step_diff(self, spec):
        old = list(spec.get("old", []))
        new = list(spec.get("new", []))
        if "new_count" in spec:
            count = spec["new_count"] - (1 if FAULT == "big-diff-4999" else 0)
            new = [spec["new_line"].replace("{i}", str(i)) for i in range(1, count + 1)]
        if FAULT == "diff-miscounted" and len(new) > 1:
            new = new[:-2] + new[-1:]
        path = self.text(spec["path"])
        self.update(
            {
                "sessionUpdate": "tool_call",
                "toolCallId": spec["id"],
                "title": self.text(spec["title"]),
                "kind": "edit",
                "status": spec.get("status", "pending"),
                "locations": [{"path": path}],
                "content": [
                    {
                        "type": "diff",
                        "path": path,
                        "oldText": "\n".join(old) + ("\n" if old else ""),
                        "newText": "\n".join(new) + ("\n" if new else ""),
                    }
                ],
            }
        )

    def step_ask(self, spec):
        """A permission request for a tool call; with "wait", plays the branch for the outcome it gets."""
        tool = {"toolCallId": spec["tool"]}
        for key in ("title", "kind", "rawInput"):
            if key in spec:
                tool[key] = (
                    self.text(spec[key]) if isinstance(spec[key], str) else spec[key]
                )
        if FAULT == "ask-run-wrong-command" and "rawInput" in tool:
            tool["rawInput"] = {"command": "cargo test"}
            tool["title"] = "cargo test"
        params = {
            "sessionId": self.session,
            "toolCall": tool,
            "options": spec["options"],
        }
        slot = self.request("session/request_permission", params, wait=False)
        if spec.get("wait", True) == "background":
            # The turn goes on; the outcome's branch plays when the answer comes.
            threading.Thread(target=self.answered, args=(spec, slot), daemon=True).start()
            return
        if not spec.get("wait", True):
            return
        self.answered(spec, slot)

    def answered(self, spec, slot):
        """Waits for a permission request's answer, then plays the branch for its outcome."""
        while not slot[0].wait(0.05):
            if self.stopped() and FAULT != "ignore-cancel":
                slot[0].wait(2)
                break
        outcome = ((slot[1] or {}).get("result") or {}).get("outcome") or {}
        if outcome.get("outcome") == "selected":
            chosen = outcome.get("optionId", "")
            branch = "allow" if chosen.startswith("allow") else "reject"
        else:
            branch = "cancelled"
        self.log.note("asked", tool=spec["tool"], outcome=outcome)
        self.play(spec.get(branch, []))

    def step_write(self, spec):
        """Writes a file as the agent's own tools would: `lines`, each ended by a newline, to `path`."""
        path = Path(self.text(spec["path"]))
        path.write_text("".join(line + "\n" for line in spec["lines"]), encoding="utf-8")
        self.log.note("wrote", path=str(path))

    def step_await_asks(self, _):
        while any(not slot[0].is_set() for slot in self.waiting.values()):
            time.sleep(0.02)

    def step_sleep_ms(self, ms):
        end = time.monotonic() + ms / 1000
        while time.monotonic() < end and not self.stopped():
            time.sleep(min(0.01, end - time.monotonic()))

    def step_raw(self, line):
        if FAULT == "bad-json-valid":
            line = json.dumps({"jsonrpc": "2.0", "method": "fake/valid"})
        self.send_line(line, {"raw": line})

    def step_request(self, spec):
        params = {
            key: self.text(value) if isinstance(value, str) else value
            for key, value in spec["params"].items()
        }
        params.setdefault("sessionId", self.session)
        if FAULT == "fs-reads-itself" and "path" in params:
            Path(params["path"]).read_bytes()
        response = self.request(
            spec["method"], params, timeout=spec.get("timeout_ms", 5000) / 1000
        )
        self.log.note("response", method=spec["method"], response=response)
        self.play(spec.get("then", []))

    def step_exit(self, code):
        if FAULT == "crash-exit-0":
            code = 0
        self.log.note("exit", code=code)
        sys.stdout.flush()
        os._exit(code)


def load_scenario(name):
    path = Path(name)
    if not path.suffix:
        path = HERE / "scenarios" / f"{name}.json"
    return json.loads(path.read_text(encoding="utf-8"))


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument(
        "--scenario", default=os.environ.get("FAKE_ACP_SCENARIO"), required=False
    )
    parser.add_argument("--log", default=os.environ.get("FAKE_ACP_LOG"))
    args = parser.parse_args()
    if not args.scenario:
        parser.error("--scenario or $FAKE_ACP_SCENARIO is required")
    log = Log(args.log)
    scenario = load_scenario(args.scenario)
    log.note("start", scenario=args.scenario, pid=os.getpid(), fault=FAULT or None)
    agent = Agent(scenario, log)
    try:
        agent.serve()
    except (BrokenPipeError, KeyboardInterrupt):
        pass
    log.note("exit", code=0)
    return 0


if __name__ == "__main__":
    sys.exit(main())
