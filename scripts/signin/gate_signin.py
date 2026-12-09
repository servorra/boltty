#!/usr/bin/python3
"""Gate for the Anthropic and xAI sign-ins (designs/signin-prompts-plan.md section 11, checks 1 to 13).

Usage: gate_signin.py [--app PATH] [--fault NAME] [--only 1,2,...] [--keep]

Checks 1 to 10 and 12 drive a private session server (`boltty-server` beside --app) through the owner operations of
signin_kit's contract, against fake_signin.py (Anthropic's and xAI's sign-in and APIs, played on 127.0.0.1), with a
private keyring. Checks 11 and 13, and the dialog half of 3, need the window (gate_signin_window.py). Nothing here
contacts a provider, signs in to a real account or starts a program of the user's: `claude` and `grok` on PATH are
stand-ins that record any start, and every check ends with none recorded.

Expected values, fixed before the build (2026-12-09):
  1  anthropic-start   ai_signin_start anthropic gives a url at the authorize seam with client_id
                       9d1c250a-e61b-44d9-88ed-5944d1962f5e, response_type code, code_challenge_method S256, a
                       code_challenge, state, scope exactly ANTHROPIC_SCOPE and redirect_uri
                       http://localhost:PORT/callback (PORT the seam's port, as `port` says); the server listens on PORT
                       on 127.0.0.1 and on no other address; after the callback the token request's code_verifier has
                       S256 equal to the url's code_challenge. Faults anthropic-listener-any-address.
  2  anthropic-state   a callback with the fake's code and state "wrong-state" signs nothing in: 2 s later the status
                       is not signed_in, the fake has 0 token requests and the keyring no sign-in item. The callback
                       with the right state: signed_in within 8 s; the fake's one token request is JSON with
                       grant_type authorization_code, the code, code_verifier, the url's redirect_uri, client_id and
                       state, and was granted. Fault anthropic-state-not-checked.
  3  paste             pasting the address the browser landed on signs in, as does a fresh attempt's `code#state`
                       (each one granted token request); a paste of "" or "   " fails with code no_code and message
                       "Paste the code or the address first." and posts nothing; a paste with no attempt fails with
                       no_attempt "Start the sign-in first."; a `code#other-state` fails with wrong_state "This code
                       belongs to another sign-in. Start again." and posts nothing. Fault empty-paste-posted.
  4  no-token-leak     after signing in to both, asking over both routes and a pane printing the Anthropic access
                       token: no 8 characters of any issued token (access or refresh) in the server's stderr, any reply
                       the owner connection received (status, ai_signin_status, ai_conversation), the events the owner
                       read, or any file under the server's HOME, config, data, state, cache and runtime folders; the
                       ask's request body holds no 8 characters of the printed token. Faults token-not-masked,
                       token-in-log.
  5  refresh           with expires_in 310 (refresh due 10 s after the exchange): an ask at once sends no refresh;
                       after 11 s, an ask in each of two panes and Test (ai_provider_test signin/anthropic) on a second connection, at once and with the refresh answered after 2 s, cause exactly one refresh_token request (JSON, the old
                       refresh token, client_id) before their messages, both answers done; the keyring holds the new
                       refresh token. A refused refresh (invalid_grant): the ask fails with "Anthropic no longer
                       accepts this sign-in. Sign in again on Accounts & models, or choose another model." and the
                       status is ended. Two answers refused with 401 at once (the stand-in refuses the sign-in's first token, each 401
                       held 0.5 s, and holds the refresh 2 s): exactly 2 refused messages, exactly one refresh, both
                       answers done. Faults two-refreshers, ended-not-shown.
  6  identity          an ask over signin/anthropic/claude-sonnet-5-5 reaches /v1/messages with authorization
                       "Bearer <access>", no x-api-key, user-agent claude-cli/N.N.N, x-app cli, anthropic-beta holding
                       claude-code-20250219 and oauth-2025-04-20, and a system list whose first block's text is exactly
                       IDENTITY and which has a second block with non-empty text. Fault identity-missing.
  7  xai-start         ai_signin_start xai: the device request's form fields are exactly client_id
                       b1a00492-073a-47ea-816f-4c329264a828 and scope XAI_SCOPE; the result's verification_uri is the
                       fake's https address. With an http verification_uri: signin_failed "xAI sent a sign-in address
                       that is not https. Nothing was saved.", and 3 s later no poll. Faults device-extra-field,
                       device-http-accepted.
  8  xai-poll          interval 1: polls 1.0 to 1.75 s apart; after slow_down the next poll 6.0 to 6.75 s later;
                       access_denied gives failed "You did not allow Boltty to use your xAI account. Nothing was saved.";
                       expired_token gives failed "The code expired before the sign-in finished. Start again."; after
                       Cancel at most one more poll and none 3 s later. Every poll is form grant_type
                       urn:ietf:params:oauth:grant-type:device_code with client_id and device_code. Fault
                       slow-down-ignored.
  9  xai-request       an ask over signin/xai/grok-4 reaches /v1/responses with authorization "Bearer <access>" and
                       none of x-api-key, x-app, anthropic-beta, anthropic-version, anthropic-dangerous-direct-browser-
                       access, and no user-agent starting claude-cli. Fault xai-gets-identity.
  10 xai-403           with the API answering 403: the ask fails with "xAI answered 403: this account is not eligible
                       for a sign-in. Use an API key below instead."; the fake saw exactly one /v1/responses request and
                       no refresh; the status is refused with that reason; the record stays. Fault xai-403-retried.
  12 no-keyring        a bus with no Secret Service: ai_signin_start anthropic fails no_keyring "The Anthropic sign-in
                       needs the system keyring", xai "The xAI sign-in needs the system keyring", the fake has no
                       request, both statuses are {state none, keyring missing}; an ask over local/qwen3-coder is done.
                       Fault signin-without-keyring.
Every check also fails if the `claude` or `grok` stand-in recorded a start.
"""

