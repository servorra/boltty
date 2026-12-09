#!/usr/bin/python3
"""A stand-in model provider for the conduct gates (caching, context window, retries, tools, compaction, saved
conversations): an HTTP server on 127.0.0.1 that plays a script, counts tokens by a fixed rule and logs every request
whole.

It is not the AI help fake (scripts/ai-help/fake_model_server.py) and not the accounts fake (scripts/accounts/
fake_provider.py): those play fixed answers. This one is steered by the gate between requests, through control
requests, so a gate can say "the next answer is a 429 with retry-after 2, then a tool call, then a summary".

    conduct_fake.py --log PATH --port-file PATH

Protocols, by the end of the path (any prefix is allowed, so one fake can stand for several providers):
  POST .../v1/messages          Anthropic Messages, streamed (needs `anthropic-version`)
  POST .../chat/completions     OpenAI chat completions, streamed (xAI's key route, local endpoints)
  POST .../responses            OpenAI Responses, streamed (xAI's and ChatGPT's sign-in routes)
  GET  .../models               the model list set with /_models (Anthropic's shape when `anthropic-version` is sent)

Control (not logged):
  POST /_script   body: a JSON list of steps; replaces the queue. Each completion request takes the first step. With
                  the queue empty the answer is `{"status": 200, "text": "ok."}`.
  POST /_models   body: a JSON list of objects, returned as `data` of the model list.
  POST /_reset    empties the queue and the log's memory of the previous request (the log file is kept).

A step: {"status": 200, "text": "...", "tool_calls": [{"id": "toolu_1", "name": "read_screen", "input": {}}],
         "usage": {"input_tokens": N, "output_tokens": N, "cache_read_input_tokens": N}, "headers": {"retry-after": "2"},
         "body": {...} (the error body for a status other than 200), "delay_ms": N, "chunks": N}.
`text` is sent in `chunks` pieces (default 3). `tool_calls` come after the text, with the stop reason `tool_use`
(`tool_calls`, `function_call` on the other protocols).

Tokens, by a rule the gates rely on: the input tokens of a request are ceil(bytes / 4) of the canonical JSON of its
tools, system and messages (or messages and input), unless the step's `usage` says otherwise; the output tokens are
ceil(bytes / 4) of the text. The cache read is the common prefix, in bytes / 4, of that canonical text and the previous
request's, unless the step says otherwise. Usage is reported where each protocol reports it: Anthropic in
`message_start` (input, cache read) and `message_delta` (output); chat completions in a last chunk with `usage`
(`prompt_tokens`, `completion_tokens`, `prompt_tokens_details.cached_tokens`); Responses in `response.completed`
(`input_tokens`, `output_tokens`, `input_tokens_details.cached_tokens`).

Planted faults of its own, for the check that proves it (check_conduct_fake.py): CONDUCT_FAKE_FAULT=script-skips-first,
retry-after-dropped or tokens-off.

The log (one JSON line per event, appended): {"event": "request", "id", "method", "path", "headers", "raw" (the body
exactly as received), "body" (parsed, or null), "t" (time.time() when the request line arrived), "step" (the step
played, or null)} and {"event": "end", "id", "outcome": "complete"|"disconnected"|"refused"}.
"""

import argparse
import json
import math
import os
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

DEFAULT_MODELS = ["mid-x", "big-x", "small-x"]


def canon(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False)


FAULT = os.environ.get("CONDUCT_FAKE_FAULT")


def tokens(text):
    return math.ceil(len(text.encode("utf-8")) / (3 if FAULT == "tokens-off" else 4))


def common_prefix(a, b):
    n = min(len(a), len(b))
    i = 0
    while i < n and a[i] == b[i]:
        i += 1
    return i


