#!/usr/bin/python3
"""A fake of the ChatGPT sign-in for the Accounts & models gates: an HTTP server on 127.0.0.1 that plays the parts of
OpenAI's service Boltty's sign-in talks to, as OpenAI's sign-in documentation reads (designs/accounts-oauth-research.md),
and nothing of OpenAI's.

    fake_oauth_server.py --log PATH --port-file PATH [--scenario-file PATH]

Paths (all under the one port; the build's test seam points Boltty's authorize, token, api, jwks and issuer here):
  GET  /authorize     the gate plays the browser. A first sign-in names client_id=dynamic_agent_client (with
                      agent_name_hint and ext_agent_host_id): the fake registers it and answers 302 to redirect_uri with
                      ?code=...&state=...&client_id=oaiapp_... (the issued id). A later sign-in names that issued id,
                      carries id_token_hint or login_hint and no agent_name_hint. Every request needs nonce and
                      resource=https://api.openai.com/v1, a PKCE S256 challenge, response_type=code and the scopes.
                      Scenario `deny` answers ?error=access_denied.
  POST /oauth/token   grant_type authorization_code (checks the issued client_id, redirect_uri, the S256 of
                      code_verifier, resource, no client_secret) or refresh_token (rotates; an old refresh token is
                      refresh_token_reused). The id token is RS256-signed, with iss (this server), aud (the issued client
                      id), exp, iat, nonce, sub and email.
  GET  /jwks          the public key of the signing key (kid fake-1).
  GET  /v1/models, POST /v1/responses   the resource; 401 unless `Authorization: Bearer <current access token>`.

The scenario file holds words, space separated: ok; deny; expire (the current access token stops working until a refresh
succeeds; the word is removed once it has taken effect); refuse-refresh (every refresh answers invalid_grant); and the
id token faults bad-signature (signed by another key), bad-nonce, bad-aud, bad-iss, expired-id.

Every request is one JSON line in the log: {"event": "request", "id", "t", "method", "path", "headers", "body", "outcome"} (the body of a GET
is its query). Tokens are random text. RSA signing uses the openssl command line, so the fake needs nothing installed.
"""

import argparse
import base64
import hashlib
import json
import secrets
import subprocess
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlsplit

EMAIL = "sam@example.com"
SUBJECT = "user-fixture-0001"
RESOURCE = "https://api.openai.com/v1"
SCOPE = "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct"
FIRST_CLIENT = "dynamic_agent_client"


def b64(data):
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode()


class Key:
    """An RSA signing key made with openssl; `sign` gives an RS256 signature."""

    def __init__(self, folder):
        self.path = Path(folder) / f"key-{secrets.token_hex(4)}.pem"
        subprocess.run(["openssl", "genrsa", "-out", str(self.path), "2048"], check=True, capture_output=True)
        out = subprocess.run(["openssl", "rsa", "-in", str(self.path), "-noout", "-modulus"], check=True, capture_output=True, text=True).stdout
        self.n = b64(bytes.fromhex(out.strip().split("=", 1)[1]))

    def sign(self, data):
        return subprocess.run(["openssl", "dgst", "-sha256", "-sign", str(self.path)], input=data, check=True, capture_output=True).stdout

    def jwk(self):
        return {"kty": "RSA", "alg": "RS256", "use": "sig", "kid": "fake-1", "n": self.n, "e": "AQAB"}