import itertools
import json
import sys
import threading
import time
from pathlib import Path
from urllib.parse import parse_qs, urlsplit

sys.path.insert(0, str(Path(__file__).resolve().parent))
import signin_kit as sk

FAULTS = {
    "anthropic-listener-any-address": ["1"],
    "anthropic-state-not-checked": ["2"],
    "empty-paste-posted": ["3"],
    "token-not-masked": ["4"],
    "token-in-log": ["4"],
    "two-refreshers": ["5"],
    "ended-not-shown": ["5"],
    "identity-missing": ["6"],
    "device-extra-field": ["7"],
    "device-http-accepted": ["7"],
    "slow-down-ignored": ["8"],
    "xai-gets-identity": ["9"],
    "xai-403-retried": ["10"],
    "signin-without-keyring": ["12"],
}
G = sk.Gate("gate-signin", FAULTS)
TOKEN_PATH, DEVICE_PATH, XAI_TOKEN_PATH = "/v1/oauth/token", "/oauth2/device/code", "/oauth2/token"
ENDED = "Anthropic no longer accepts this sign-in. Sign in again on Accounts & models, or choose another model."
NOT_ELIGIBLE = "xAI answered 403: this account is not eligible for a sign-in. Use an API key below instead."
DENIED = "You did not allow Boltty to use your xAI account. Nothing was saved."
EXPIRED = "The code expired before the sign-in finished. Start again."
NOT_HTTPS = "xAI sent a sign-in address that is not https. Nothing was saved."


class Rig:
    """A fake, a keyring and a server, opened and closed together."""

    def __init__(self, app, fault, keep, secrets=True):
        self.app, self.fault, self.keep, self.secrets = app, fault, keep, secrets

    def __enter__(self):
        self.work = sk.scratch("boltty-sgn-rig-")
        self.keyring = sk.kit.PrivateKeyring(secrets=self.secrets).__enter__()
        self.fake = sk.Fake(self.work / "fake").__enter__()
        self.server = sk.Server(self.app, self.fake, self.keyring, self.fault, self.keep)
        self.owner = self.server.owner()
        return self

    def __exit__(self, *exc):
        for part in (self.server, self.fake, self.keyring):
            try:
                part.__exit__(None, None, None)
            except Exception as problem:  # noqa: BLE001  (tidying goes on with the next part)
                print(f"note: closing {type(part).__name__}: {problem!r}", file=sys.stderr)
        if not self.keep:
            import shutil

            shutil.rmtree(self.work, ignore_errors=True)
        return False


def query_of(url):
    return {k: v[0] for k, v in parse_qs(urlsplit(url).query).items()}