class State:
    def __init__(self, log_path):
        self.lock = threading.Lock()
        self.log_path = log_path
        self.queue = []
        self.models = None
        self.previous = ""
        self.count = 0

    def write(self, entry):
        with self.lock, open(self.log_path, "a", encoding="utf-8") as out:
            out.write(json.dumps(entry, ensure_ascii=False) + "\n")

    def next_step(self):
        with self.lock:
            if FAULT == "script-skips-first" and len(self.queue) > 1:
                self.queue.pop(0)
            return self.queue.pop(0) if self.queue else None

    def next_id(self):
        with self.lock:
            self.count += 1
            return self.count


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *args):
        pass

    # ------------------------------------------------------------ plumbing

    def body(self):
        length = int(self.headers.get("Content-Length") or 0)
        return self.rfile.read(length).decode("utf-8", "replace") if length else ""

    def reply(self, status, payload, headers=None):
        data = json.dumps(payload).encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        for key, value in (headers or {}).items():
            self.send_header(key, str(value))
        self.end_headers()
        self.wfile.write(data)

    def chunk(self, text):
        data = text.encode("utf-8")
        self.wfile.write(f"{len(data):x}\r\n".encode() + data + b"\r\n")
        self.wfile.flush()

    def sse(self, event, data):
        self.chunk((f"event: {event}\n" if event else "") + "data: " + json.dumps(data, ensure_ascii=False) + "\n\n")

    def start_stream(self):
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Transfer-Encoding", "chunked")
        self.send_header("Connection", "close")
        self.end_headers()

    def end_stream(self):
        self.wfile.write(b"0\r\n\r\n")
        self.wfile.flush()
        self.close_connection = True

    # ------------------------------------------------------------ requests

    def do_GET(self):
        path = self.path.split("?")[0]
        rid = self.server.state.next_id()
        self.record(rid, "GET", path, "", None)
        if path.rstrip("/").endswith("/models"):
            data = self.server.state.models
            if data is None:
                data = [{"id": name, "type": "model"} for name in DEFAULT_MODELS]
            self.reply(200, {"data": data, "has_more": False, "object": "list"})
        else:
            self.reply(404, {"error": "unknown path"})
        self.server.state.write({"event": "end", "id": rid, "outcome": "complete"})

    def do_POST(self):
        path = self.path.split("?")[0]
        raw = self.body()
        state = self.server.state
        if path.startswith("/_"):
            payload = json.loads(raw or "null")
            if path == "/_script":
                with state.lock:
                    state.queue = list(payload or [])
            elif path == "/_models":
                state.models = payload
            elif path == "/_reset":
                with state.lock:
                    state.queue = []
                    state.previous = ""
            self.reply(200, {"ok": True})
            return
        rid = state.next_id()
        try:
            parsed = json.loads(raw)
        except ValueError:
            parsed = None
        step = state.next_step()
        self.record(rid, "POST", path, raw, parsed, step)
        step = step or {"status": 200, "text": "ok."}
        if step.get("delay_ms"):
            time.sleep(step["delay_ms"] / 1000)
        status = step.get("status", 200)
        if status != 200:
            body = step.get("body") or {
                "type": "error",
                "error": {"type": "rate_limit_error", "message": f"status {status}"},
            }
            self.reply(status, body, None if FAULT == "retry-after-dropped" else step.get("headers"))
            state.write({"event": "end", "id": rid, "outcome": "refused"})
            return
        outcome = "complete"
        try:
            self.play(path, parsed or {}, step, state)
        except (BrokenPipeError, ConnectionResetError):
            outcome = "disconnected"
        state.write({"event": "end", "id": rid, "outcome": outcome})

    def record(self, rid, method, path, raw, parsed, step=None):
        self.server.state.write(
            {
                "event": "request",
                "id": rid,
                "method": method,
                "path": path,
                "headers": {k.lower(): v for k, v in self.headers.items()},
                "raw": raw,
                "body": parsed,
                "t": time.time(),
                "step": step,
            }
        )

    # ------------------------------------------------------------ the answers

    def play(self, path, body, step, state):
        prompt_parts = {k: body.get(k) for k in ("tools", "system", "messages", "input", "instructions") if k in body}
        text_in = canon(prompt_parts)
        with state.lock:
            previous, state.previous = state.previous, text_in
        text = step.get("text", "")
        usage = dict(step.get("usage") or {})
        # The fields are each provider's own: Anthropic's input_tokens leaves out what came from the cache (the whole
        # input is input + cache read + cache creation), while chat completions and Responses count it in.
        usage.setdefault("cache_read_input_tokens", common_prefix(previous, text_in) // 4)
        usage.setdefault("input_tokens", max(0, tokens(text_in) - usage["cache_read_input_tokens"]))
        usage.setdefault("output_tokens", tokens(text))
        pieces = split(text, step.get("chunks", 3))
        calls = step.get("tool_calls") or []
        self.start_stream()
        end = path.rstrip("/")
        if end.endswith("/messages"):
            self.anthropic(body, pieces, calls, usage)
        elif end.endswith("/chat/completions"):
            self.chat(body, pieces, calls, usage)
        elif end.endswith("/responses"):
            self.openai_responses(body, pieces, calls, usage)
        else:
            self.chunk("data: unknown path\n\n")
        self.end_stream()

    def anthropic(self, body, pieces, calls, usage):
        self.sse(
            "message_start",
            {
                "type": "message_start",
                "message": {
                    "id": "msg_1",
                    "type": "message",
                    "role": "assistant",
                    "model": body.get("model"),
                    "content": [],
                    "usage": {
                        "input_tokens": usage["input_tokens"],
                        "cache_read_input_tokens": usage["cache_read_input_tokens"],
                        "cache_creation_input_tokens": usage.get("cache_creation_input_tokens", 0),
                        "output_tokens": 1,
                    },
                },
            },
        )
        index = 0
        if pieces:
            self.sse(
                "content_block_start",
                {"type": "content_block_start", "index": index, "content_block": {"type": "text", "text": ""}},
            )
            for piece in pieces:
                self.sse(
                    "content_block_delta",
                    {"type": "content_block_delta", "index": index, "delta": {"type": "text_delta", "text": piece}},
                )
            self.sse("content_block_stop", {"type": "content_block_stop", "index": index})
            index += 1
        for call in calls:
            self.sse(
                "content_block_start",
                {
                    "type": "content_block_start",
                    "index": index,
                    "content_block": {
                        "type": "tool_use",
                        "id": call.get("id", f"toolu_{index}"),
                        "name": call["name"],
                        "input": {},
                    },
                },
            )
            self.sse(
                "content_block_delta",
                {
                    "type": "content_block_delta",
                    "index": index,
                    "delta": {"type": "input_json_delta", "partial_json": json.dumps(call.get("input", {}))},
                },
            )
            self.sse("content_block_stop", {"type": "content_block_stop", "index": index})
            index += 1
        self.sse(
            "message_delta",
            {
                "type": "message_delta",
                "delta": {"stop_reason": "tool_use" if calls else "end_turn"},
                "usage": {"output_tokens": usage["output_tokens"]},
            },
        )
        self.sse("message_stop", {"type": "message_stop"})

    def chat(self, body, pieces, calls, usage):
        base = {"id": "chatcmpl-1", "object": "chat.completion.chunk", "model": body.get("model")}
        for piece in pieces:
            self.sse(None, {**base, "choices": [{"index": 0, "delta": {"content": piece}, "finish_reason": None}]})
        for i, call in enumerate(calls):
            delta = {
                "tool_calls": [
                    {
                        "index": i,
                        "id": call.get("id", f"call_{i}"),
                        "type": "function",
                        "function": {"name": call["name"], "arguments": json.dumps(call.get("input", {}))},
                    }
                ]
            }
            self.sse(None, {**base, "choices": [{"index": 0, "delta": delta, "finish_reason": None}]})
        self.sse(
            None, {**base, "choices": [{"index": 0, "delta": {}, "finish_reason": "tool_calls" if calls else "stop"}]}
        )
        self.sse(
            None,
            {
                **base,
                "choices": [],
                "usage": {
                    "prompt_tokens": usage["input_tokens"] + usage["cache_read_input_tokens"],
                    "completion_tokens": usage["output_tokens"],
                    "prompt_tokens_details": {"cached_tokens": usage["cache_read_input_tokens"]},
                },
            },
        )
        self.chunk("data: [DONE]\n\n")

    def openai_responses(self, body, pieces, calls, usage):
        self.sse(
            "response.created", {"type": "response.created", "response": {"id": "resp_1", "status": "in_progress"}}
        )
        for piece in pieces:
            self.sse("response.output_text.delta", {"type": "response.output_text.delta", "delta": piece})
        output = []
        for i, call in enumerate(calls):
            item = {
                "type": "function_call",
                "id": f"fc_{i}",
                "call_id": call.get("id", f"call_{i}"),
                "name": call["name"],
                "arguments": json.dumps(call.get("input", {})),
            }
            self.sse(
                "response.output_item.done", {"type": "response.output_item.done", "output_index": i, "item": item}
            )
            output.append(item)
        self.sse(
            "response.completed",
            {
                "type": "response.completed",
                "response": {
                    "id": "resp_1",
                    "status": "completed",
                    "output": output,
                    "usage": {
                        "input_tokens": usage["input_tokens"] + usage["cache_read_input_tokens"],
                        "output_tokens": usage["output_tokens"],
                        "input_tokens_details": {"cached_tokens": usage["cache_read_input_tokens"]},
                    },
                },
            },
        )


def split(text, count):
    if not text:
        return []
    size = max(1, math.ceil(len(text) / max(1, count)))
    return [text[i : i + size] for i in range(0, len(text), size)]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--log", required=True)
    parser.add_argument("--port-file", required=True)
    parser.add_argument("--port", type=int, default=0)
    args = parser.parse_args()
    state = State(args.log)
    server = ThreadingHTTPServer(("127.0.0.1", args.port), Handler)
    server.daemon_threads = True
    server.state = state
    Path(args.port_file).write_text(str(server.server_address[1]) + "\n")
    print(f"listening 127.0.0.1:{server.server_address[1]}", flush=True)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
