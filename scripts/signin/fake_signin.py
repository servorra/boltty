#!/usr/bin/python3
"""A stand-in for Anthropic's and xAI's sign-in and APIs, and for a key route, on 127.0.0.1, with no network.

Nothing here is Anthropic's or xAI's: it answers the requests the sign-in plan (designs/signin-prompts-plan.md,
section 1) says a client makes, checks what it can check (PKCE, the redirect, the client id, the bearer token, the
key) and logs every request as one JSON line, so a gate compares what Boltty sent with its expected values.

    fake_signin.py --log PATH --port-file PATH [--scenario-file PATH] [--key KEY]

Routes (the gate points Boltty's seams at them):
  GET  /oauth/authorize          Anthropic's browser page: answers 302 to redirect_uri?code=C&state=S (the gate plays
                                 the browser). Refuses (400) a request without S256, a challenge or the client id.
  POST /v1/oauth/token           Anthropic's token endpoint, JSON body: authorization_code (code, code_verifier,
                                 redirect_uri, client_id, state) and refresh_token.
  POST /oauth2/device/code       xAI's device endpoint, form body.
  POST /oauth2/token             xAI's token endpoint, form body: the device_code grant and refresh_token.
  POST /v1/messages              Anthropic Messages: a Bearer token (the sign-in's) or x-api-key KEY; streams a text.
  POST /v1/responses             Responses API (xAI): a Bearer token (the sign-in's) or Bearer KEY; streams a text.
  POST /v1/chat/completions      OpenAI-style: Bearer KEY or no key (a local endpoint); streams a text.
  GET  /v1/models                Anthropic's form (max_input_tokens 200000) when anthropic-version is sent, else xAI's
                                 (context_length 256000).

Scenario words (the scenario file holds them, space separated, read on every request):
  expires-N        the token answers' expires_in is N (default 3600)
  refuse-refresh   a refresh_token grant answers 400 invalid_grant
  pending-N        the device grant answers authorization_pending N times before it approves (default 2)
  slow-down        the first device poll answers slow_down
  deny | expire    the device grant answers access_denied | expired_token
  device-http      the device answer's verification_uri is http, not https
  msg-403          /v1/responses and /v1/messages answer 403
  no-email         the token answers name no email
  slow-refresh     a refresh_token grant waits 2 s before it answers (so two askers overlap)
  reject-granted   /v1/messages answers 401, after holding 0.5 s, to the access token the authorization_code grant
                   issued (a token the provider stopped accepting before it expired); later tokens are answered

Log lines: {"t", "id", "event": "request", "method", "path", "query", "headers", "body", "form", "outcome"}.
Tokens it issues are a short tag and 48 hex digits (at_a_, rt_a_ for Anthropic; at_x_, rt_x_ for xAI).
"""

import argparse
import hashlib
import json
import secrets
import threading
import time
from base64 import urlsafe_b64encode
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlencode, urlsplit

ANTHROPIC_CLIENT = "9d1c250a-e61b-44d9-88ed-5944d1962f5e"
XAI_CLIENT = "b1a00492-073a-47ea-816f-4c329264a828"
EMAIL = "sam@example.com"
ANSWER = "COMMAND: true"
USER_CODE = "WDJB-MJHT"


def s256(verifier):
    return urlsafe_b64encode(hashlib.sha256(verifier.encode()).digest()).rstrip(b"=").decode()