def tokens(rig, path):
    return [r for r in rig.fake.requests(path)]


def no_stand_ins(rig, wrong):
    if rig.server.started():
        wrong.append(f"a stand-in program was started: {rig.server.started()}")


def error(reply):
    e = reply.get("error") or {}
    return e.get("code"), e.get("message")


@G.check("1", "anthropic-start")
def c1(g, app, fault, keep):
    wrong = []
    with Rig(app, fault, keep) as rig:
        started = rig.owner.call(4, "ai_signin_start", provider="anthropic")
        url, port = started.get("url") or "", rig.server.port
        parts, q = urlsplit(url), query_of(url)
        if f"{parts.scheme}://{parts.netloc}{parts.path}" != rig.fake.base + "/oauth/authorize":
            wrong.append(f"the url is not at the authorize seam: {url}")
        want = {
            "client_id": sk.ANTHROPIC_CLIENT,
            "response_type": "code",
            "code_challenge_method": "S256",
            "scope": sk.ANTHROPIC_SCOPE,
            "redirect_uri": f"http://localhost:{port}/callback",
        }
        for key, value in want.items():
            if q.get(key) != value:
                wrong.append(f"{key} {q.get(key)!r}, want {value!r}")
        for key in ("code_challenge", "state"):
            if not q.get(key):
                wrong.append(f"no {key}")
        if started.get("port") != port or started.get("redirect") != want["redirect_uri"]:
            wrong.append(f"start result port {started.get('port')!r} redirect {started.get('redirect')!r}")
        heard = {a for a, p in sk.listeners(rig.server.pids()) if p == port}
        if heard != {"127.0.0.1"}:
            wrong.append(f"listens on port {port} at {sorted(heard) or 'nothing'}, want 127.0.0.1 only")
        _, location = sk.get(url)
        if location:
            try:
                sk.get(location)
            except OSError:
                pass
        sk.wait_for(lambda: tokens(rig, TOKEN_PATH), 5)
        sent = [r["body"] or {} for r in tokens(rig, TOKEN_PATH)]
        if len(sent) != 1 or sk_s256(sent[0].get("code_verifier") or "") != q.get("code_challenge"):
            wrong.append(f"token requests {len(sent)}; the verifier's S256 does not match the challenge")
        no_stand_ins(rig, wrong)
    g.say("1", wrong)


def sk_s256(verifier):
    import hashlib
    from base64 import urlsafe_b64encode

    return urlsafe_b64encode(hashlib.sha256(verifier.encode()).digest()).rstrip(b"=").decode()


@G.check("2", "anthropic-state")
def c2(g, app, fault, keep):
    wrong = []
    with Rig(app, fault, keep) as rig:
        started = rig.owner.call(4, "ai_signin_start", provider="anthropic")
        _, location = sk.get(started["url"])
        q = query_of(location)
        bad = location.split("?")[0] + f"?code={q['code']}&state=wrong-state"
        try:
            sk.get(bad)
        except OSError:
            pass
        time.sleep(2)
        if sk.status(rig.owner, "anthropic").get("state") == "signed_in":
            wrong.append("a callback with a wrong state signed in")
        if tokens(rig, TOKEN_PATH):
            wrong.append(f"a wrong state posted {len(tokens(rig, TOKEN_PATH))} token request(s)")
        if sk.record(rig.keyring, "anthropic") is not None:
            wrong.append("a wrong state left a record in the keyring")
        # The right state: a fresh attempt (the first may have ended), as a person would try again.
        if sk.status(rig.owner, "anthropic").get("state") != "waiting":
            rig.owner.ask(4, "ai_signin_dismiss", provider="anthropic")
            started = rig.owner.call(4, "ai_signin_start", provider="anthropic")
            _, location = sk.get(started["url"])
        try:
            sk.get(location)
        except OSError:
            pass
        if not sk.wait_for(lambda: sk.status(rig.owner, "anthropic").get("state") == "signed_in", 8):
            wrong.append(f"the right state did not sign in: {sk.status(rig.owner, 'anthropic')}")
        posted = tokens(rig, TOKEN_PATH)
        body = (posted[-1]["body"] or {}) if posted else {}
        q2 = query_of(started["url"])
        want = {
            "grant_type": "authorization_code",
            "code": query_of(location)["code"],
            "redirect_uri": q2.get("redirect_uri"),
            "client_id": sk.ANTHROPIC_CLIENT,
            "state": q2.get("state"),
        }
        if len(posted) != 1 or posted[-1]["outcome"] != "granted":
            wrong.append(f"{len(posted)} token request(s), last {posted[-1]['outcome'] if posted else None}")
        for key, value in want.items():
            if body.get(key) != value:
                wrong.append(f"token request {key} {body.get(key)!r}, want {value!r}")
        if not body.get("code_verifier"):
            wrong.append("no code_verifier")
        no_stand_ins(rig, wrong)
    g.say("2", wrong)


