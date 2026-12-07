#!/usr/bin/python3
"""A fake model provider for the Accounts & models gates: an HTTP server on 127.0.0.1 that checks the key it is sent.

It is not the AI help fake (scripts/ai-help/fake_model_server.py): that one plays answers; this one answers the questions
the Accounts & models page asks, which are about keys. It lists models for both protocols and streams one short answer,
and it can refuse.

    fake_provider.py [--port N] [--require-key KEY] [--scenario NAME] [--scenario-file PATH] --log PATH --port-file PATH

Scenarios (the scenario file, when it holds a name, wins on every request):
  ok         lists MODELS, answers "COMMAND: true"
  http-401   401 with the provider's own sentence
  http-403   403
  http-401-echo   401 whose message repeats the key it was sent, as some providers do
  http-500   500
  stall      accepts the request and never answers (until the client leaves or 600 s)

`--require-key KEY` answers 401 unless KEY arrives in the protocol's header: `Authorization: Bearer KEY` (OpenAI style)
or `x-api-key: KEY` with `anthropic-version` (Anthropic style). One JSON line per request goes to the log:
{"event": "request", "id", "method", "path", "headers", "body", "t", "keyed": true|false|null}. The log never holds a
decision the gate has to guess: `keyed` says whether the key was right (null when no key is required).
"""

import argparse
import json
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

MODELS = ["qwen3-coder-30b-a3b", "gpt-oss-20b", "gemma-3-12b-it"]


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *args):
        pass

    def scenario(self):
        path = self.server.scenario_file
        if path and Path(path).is_file():
            name = Path(path).read_text(encoding="utf-8").strip()
            if name:
                return name
        return self.server.scenario

    def key_sent(self):
        auth = self.headers.get("Authorization", "")
        if auth.startswith("Bearer "):
            return auth[7:]
        return self.headers.get("x-api-key")

    def record(self, body):
        required = self.server.require_key
        keyed = None if required is None else self.key_sent() == required
        if keyed is not None and "x-api-key" in self.headers and "anthropic-version" not in self.headers:
            keyed = False
        self.server.log.write(
            {
                "event": "request",
                "method": self.command,
                "path": self.path,
                "headers": dict(self.headers.items()),
                "body": body,
                "keyed": keyed,
                "t": time.time(),
            }
        )
        return keyed

    def reply(self, status, obj):
        data = json.dumps(obj).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(data)
        self.close_connection = True

    def refuse(self, keyed, scenario):
        """The error for this request, or None to answer it."""
        sent = self.key_sent() or ""
        if scenario == "http-401-echo":
            return 401, {"error": {"message": f"Incorrect API key provided: {sent}.", "type": "invalid_request_error"}}
        if scenario in ("http-401", "http-403", "http-500"):
            status = int(scenario[-3:])
            return status, {"error": {"message": f"fake provider says {status}", "type": "fake"}}
        if keyed is False:
            return 401, {"error": {"message": "Incorrect API key provided.", "type": "invalid_request_error"}}
        return None

    def do_GET(self):
        scenario = self.scenario()
        keyed = self.record(None)
        if scenario == "stall":
            end = time.monotonic() + 600
            while time.monotonic() < end:
                time.sleep(0.1)
            return
        error = self.refuse(keyed, scenario)
        if error:
            return self.reply(*error)
        if self.path.rstrip("/").endswith("/models"):
            if "anthropic-version" in self.headers:
                data = [{"type": "model", "id": i, "display_name": i} for i in MODELS]
                return self.reply(200, {"data": data, "has_more": False})
            return self.reply(200, {"object": "list", "data": [{"id": i, "object": "model"} for i in MODELS]})
        self.reply(404, {"error": {"message": "no route"}})

    def do_POST(self):
        scenario = self.scenario()
        length = int(self.headers.get("Content-Length") or 0)
        raw = self.rfile.read(length) if length else b""
        try:
            body = json.loads(raw) if raw else None
        except ValueError:
            body = raw.decode("utf-8", "replace")
        keyed = self.record(body)
        error = self.refuse(keyed, scenario)
        if error:
            return self.reply(*error)
        self.reply(200, {"choices": [{"message": {"role": "assistant", "content": "COMMAND: true"}}]})


class Log:
    def __init__(self, path):
        self.path, self.lock, self.count = Path(path), threading.Lock(), 0

    def write(self, fields):
        with self.lock:
            self.count += 1
            line = json.dumps({"id": self.count, **fields})
            with self.path.open("a", encoding="utf-8") as out:
                out.write(line + "\n")
                out.flush()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--port", type=int, default=0)
    parser.add_argument("--require-key")
    parser.add_argument("--scenario", default="ok")
    parser.add_argument("--scenario-file")
    parser.add_argument("--log", required=True)
    parser.add_argument("--port-file", required=True)
    args = parser.parse_args()
    server = ThreadingHTTPServer(("127.0.0.1", args.port), Handler)
    server.require_key, server.scenario, server.scenario_file = args.require_key, args.scenario, args.scenario_file
    server.log = Log(args.log)
    Path(args.port_file).write_text(str(server.server_address[1]), encoding="utf-8")
    server.serve_forever()


if __name__ == "__main__":
    main()