class State:
    def __init__(self, log, scenario_file, key):
        self.log_path, self.scenario_file, self.key = Path(log), scenario_file, key
        self.lock = threading.Lock()
        self.count = 0
        self.codes = {}  # Anthropic authorization codes: {code: {challenge, redirect, state}}
        self.access = {"anthropic": None, "xai": None}
        self.refresh = {"anthropic": None, "xai": None}
        self.device = {}  # device_code: {polls, slowed}
        self.granted = None  # the Anthropic access token of the authorization_code grant

    def words(self):
        if self.scenario_file and Path(self.scenario_file).is_file():
            return Path(self.scenario_file).read_text(encoding="utf-8").split()
        return []

    def has(self, word):
        return word in self.words()

    def number(self, prefix, default):
        for word in self.words():
            if word.startswith(prefix + "-") and word[len(prefix) + 1 :].isdigit():
                return int(word[len(prefix) + 1 :])
        return default

    def write(self, fields):
        with self.lock:
            self.count += 1
            line = json.dumps({"t": time.time(), "id": self.count, **fields}, ensure_ascii=False)
            with self.log_path.open("a", encoding="utf-8") as out:
                out.write(line + "\n")

    def issue(self, provider):
        """New tokens for `provider`; the old refresh token stops working."""
        # Plain hex after a short tag, like the ChatGPT stand-in's: no general secret rule of the masker (such as the
        # sk-ant- key form) recognises them, so they are masked only if Boltty registers the sign-in's own tokens.
        prefix = {"anthropic": ("at_a_", "rt_a_"), "xai": ("at_x_", "rt_x_")}[provider]
        self.access[provider] = f"{prefix[0]}{secrets.token_hex(24)}"
        self.refresh[provider] = f"{prefix[1]}{secrets.token_hex(24)}"
        answer = {
            "token_type": "Bearer",
            "access_token": self.access[provider],
            "refresh_token": self.refresh[provider],
            "expires_in": self.number("expires", 3600),
        }
        if not self.has("no-email"):
            answer["account"] = {"email_address": EMAIL}
        return answer


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *args):
        pass  # the JSON log is the record

    def read(self):
        length = int(self.headers.get("Content-Length") or 0)
        raw = self.rfile.read(length) if length else b""
        text = raw.decode("utf-8", "replace")
        body = form = None
        if "application/x-www-form-urlencoded" in (self.headers.get("Content-Type") or ""):
            form = {k: v[0] if len(v) == 1 else v for k, v in parse_qs(text, keep_blank_values=True).items()}
        else:
            try:
                body = json.loads(text) if text else None
            except ValueError:
                body = text
        return body, form

    def note(self, outcome, body=None, form=None):
        url = urlsplit(self.path)
        self.server.state.write(
            {
                "event": "request",
                "method": self.command,
                "path": url.path,
                "query": {k: v[0] for k, v in parse_qs(url.query, keep_blank_values=True).items()},
                "headers": dict(self.headers.items()),
                "body": body,
                "form": form,
                "outcome": outcome,
            }
        )

    def send(self, status, obj=None, raw=None, kind="application/json", location=None):
        data = raw if raw is not None else json.dumps(obj).encode()
        self.send_response(status)
        if location:
            self.send_header("Location", location)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(data)
        self.close_connection = True

    # ---------------------------------------------------------------- GET

    def do_GET(self):
        url = urlsplit(self.path)
        if url.path == "/oauth/authorize":
            return self.authorize(url)
        if url.path == "/v1/models":
            return self.models()
        self.note("no route")
        self.send(404, {"error": "no route"})

    def authorize(self, url):
        state = self.server.state
        query = {k: v[0] for k, v in parse_qs(url.query).items()}
        problems = [
            name
            for name, ok in (
                ("client_id", query.get("client_id") == ANTHROPIC_CLIENT),
                ("method", query.get("code_challenge_method") == "S256"),
                ("challenge", bool(query.get("code_challenge"))),
                ("response_type", query.get("response_type") == "code"),
                ("redirect", bool(query.get("redirect_uri"))),
                ("state", bool(query.get("state"))),
            )
            if not ok
        ]
        if problems:
            self.note("bad " + ",".join(problems))
            return self.send(400, {"error": "invalid_request", "problems": problems})
        code = "gate-code-" + secrets.token_hex(8)
        with state.lock:
            state.codes[code] = {
                "challenge": query["code_challenge"],
                "redirect": query["redirect_uri"],
                "state": query["state"],
            }
        self.note("code")
        target = query["redirect_uri"] + "?" + urlencode({"code": code, "state": query["state"]})
        self.send(302, {"redirect": target}, location=target)

    def models(self):
        state = self.server.state
        bearer = self.bearer()
        anthropic = "anthropic-version" in self.headers or self.headers.get("x-api-key") is not None
        allowed = {state.key, state.access["anthropic"], state.access["xai"]} - {None}
        sent = self.headers.get("x-api-key") or bearer
        if sent not in allowed:
            self.note("unauthorized")
            return self.send(401, {"error": {"message": "unknown token"}})
        self.note("models")
        if anthropic or sent == state.access["anthropic"]:
            data = [
                {"type": "model", "id": "claude-sonnet-5-5", "display_name": "Mid", "max_input_tokens": 200000},
                {"type": "model", "id": "claude-opus-5-5", "display_name": "Big", "max_input_tokens": 200000},
            ]
            return self.send(200, {"data": data, "has_more": False})
        return self.send(
            200, {"object": "list", "data": [{"id": "grok-4", "object": "model", "context_length": 256000}]}
        )

    def bearer(self):
        auth = self.headers.get("Authorization") or ""
        return auth[7:] if auth.startswith("Bearer ") else None

    # ---------------------------------------------------------------- POST

    def do_POST(self):
        url = urlsplit(self.path)
        body, form = self.read()
        if url.path == "/v1/oauth/token":
            return self.anthropic_token(body if isinstance(body, dict) else {})
        if url.path == "/oauth2/device/code":
            return self.device_code(form or {})
        if url.path == "/oauth2/token":
            return self.xai_token(form or {})
        if url.path in ("/v1/messages", "/v1/responses", "/v1/chat/completions"):
            return self.answer(url.path, body)
        self.note("no route", body, form)
        self.send(404, {"error": "no route"})

    def anthropic_token(self, body):
        state = self.server.state
        grant = body.get("grant_type")
        if grant == "authorization_code":
            with state.lock:
                entry = state.codes.pop(body.get("code"), None)
            problems = []
            if entry is None:
                problems.append("code")
            else:
                if entry["challenge"] != s256(body.get("code_verifier") or ""):
                    problems.append("verifier")
                if entry["redirect"] != body.get("redirect_uri"):
                    problems.append("redirect_uri")
                if entry["state"] != body.get("state"):
                    problems.append("state")
            if body.get("client_id") != ANTHROPIC_CLIENT:
                problems.append("client_id")
            if "client_secret" in body:
                problems.append("client_secret")
            if problems:
                self.note("invalid_grant " + ",".join(problems), body)
                return self.send(400, {"error": "invalid_grant"})
            answer = state.issue("anthropic")
            state.granted = answer["access_token"]
            self.note("granted", body)
            return self.send(200, answer)
        if grant == "refresh_token":
            return self.refresh("anthropic", body.get("refresh_token"), body.get("client_id"), ANTHROPIC_CLIENT, body)
        self.note("unsupported grant", body)
        self.send(400, {"error": "unsupported_grant_type"})

    def refresh(self, provider, presented, client, wanted_client, body=None, form=None):
        state = self.server.state
        if state.has("slow-refresh"):
            time.sleep(2)
        if state.has("refuse-refresh"):
            self.note("refused", body, form)
            return self.send(400, {"error": "invalid_grant"})
        if presented != state.refresh[provider] or client != wanted_client:
            self.note("unknown", body, form)
            return self.send(400, {"error": "invalid_grant"})
        answer = state.issue(provider)
        self.note("refreshed", body, form)
        self.send(200, answer)

    def device_code(self, form):
        state = self.server.state
        code = "gate-device-" + secrets.token_hex(8)
        with state.lock:
            state.device[code] = {"polls": 0, "slowed": False}
        scheme = "http" if state.has("device-http") else "https"
        self.note("device", form=form)
        self.send(
            200,
            {
                "device_code": code,
                "user_code": USER_CODE,
                "verification_uri": f"{scheme}://accounts.x.example/device",
                "verification_uri_complete": f"{scheme}://accounts.x.example/device?user_code={USER_CODE}",
                "expires_in": 60,
                "interval": 1,
            },
        )

    def xai_token(self, form):
        state = self.server.state
        grant = form.get("grant_type")
        if grant == "refresh_token":
            return self.refresh("xai", form.get("refresh_token"), form.get("client_id"), XAI_CLIENT, form=form)
        if grant != "urn:ietf:params:oauth:grant-type:device_code":
            self.note("unsupported grant", form=form)
            return self.send(400, {"error": "unsupported_grant_type"})
        entry = state.device.get(form.get("device_code"))
        if entry is None or form.get("client_id") != XAI_CLIENT:
            self.note("invalid_grant", form=form)
            return self.send(400, {"error": "invalid_grant"})
        entry["polls"] += 1
        for word, error in (("deny", "access_denied"), ("expire", "expired_token")):
            if state.has(word):
                self.note(error, form=form)
                return self.send(400, {"error": error})
        if state.has("slow-down") and not entry["slowed"]:
            entry["slowed"] = True
            self.note("slow_down", form=form)
            return self.send(400, {"error": "slow_down"})
        if entry["polls"] <= state.number("pending", 2) + (1 if entry["slowed"] else 0):
            self.note("authorization_pending", form=form)
            return self.send(400, {"error": "authorization_pending"})
        state.device.pop(form.get("device_code"), None)
        answer = state.issue("xai")
        self.note("granted", form=form)
        self.send(200, answer)

    def answer(self, path, body):
        state = self.server.state
        bearer, key = self.bearer(), self.headers.get("x-api-key")
        if path == "/v1/messages":
            ok = (bearer is not None and bearer == state.access["anthropic"]) or (key is not None and key == state.key)
        elif path == "/v1/responses":
            ok = bearer is not None and bearer in (state.access["xai"], state.key)
        else:
            ok = bearer is None or bearer == state.key
        if ok and path == "/v1/messages" and state.has("reject-granted") and bearer == state.granted:
            time.sleep(0.5)
            ok = False
        if not ok:
            self.note("unauthorized", body)
            return self.send(401, {"type": "error", "error": {"type": "authentication_error", "message": "bad token"}})
        if state.has("msg-403"):
            self.note("forbidden", body)
            return self.send(403, {"error": {"message": "this account is not allowed"}})
        self.note("answered", body)
        if path == "/v1/messages":
            events = [
                (
                    "message_start",
                    {
                        "type": "message_start",
                        "message": {
                            "id": "msg_gate",
                            "type": "message",
                            "role": "assistant",
                            "content": [],
                            "usage": {"input_tokens": 1, "output_tokens": 0},
                        },
                    },
                ),
                (
                    "content_block_start",
                    {"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}},
                ),
                (
                    "content_block_delta",
                    {"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": ANSWER}},
                ),
                ("content_block_stop", {"type": "content_block_stop", "index": 0}),
                (
                    "message_delta",
                    {"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"output_tokens": 1}},
                ),
                ("message_stop", {"type": "message_stop"}),
            ]
            raw = "".join(f"event: {name}\ndata: {json.dumps(data)}\n\n" for name, data in events)
        elif path == "/v1/responses":
            raw = (
                f"data: {json.dumps({'type': 'response.output_text.delta', 'delta': ANSWER})}\n\n"
                f"data: {json.dumps({'type': 'response.completed', 'response': {'usage': {'input_tokens': 1}}})}\n\n"
            )
        else:
            chunk = {"object": "chat.completion.chunk", "choices": [{"index": 0, "delta": {"content": ANSWER}}]}
            stop = {"object": "chat.completion.chunk", "choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}]}
            raw = f"data: {json.dumps(chunk)}\n\ndata: {json.dumps(stop)}\n\ndata: [DONE]\n\n"
        self.send(200, raw=raw.encode(), kind="text/event-stream")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--log", required=True)
    parser.add_argument("--port-file", required=True)
    parser.add_argument("--scenario-file")
    parser.add_argument("--key")
    args = parser.parse_args()
    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    server.state = State(args.log, args.scenario_file, args.key)
    Path(args.port_file).write_text(str(server.server_address[1]), encoding="utf-8")
    server.serve_forever()


if __name__ == "__main__":
    main()