@G.check("3", "paste")
def c3(g, app, fault, keep):
    wrong = []
    with Rig(app, fault, keep) as rig:
        reply = rig.owner.ask(4, "ai_signin_code", provider="anthropic", code="abc#def")
        if error(reply) != ("no_attempt", "Start the sign-in first."):
            wrong.append(f"paste with no attempt: {error(reply)}")
        sk.sign_in_anthropic(rig.owner, how="address")
        rig.owner.call(4, "ai_signout", provider="anthropic")
        started = rig.owner.call(4, "ai_signin_start", provider="anthropic")
        before = len(tokens(rig, TOKEN_PATH))
        for blank in ("", "   "):
            reply = rig.owner.ask(4, "ai_signin_code", provider="anthropic", code=blank)
            if error(reply) != ("no_code", "Paste the code or the address first."):
                wrong.append(f"paste {blank!r}: {error(reply)}")
        _, location = sk.get(started["url"])
        q = query_of(location)
        reply = rig.owner.ask(4, "ai_signin_code", provider="anthropic", code=f"{q['code']}#other-state")
        if error(reply) != ("wrong_state", "This code belongs to another sign-in. Start again."):
            wrong.append(f"paste with another state: {error(reply)}")
        if len(tokens(rig, TOKEN_PATH)) != before:
            wrong.append(f"blank or wrong pastes posted {len(tokens(rig, TOKEN_PATH)) - before} token request(s)")
        if sk.status(rig.owner, "anthropic").get("state") != "waiting":
            rig.owner.ask(4, "ai_signin_dismiss", provider="anthropic")
            started = rig.owner.call(4, "ai_signin_start", provider="anthropic")
            _, location = sk.get(started["url"])
            q = query_of(location)
        rig.owner.call(4, "ai_signin_code", provider="anthropic", code=f"{q['code']}#{q['state']}")
        if not sk.wait_for(lambda: sk.status(rig.owner, "anthropic").get("state") == "signed_in", 8):
            wrong.append(f"code#state did not sign in: {sk.status(rig.owner, 'anthropic')}")
        granted = [r for r in tokens(rig, TOKEN_PATH) if r["outcome"] == "granted"]
        if len(granted) != 2 or len(tokens(rig, TOKEN_PATH)) != 2:
            wrong.append(f"{len(tokens(rig, TOKEN_PATH))} token requests, {len(granted)} granted; want 2 and 2")
        no_stand_ins(rig, wrong)
    g.say("3", wrong)


def anthropic_models(rig):
    entries = [
        sk.signin_entry("anthropic", "claude-sonnet-5-5"),
        sk.signin_entry("xai", "grok-4"),
        sk.local_entry("qwen3-coder", rig.fake),
    ]
    sk.models_set(rig.owner, entries, entries[0]["name"])
    return entries