class State:
    def __init__(self, log, scenario_file, port):
        self.log, self.scenario_file, self.port = log, scenario_file, port
        self.lock = threading.Lock()
        self.count = 0
        self.codes = {}
        self.clients = set()
        self.access = None
        self.refresh = None
        self.old_refresh = set()
        self.stale = False
        folder = tempfile.mkdtemp(prefix="fake-oauth-")
        self.key, self.other_key = Key(folder), Key(folder)

    @property
    def issuer(self):
        return f"http://127.0.0.1:{self.port}"

    def words(self):
        path = Path(self.scenario_file) if self.scenario_file else None
        text = path.read_text(encoding="utf-8").strip() if path and path.is_file() else ""
        return (text or "ok").split()

    def has(self, word):
        return word in self.words()

    def write(self, **fields):
        with self.lock:
            self.count += 1
            with Path(self.log).open("a", encoding="utf-8") as out:
                out.write(json.dumps({"event": "request", "id": self.count, "t": time.time(), **fields}) + "\n")

    def id_token(self, client, nonce):
        now = int(time.time())
        claims = {
            "iss": "https://wrong.invalid" if self.has("bad-iss") else self.issuer,
            "aud": "someone-else" if self.has("bad-aud") else client,
            "sub": SUBJECT,
            "email": EMAIL,
            "iat": now,
            "exp": now - 60 if self.has("expired-id") else now + 3600,
            "nonce": "not-the-nonce" if self.has("bad-nonce") else nonce,
        }
        head = b64(json.dumps({"alg": "RS256", "typ": "JWT", "kid": "fake-1"}).encode())
        body = b64(json.dumps(claims).encode())
        key = self.other_key if self.has("bad-signature") else self.key
        return f"{head}.{body}.{b64(key.sign(f'{head}.{body}'.encode()))}"

    def issue(self, client, nonce):
        self.stale = False
        self.access = "at_" + secrets.token_hex(24)
        if self.refresh:
            self.old_refresh.add(self.refresh)
        self.refresh = "rt_" + secrets.token_hex(24)
        return {
            "access_token": self.access,
            "refresh_token": self.refresh,
            "id_token": self.id_token(client, nonce),
            "token_type": "Bearer",
            "expires_in": 3600,
            "scope": SCOPE,
        }


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *args):
        pass

    def body(self):
        length = int(self.headers.get("Content-Length") or 0)
        raw = self.rfile.read(length).decode("utf-8", "replace") if length else ""
        if "json" in self.headers.get("Content-Type", ""):
            try:
                return json.loads(raw)
            except ValueError:
                return raw
        return {key: values[0] for key, values in parse_qs(raw).items()}

    def send(self, status, obj=None, headers=None, raw=None, kind="application/json"):
        data = raw if raw is not None else json.dumps(obj).encode()
        self.send_response(status)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Connection", "close")
        for key, value in (headers or {}).items():
            self.send_header(key, value)
        self.end_headers()
        self.wfile.write(data)
        self.close_connection = True

    def note(self, body, outcome):
        self.server.state.write(method=self.command, path=self.path, headers=dict(self.headers.items()), body=body, outcome=outcome)

    def redirect(self, location):
        self.send(302, headers={"Location": location}, raw=b"")

    def do_GET(self):
        state, url = self.server.state, urlsplit(self.path)
        query = {key: values[0] for key, values in parse_qs(url.query).items()}
        if url.path == "/authorize":
            return self.authorize(query)
        if url.path == "/jwks":
            self.note(query, "jwks")
            return self.send(200, {"keys": [state.key.jwk()]})
        if url.path == "/v1/models":
            return self.resource(None)
        self.note(query, "no route")
        self.send(404, {"error": "no route"})

    def authorize(self, query):
        state = self.server.state
        redirect, mine, client = query.get("redirect_uri", ""), query.get("state", ""), query.get("client_id", "")
        if state.has("deny"):
            self.note(query, "denied")
            return self.redirect(f"{redirect}?error=access_denied&state={mine}")
        problems = []
        if query.get("response_type") != "code" or query.get("code_challenge_method") != "S256" or not query.get("code_challenge"):
            problems.append("pkce")
        if len(query.get("nonce", "")) < 16:
            problems.append("nonce")
        if query.get("resource") != RESOURCE:
            problems.append("resource")
        if query.get("scope") != SCOPE:
            problems.append("scope")
        first = client == FIRST_CLIENT
        if first and (query.get("agent_name_hint") != "Boltty" or not query.get("ext_agent_host_id")):
            problems.append("registration")
        if not first and (client not in state.clients or "agent_name_hint" in query or not (query.get("id_token_hint") or query.get("login_hint"))):
            problems.append("client")
        if problems:
            self.note(query, "bad " + ",".join(problems))
            return self.redirect(f"{redirect}?error=invalid_request&state={mine}")
        issued = "oaiapp_" + secrets.token_hex(6) if first else client
        state.clients.add(issued)
        code = "fake-code-" + secrets.token_hex(8)
        state.codes[code] = {"challenge": query["code_challenge"], "redirect": redirect, "client": issued, "nonce": query["nonce"]}
        self.note(query, "registered" if first else "code")
        extra = f"&client_id={issued}" if first else ""
        self.redirect(f"{redirect}?code={code}&state={mine}{extra}")

    def do_POST(self):
        url = urlsplit(self.path)
        body = self.body()
        if url.path == "/oauth/token":
            return self.token(body)
        if url.path == "/v1/responses":
            return self.resource(body)
        self.note(body, "no route")
        self.send(404, {"error": "no route"})

    def token(self, body):
        state = self.server.state
        body = body if isinstance(body, dict) else {}
        grant = body.get("grant_type")
        if grant == "authorization_code":
            entry = state.codes.pop(body.get("code"), None)
            verifier = body.get("code_verifier") or ""
            challenge = b64(hashlib.sha256(verifier.encode()).digest())
            problems = []
            if entry is None:
                problems.append("code")
            else:
                if entry["challenge"] != challenge:
                    problems.append("verifier")
                if entry["redirect"] != body.get("redirect_uri"):
                    problems.append("redirect_uri")
                if entry["client"] != body.get("client_id"):
                    problems.append("client_id")
            if body.get("resource") != RESOURCE:
                problems.append("resource")
            if "client_secret" in body:
                problems.append("client_secret")
            self.note(body, "invalid_grant " + ",".join(problems) if problems else "granted")
            if problems:
                return self.send(400, {"error": "invalid_grant"})
            return self.send(200, state.issue(entry["client"], entry["nonce"]))
        if grant == "refresh_token":
            presented = body.get("refresh_token")
            if state.has("refuse-refresh"):
                self.note(body, "refused")
                return self.send(400, {"error": "invalid_grant"})
            if presented in state.old_refresh:
                self.note(body, "reuse")
                return self.send(400, {"error": "refresh_token_reused"})
            if presented != state.refresh:
                self.note(body, "unknown")
                return self.send(400, {"error": "invalid_grant"})
            self.note(body, "refreshed")
            return self.send(200, state.issue(body.get("client_id") or FIRST_CLIENT, "refresh"))
        self.note(body, "bad grant")
        self.send(400, {"error": "unsupported_grant_type"})

    def resource(self, body):
        state = self.server.state
        if state.has("expire"):
            state.stale = True
            rest = [w for w in state.words() if w != "expire"] or ["ok"]
            Path(state.scenario_file).write_text(" ".join(rest) + "\n", encoding="utf-8")
        bearer = self.headers.get("Authorization", "")
        if state.stale or bearer != f"Bearer {state.access}":
            self.note(body, "unauthorized")
            return self.send(401, {"error": {"message": "expired or unknown token"}})
        self.note(body, "answered")
        if self.command == "GET":
            return self.send(200, {"data": [{"id": "plan-model-a"}, {"id": "plan-model-b"}]})
        text = json.dumps({"type": "response.output_text.delta", "delta": "COMMAND: true"})
        done = json.dumps({"type": "response.completed"})
        self.send(200, raw=f"data: {text}\n\ndata: {done}\n\n".encode(), kind="text/event-stream")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--log", required=True)
    parser.add_argument("--port-file", required=True)
    parser.add_argument("--scenario-file")
    args = parser.parse_args()
    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    server.state = State(args.log, args.scenario_file, server.server_address[1])
    Path(args.port_file).write_text(str(server.server_address[1]), encoding="utf-8")
    server.serve_forever()


if __name__ == "__main__":
    main()