@G.check("4", "no-token-leak")
def c4(g, app, fault, keep):
    wrong = []
    with Rig(app, fault, keep) as rig:
        events = rig.server.owner()
        sk.sign_in_anthropic(rig.owner)
        sk.sign_in_xai(rig.owner, rig.fake)
        anthropic_models(rig)
        tab = sk.pane(rig.owner)
        access = (sk.record(rig.keyring, "anthropic") or {}).get("access_token") or ""
        rig.owner.call(
            3,
            "input",
            tab_id=tab,
            data=__import__("base64").b64encode(f"printf 'tok: %s\\n' '{access}'\n".encode()).decode(),
        )
        time.sleep(1)
        for model in ("signin/anthropic/claude-sonnet-5-5", "signin/xai/grok-4"):
            answer = sk.ask(rig.owner, tab, "what is this", model=model)
            if answer.get("state") != "done":
                wrong.append(f"ask over {model}: {answer.get('state')} {answer.get('error')}")
        rig.owner.ask(1, "status")
        for provider in ("anthropic", "xai"):
            sk.status(rig.owner, provider)
        cursor = 0
        for _ in range(3):
            page = events.call(4, "events", after=cursor, tab_id=tab, timeout_ms=300)
            cursor = page["next_cursor"]
        issued = []
        for provider in ("anthropic", "xai"):
            rec = sk.record(rig.keyring, provider) or {}
            issued += [rec.get("access_token"), rec.get("refresh_token")]
        issued += [
            r.get("body", {}).get("refresh_token") for r in tokens(rig, TOKEN_PATH) if isinstance(r.get("body"), dict)
        ]
        issued = [t for t in issued if t]
        if len(issued) < 4:
            wrong.append(f"the keyring holds {len(issued)} tokens, want both providers' access and refresh")
        messages = [json.dumps(r["body"]) for r in rig.fake.requests("/v1/messages")]
        if not messages or any(sk.leaks(m, access) for m in messages):
            wrong.append("the ask's request body holds the printed access token (or there was no request)")
        replies = "".join(rig.owner.replies)
        for token in issued:
            if sk.leaks(rig.server.stderr(), token):
                wrong.append("the server's stderr holds a token")
            if sk.leaks(replies + "".join(events.replies), token):
                wrong.append("a reply to the owner holds a token")
        found = sk.scan(rig.server.work, issued, skip=[rig.server.work / "stand-ins"])
        if found:
            wrong.append(f"files holding a token: {found}")
        no_stand_ins(rig, wrong)
    g.say("4", wrong)


@G.check("5", "refresh")
def c5(g, app, fault, keep):
    wrong = []
    with Rig(app, fault, keep) as rig:
        rig.fake.scenario("expires-310")
        sk.sign_in_anthropic(rig.owner)
        signed = time.monotonic()
        old = (sk.record(rig.keyring, "anthropic") or {}).get("refresh_token")
        anthropic_models(rig)
        first, second = sk.pane(rig.owner), sk.pane(rig.owner)
        sk.ask(rig.owner, first, "one")
        refreshes = lambda: [
            r for r in tokens(rig, TOKEN_PATH) if (r["body"] or {}).get("grant_type") == "refresh_token"
        ]
        if refreshes():
            wrong.append("a refresh before it was due")
        time.sleep(max(0, signed + 11.5 - time.monotonic()))
        rig.fake.scenario("expires-310", "slow-refresh")
        before = len(rig.fake.requests("/v1/messages"))
        # Two askers of the token at once: an ask, and Test (the models list) on a second owner connection, which the
        # server serves beside the ask. The stand-in holds the refresh 2 s, so the second asker comes while it waits.
        tester, tested = rig.server.owner(), {}

        def test_models():
            tested["reply"] = tester.ask(4, "ai_provider_test", owner="signin/anthropic", url="")

        thread = threading.Thread(target=test_models)
        sk.ask_start(rig.owner, first, "two")
        thread.start()
        sk.ask_start(rig.owner, second, "two")
        thread.join(20)
        sk.wait_for(lambda: len(rig.fake.requests("/v1/messages")) >= before + 2, 15)
        if not (tested.get("reply") or {}).get("ok"):
            wrong.append(f"Test during the refresh: {(tested.get('reply') or {}).get('error')}")
        time.sleep(1)
        rig.fake.scenario("expires-310")
        got = refreshes()
        if len(got) != 1:
            wrong.append(f"{len(got)} refresh requests for two asks, want 1")
        else:
            body = got[0]["body"] or {}
            if body.get("refresh_token") != old or body.get("client_id") != sk.ANTHROPIC_CLIENT:
                wrong.append(
                    f"the refresh sent refresh_token old={body.get('refresh_token') == old}, client_id {body.get('client_id')!r}"
                )
            later = rig.fake.requests("/v1/messages")[before:]
            if any(r["t"] < got[0]["t"] for r in later):
                wrong.append("a message went out before the refresh")
        states = [(sk.conversation(rig.owner, t)[-1:] or [{}])[0].get("state") for t in (first, second)]
        if states != ["done", "done"]:
            wrong.append(f"the two asks ended {states}")
        if (sk.record(rig.keyring, "anthropic") or {}).get("refresh_token") in (None, old):
            wrong.append("the keyring does not hold the new refresh token")
        rig.fake.scenario("expires-310", "refuse-refresh")
        time.sleep(11.5)
        answer = sk.ask(rig.owner, first, "three")
        if answer.get("state") != "failed" or answer.get("error") != ENDED:
            wrong.append(f"after a refused refresh: {answer.get('state')} {answer.get('error')!r}")
        if sk.status(rig.owner, "anthropic").get("state") != "ended":
            wrong.append(f"status after a refused refresh: {sk.status(rig.owner, 'anthropic')}")
        no_stand_ins(rig, wrong)
    # Two answers refused at once: each answer's own thread asks for a new token after a 401. The stand-in refuses the
    # first token (held 0.5 s, so both are in flight) and holds the refresh 2 s.
    with Rig(app, fault, keep) as rig:
        sk.sign_in_anthropic(rig.owner)
        anthropic_models(rig)
        first, second = sk.pane(rig.owner), sk.pane(rig.owner)
        rig.fake.scenario("reject-granted", "slow-refresh")
        sk.ask_start(rig.owner, first, "four")
        sk.ask_start(rig.owner, second, "four")
        sk.wait_for(
            lambda: all(
                (sk.conversation(rig.owner, t)[-1:] or [{}])[0].get("state") not in (None, "streaming")
                for t in (first, second)
            ),
            20,
        )
        time.sleep(1)
        got = [r for r in tokens(rig, TOKEN_PATH) if (r["body"] or {}).get("grant_type") == "refresh_token"]
        states = [(sk.conversation(rig.owner, t)[-1:] or [{}])[0].get("state") for t in (first, second)]
        refused = [r for r in rig.fake.requests("/v1/messages") if r["outcome"] == "unauthorized"]
        if len(refused) != 2:
            wrong.append(f"{len(refused)} refused messages, want 2 (both answers in flight with the old token)")
        if len(got) != 1:
            wrong.append(f"{len(got)} refresh requests for two refused answers, want 1")
        if states != ["done", "done"]:
            wrong.append(f"the two refused answers ended {states}")
        no_stand_ins(rig, wrong)
    g.say("5", wrong)


@G.check("6", "identity")
def c6(g, app, fault, keep):
    wrong = []
    with Rig(app, fault, keep) as rig:
        sk.sign_in_anthropic(rig.owner)
        anthropic_models(rig)
        access = (sk.record(rig.keyring, "anthropic") or {}).get("access_token")
        answer = sk.ask(rig.owner, sk.pane(rig.owner), "hello", model="signin/anthropic/claude-sonnet-5-5")
        sent = rig.fake.requests("/v1/messages")
        if answer.get("state") != "done" or len(sent) != 1:
            wrong.append(f"ask {answer.get('state')} {answer.get('error')!r}, {len(sent)} message request(s)")
        if sent:
            h = {k.lower(): v for k, v in sent[0]["headers"].items()}
            body = sent[0]["body"] or {}
            if h.get("authorization") != f"Bearer {access}":
                wrong.append("authorization is not the sign-in's Bearer token")
            if "x-api-key" in h:
                wrong.append("x-api-key sent")
            import re

            if not re.fullmatch(r"claude-cli/\d+\.\d+\.\d+.*", h.get("user-agent", "")):
                wrong.append(f"user-agent {h.get('user-agent')!r}")
            if h.get("x-app") != "cli":
                wrong.append(f"x-app {h.get('x-app')!r}")
            beta = [b.strip() for b in h.get("anthropic-beta", "").split(",")]
            for want in ("claude-code-20250219", "oauth-2025-04-20"):
                if want not in beta:
                    wrong.append(f"anthropic-beta lacks {want}")
            system = body.get("system")
            if not isinstance(system, list) or len(system) < 2:
                wrong.append(f"system is not a list of at least two blocks: {json.dumps(system)[:200]}")
            else:
                if system[0].get("text") != sk.IDENTITY:
                    wrong.append(f"first system block {system[0].get('text')!r}")
                if not (system[1].get("text") or "").strip():
                    wrong.append("second system block empty")
        no_stand_ins(rig, wrong)
    g.say("6", wrong)


@G.check("7", "xai-start")
def c7(g, app, fault, keep):
    wrong = []
    with Rig(app, fault, keep) as rig:
        rig.fake.scenario("pending-1000")
        started = rig.owner.call(4, "ai_signin_start", provider="xai")
        device = rig.fake.requests(DEVICE_PATH)
        form = (device[0]["form"] or {}) if device else {}
        if form != {"client_id": sk.XAI_CLIENT, "scope": sk.XAI_SCOPE}:
            wrong.append(f"device request form {form}")
        if (
            started.get("verification_uri") != "https://accounts.x.example/device"
            or started.get("user_code") != "WDJB-MJHT"
        ):
            wrong.append(f"start result {started}")
        rig.owner.call(4, "ai_signin_cancel", provider="xai")
        time.sleep(2.5)
        rig.fake.scenario("device-http")
        polls = len(rig.fake.requests(XAI_TOKEN_PATH))
        reply = rig.owner.ask(4, "ai_signin_start", provider="xai")
        if error(reply) != ("signin_failed", NOT_HTTPS):
            wrong.append(f"an http page: {reply.get('error') or 'accepted'}")
        time.sleep(3)
        if len(rig.fake.requests(XAI_TOKEN_PATH)) != polls:
            wrong.append("polled after an http page")
        if sk.record(rig.keyring, "xai") is not None:
            wrong.append("a record was saved")
        no_stand_ins(rig, wrong)
    g.say("7", wrong)


def gaps(requests):
    times = [r["t"] for r in requests]
    return [round(b - a, 2) for a, b in itertools.pairwise(times)]


@G.check("8", "xai-poll")
def c8(g, app, fault, keep):
    wrong = []
    with Rig(app, fault, keep) as rig:

        def attempt(*words, wait=None, end=None):
            rig.owner.ask(4, "ai_signin_dismiss", provider="xai")
            rig.fake.scenario(*words)
            seen = len(rig.fake.requests(XAI_TOKEN_PATH))
            rig.owner.call(4, "ai_signin_start", provider="xai")
            if wait:
                time.sleep(wait)
            if end:
                sk.wait_for(lambda: sk.status(rig.owner, "xai").get("state") == end, 15)
            return rig.fake.requests(XAI_TOKEN_PATH)[seen:]

        polls = attempt("pending-2", end="signed_in")
        if len(polls) != 3 or not all(1.0 <= d <= 1.75 for d in gaps(polls)):
            wrong.append(f"pending-2: {len(polls)} polls, gaps {gaps(polls)} (want 3, 1.0 to 1.75 s)")
        for r in polls:
            f = r["form"] or {}
            if (
                f.get("grant_type") != "urn:ietf:params:oauth:grant-type:device_code"
                or f.get("client_id") != sk.XAI_CLIENT
                or not f.get("device_code")
            ):
                wrong.append(f"a poll's form {f}")
                break
        rig.owner.call(4, "ai_signout", provider="xai")
        polls = attempt("slow-down", "pending-0", end="signed_in")
        if len(polls) < 2 or not 6.0 <= gaps(polls)[0] <= 6.75:
            wrong.append(f"after slow_down: gaps {gaps(polls)} (want the first 6.0 to 6.75 s)")
        rig.owner.call(4, "ai_signout", provider="xai")
        for word, reason in (("deny", DENIED), ("expire", EXPIRED)):
            attempt(word, end="failed")
            got = sk.status(rig.owner, "xai")
            if got.get("state") != "failed" or got.get("reason") != reason:
                wrong.append(f"{word}: status {got}")
        rig.owner.ask(4, "ai_signin_dismiss", provider="xai")
        rig.fake.scenario("pending-1000")
        seen = len(rig.fake.requests(XAI_TOKEN_PATH))
        rig.owner.call(4, "ai_signin_start", provider="xai")
        sk.wait_for(lambda: len(rig.fake.requests(XAI_TOKEN_PATH)) > seen, 4)
        rig.owner.call(4, "ai_signin_cancel", provider="xai")
        at_cancel = len(rig.fake.requests(XAI_TOKEN_PATH))
        time.sleep(2)
        after = len(rig.fake.requests(XAI_TOKEN_PATH))
        time.sleep(3)
        if after - at_cancel > 1 or len(rig.fake.requests(XAI_TOKEN_PATH)) != after:
            wrong.append(
                f"after Cancel: {after - at_cancel} poll(s) in 2 s, then {len(rig.fake.requests(XAI_TOKEN_PATH)) - after} more"
            )
        no_stand_ins(rig, wrong)
    g.say("8", wrong)


@G.check("9", "xai-request")
def c9(g, app, fault, keep):
    wrong = []
    with Rig(app, fault, keep) as rig:
        sk.sign_in_xai(rig.owner, rig.fake)
        anthropic_models(rig)
        access = (sk.record(rig.keyring, "xai") or {}).get("access_token")
        answer = sk.ask(rig.owner, sk.pane(rig.owner), "hello", model="signin/xai/grok-4")
        sent = rig.fake.requests("/v1/responses")
        if answer.get("state") != "done" or len(sent) != 1:
            wrong.append(f"ask {answer.get('state')} {answer.get('error')!r}, {len(sent)} responses request(s)")
        if sent:
            h = {k.lower(): v for k, v in sent[0]["headers"].items()}
            if h.get("authorization") != f"Bearer {access}":
                wrong.append("authorization is not the sign-in's Bearer token")
            extra = [
                k
                for k in (
                    "x-api-key",
                    "x-app",
                    "anthropic-beta",
                    "anthropic-version",
                    "anthropic-dangerous-direct-browser-access",
                )
                if k in h
            ]
            if extra or h.get("user-agent", "").startswith("claude-cli"):
                wrong.append(f"identity headers sent to xAI: {extra} user-agent {h.get('user-agent')!r}")
        no_stand_ins(rig, wrong)
    g.say("9", wrong)


@G.check("10", "xai-403")
def c10(g, app, fault, keep):
    wrong = []
    with Rig(app, fault, keep) as rig:
        sk.sign_in_xai(rig.owner, rig.fake)
        anthropic_models(rig)
        rig.fake.scenario("msg-403")
        refreshes = len(rig.fake.requests(XAI_TOKEN_PATH))
        answer = sk.ask(rig.owner, sk.pane(rig.owner), "hello", model="signin/xai/grok-4", seconds=30)
        time.sleep(2)
        if answer.get("state") != "failed" or answer.get("error") != NOT_ELIGIBLE:
            wrong.append(f"ask {answer.get('state')} {answer.get('error')!r}")
        if len(rig.fake.requests("/v1/responses")) != 1:
            wrong.append(f"{len(rig.fake.requests('/v1/responses'))} responses requests, want 1 (no retry)")
        if len(rig.fake.requests(XAI_TOKEN_PATH)) != refreshes:
            wrong.append("a refresh after the 403")
        got = sk.status(rig.owner, "xai")
        if got.get("state") != "refused" or got.get("reason") != NOT_ELIGIBLE:
            wrong.append(f"status {got}")
        if sk.record(rig.keyring, "xai") is None:
            wrong.append("the record is gone")
        no_stand_ins(rig, wrong)
    g.say("10", wrong)


@G.check("12", "no-keyring")
def c12(g, app, fault, keep):
    wrong = []
    with Rig(app, fault, keep, secrets=False) as rig:
        for provider, name in (("anthropic", "Anthropic"), ("xai", "xAI")):
            reply = rig.owner.ask(4, "ai_signin_start", provider=provider)
            if error(reply) != ("no_keyring", f"The {name} sign-in needs the system keyring"):
                wrong.append(f"{provider} start without a keyring: {reply.get('error') or 'accepted'}")
            got = sk.status(rig.owner, provider)
            if got.get("state") != "none" or got.get("keyring") != "missing":
                wrong.append(f"{provider} status {got}")
        signin_requests = [r for r in rig.fake.requests() if r["path"] not in ("/v1/chat/completions",)]
        entries = [sk.local_entry("qwen3-coder", rig.fake)]
        sk.models_set(rig.owner, entries, entries[0]["name"])
        answer = sk.ask(rig.owner, sk.pane(rig.owner), "hello", model="local/qwen3-coder")
        if answer.get("state") != "done":
            wrong.append(f"the local model's answer: {answer.get('state')} {answer.get('error')!r}")
        if signin_requests:
            wrong.append(f"the stand-in was contacted: {[r['path'] for r in signin_requests]}")
        no_stand_ins(rig, wrong)
    g.say("12", wrong)


if __name__ == "__main__":
    sys.exit(G.main(sys.argv[1:]))
