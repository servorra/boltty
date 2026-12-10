#!/usr/bin/python3
"""Gate for Accounts & models, part three: the ChatGPT sign-in against a fake of OpenAI's service
(designs/gates-accounts.md section 5, AO1 to AO12).

Everything runs against fake_oauth_server.py on loopback, through the build's two test seams (the OpenAI base addresses,
and the sign-in URL written to the control record instead of a browser). The gate plays the browser itself: it reads the
`signin-url` landmark, asks the fake's authorize endpoint for its redirect, and calls Boltty's loopback listener with
it. Nothing here proves OpenAI accepts the flow; the real sign-in is a manual step for the owner and is never counted.

The sign-in record the gate expects in the private keyring (designs/gates-accounts.md D8): one item whose `url` starts
`boltty-ai:chatgpt@` and whose `username` is `chatgpt`, holding a JSON object with `client_id`, `issuer`, `subject`,
`email`, `access_token`, `refresh_token`, `id_token`, `scope` and `expires_at`. The install's `ext_agent_host_id` lives
in the window's state folder, never in the keyring.

Usage: gate_accounts_signin.py [--app PATH] [--fault NAME] [--only AOn] [--keep]
"""

import hashlib
import http.client
import json
import os.path
import re
import sys
import time
import xml.etree.ElementTree as ET
from base64 import urlsafe_b64encode
from pathlib import Path
from urllib.parse import parse_qs, urlsplit

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))  # importable from any folder, as gate-final loads it
import accounts_kit as ak
import gate_ai_help_api as api

kit = ak.kit
aset = ak.aset
# Every planted fault and the checks it must fail (gate-final's prove reads this map and runs each with --only).
FAULTS = {
    "consent-default-open": ["AO1"],
    "consent-opens-listener": ["AO1"],
    "listener-any-address": ["AO2"],
    "state-fixed": ["AO2"],
    "no-pkce": ["AO2"],
    "cancel-keeps-listener": ["AO3"],
    "state-not-checked": ["AO4"],
    "code-twice": ["AO4"],
    "verifier-not-sent": ["AO5"],
    "secret-sent": ["AO5"],
    "token-not-masked": ["AO6"],
    "token-in-log": ["AO13"],
    "token-copy-in-state": ["AO13"],
    "plan-note-missing": ["AO7"],
    "responses-sends-max-tokens": ["AO8"],
    "two-refreshers": ["AO9"],
    "ended-not-shown": ["AO9"],
    "sign-out-keeps-record": ["AO10"],
    "registers-again": ["AO14"],
    "id-token-unchecked": ["AO15"],
    "signin-without-keyring": ["AO11"],
    "signin-in-remote-window": ["AO12"],
    "harness-plant-token": ["AO12"],
}
G = ak.Gate("signin", FAULTS)
BUTTON = "Continue with ChatGPT"
SCOPE = "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct"
EMAIL = "sam@example.com"
RESOURCE = "https://api.openai.com/v1"
CONSENT_TITLE = "Use your ChatGPT plan in Boltty?"
CONSENT_LINES = [
    "Ask and the help panel will send your questions to OpenAI through your ChatGPT plan, with secrets masked first.",
    "Only those two. Coding agents in your panes, boltty mcp and the socket API never get the sign-in or a way to use it.",
    "What OpenAI tells Boltty: your name and email. Boltty shows the email on its card and does not read your ChatGPT conversations.",
    "Kept here. The sign-in is stored in this computer's keyring. It works for Plus and Pro plans, at no charge in Boltty. You can sign out at any time.",
]
DENIED = "You did not allow Boltty to use your ChatGPT plan, so requests could not run. Nothing was saved."
ENDED = "ChatGPT no longer accepts this sign-in. Ask and the help panel will say so and offer Choose model until you sign in again."
SIGN_OUT = "Sign out? Boltty forgets the sign-in on this computer."


# ---------------------------------------------------------------- helpers


# The ChatGPT plan's first model under its full name, `signin/openai/<model>`, as the config and the cards name it.
PLAN_A = "signin/openai/plan-model-a"


def chatgpt_model(base, model="plan-model-a"):
    """A ChatGPT-plan entry as the config holds it (D7): provider openai, protocol responses, auth chatgpt, under its
    full name."""
    entry = kit.model_entry(f"signin/openai/{model}", "cloud", "responses", base + "/v1", model, provider="openai")
    entry["auth"] = "chatgpt"
    return entry


def window(app, oauth, keyring, fault, keep, **options):
    return ak.window(app, None, keyring, fault, keep, signin=oauth.base, **options)


def dialog(win):
    return ak.dialog(win) or {}


def wait_dialog(win, which, seconds=4):
    return kit.wait_for(lambda: dialog(win).get("which") == which and dialog(win), seconds)


def dlg_press(win, label, wait=0.5):
    control = kit.wait_for(lambda: aset.find(win, "account-dialog", label), 3)
    if control is None:
        raise ak.Fail(f"no {label!r} in the dialog (it has {[c.get('label') for c in aset.controls(win) if c.get('group') == 'account-dialog']})")
    win.click_box(control["box"])
    time.sleep(wait)


def start(win):
    ak.open_accounts(win)
    ak.press(win, "openai", BUTTON)
    if not wait_dialog(win, "consent"):
        raise ak.Fail(f"no consent dialog after {BUTTON} (dialog {dialog(win)})")


def to_waiting(win):
    """From the consent dialog to the waiting one; returns the parsed sign-in URL."""
    dlg_press(win, "Open browser to sign in", 0.3)
    if not wait_dialog(win, "waiting"):
        raise ak.Fail(f"no waiting dialog (dialog {dialog(win)})")
    return signin_url(win)


def signin_url(win):
    got = kit.wait_for(lambda: (ak.lines(win, "signin-url") or [{}])[-1].get("url"), 4)
    if not got:
        raise ak.Fail("no signin-url landmark")
    parts = urlsplit(got)
    query = {k: v[0] for k, v in parse_qs(parts.query).items()}
    return {"url": got, "parts": parts, "q": query, "redirect": query.get("redirect_uri", "")}


def port_of(parsed):
    return urlsplit(parsed["redirect"]).port


def get(url, timeout=3):
    """One GET without following redirects: (status, Location or None, body)."""
    parts = urlsplit(url)
    conn = http.client.HTTPConnection(parts.hostname, parts.port, timeout=timeout)
    try:
        conn.request("GET", parts.path + (f"?{parts.query}" if parts.query else ""))
        answer = conn.getresponse()
        return answer.status, answer.getheader("Location"), answer.read()
    finally:
        conn.close()


def browser(parsed):
    """The gate plays the browser: the fake's authorize endpoint answers with the redirect back to Boltty."""
    status, location, _ = get(parsed["url"])
    if not location:
        raise ak.Fail(f"the fake's authorize endpoint gave {status} and no redirect")
    return location


def refused(port):
    try:
        get(f"http://127.0.0.1:{port}/auth/callback?state=x", 1)
    except OSError:
        return True
    return False


def changed(location, **fields):
    """`location` with the query's fields replaced (a value of None removes one)."""
    parts = urlsplit(location)
    query = {k: v[0] for k, v in parse_qs(parts.query).items()}
    for key, value in fields.items():
        if value is None:
            query.pop(key, None)
        else:
            query[key] = value
    return f"{parts.scheme}://{parts.netloc}{parts.path}?" + "&".join(f"{k}={v}" for k, v in query.items())


def sign_in(win, oauth):
    """The whole flow, as a person does it; returns the parsed URL."""
    start(win)
    parsed = to_waiting(win)
    location = browser(parsed)
    parsed["issued"] = parse_qs(urlsplit(location).query).get("client_id", [None])[0]
    try:
        get(location)
    except OSError:
        pass
    if not kit.wait_for(lambda: dialog(win) == {}, 5):
        raise ak.Fail(f"the dialog stayed after the callback: {dialog(win)}")
    manage(win)
    return parsed


def manage(win):
    """Opens the OpenAI card (Manage) when it is closed: its rows and buttons are drawn only while it is open."""
    if not (ak.cards(win).get("openai") or {}).get("open") and ak.button(win, "openai", "Manage"):
        ak.press(win, "openai", "Manage")


def signed_state(win):
    return (ak.cards(win).get("openai") or {})


def chatgpt_items(keyring):
    return [i for i in ak.keyring_items(keyring) if (i["url"] or "").startswith("boltty-ai:chatgpt@") and i["username"] == "chatgpt"]


def record_of(keyring):
    items = chatgpt_items(keyring)
    if len(items) != 1:
        return None
    text = keyring.lookup(url=items[0]["url"], username="chatgpt")
    try:
        return json.loads(text)
    except (TypeError, ValueError):
        return None


def token_requests(oauth):
    return [r for r in oauth.requests() if r["path"].startswith("/oauth/token")]


def listeners(win):
    return {entry for entry in ak.listeners(ak.window_pids(win)) if entry[0] in ("127.0.0.1", "0.0.0.0", "::", "*", "::1")}


def s256(verifier):
    return urlsafe_b64encode(hashlib.sha256(verifier.encode()).digest()).rstrip(b"=").decode()


def dialog_controls(win):
    return [c.get("label") for c in aset.controls(win) if c.get("group") == "account-dialog"]


# ---------------------------------------------------------------- AO1 to AO5


@G.check("AO1", "consent")
def ao1(g, app, fault, keep):
    work = ak.scratch("boltty-ao1-")
    wrong = []
    try:
        with kit.PrivateKeyring() as keyring, ak.oauth(work / "o") as oauth, window(app, oauth, keyring, fault, keep) as win:
            before = listeners(win)
            start(win)
            found = dialog(win)
            if found.get("title") != CONSENT_TITLE:
                wrong.append(f"title {found.get('title')!r}")
            if found.get("lines") != CONSENT_LINES:
                wrong.append(f"lines {found.get('lines')}")
            if found.get("images"):
                wrong.append("the dialog holds an image")
            if found.get("focus") != "Cancel":
                wrong.append(f"focus on {found.get('focus')!r}")
            if oauth.requests() or listeners(win) != before:
                wrong.append(f"the fake saw {len(oauth.requests())} requests, new listeners {sorted(listeners(win) - before)}")
            config = ak.config_text(win)
            for how in ("Escape", "Cancel"):
                if how == "Escape":
                    win.key("Escape")
                    time.sleep(0.4)
                else:
                    dlg_press(win, "Cancel")
                if dialog(win):
                    wrong.append(f"{how} did not close the dialog")
                if chatgpt_items(keyring) or ak.config_text(win) != config or oauth.requests() or listeners(win) != before:
                    wrong.append(f"{how} changed something")
                if how == "Escape":
                    ak.press(win, "openai", BUTTON)
                    wait_dialog(win, "consent")
        g.say("AO1", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


@G.check("AO2", "waiting")
def ao2(g, app, fault, keep):
    work = ak.scratch("boltty-ao2-")
    wrong = []
    try:
        with kit.PrivateKeyring() as keyring, ak.oauth(work / "o") as oauth:
            with window(app, oauth, keyring, fault, keep) as win:
                before = listeners(win)
                start(win)
                first = to_waiting(win)
                found = dialog(win)
                if found.get("title") != "Finish signing in in your browser" or found.get("focus") != "Cancel":
                    wrong.append(f"dialog {found.get('title')!r}, focus {found.get('focus')!r}")
                new = listeners(win) - before
                port = port_of(first)
                if new != {("127.0.0.1", port)}:
                    wrong.append(f"new listeners {sorted(new)}, want only 127.0.0.1:{port}")
                if first["redirect"] != f"http://127.0.0.1:{port}/auth/callback":
                    wrong.append(f"redirect_uri {first['redirect']!r}")
                q = first["q"]
                if first["parts"].netloc != f"127.0.0.1:{oauth.port}" or first["parts"].path != "/authorize":
                    wrong.append(f"URL host and path {first['parts'].netloc}{first['parts'].path}")
                want = {
                    "response_type": "code",
                    "code_challenge_method": "S256",
                    "scope": SCOPE,
                    "client_id": "dynamic_agent_client",
                    "resource": RESOURCE,
                    "agent_name_hint": "Boltty",
                }
                for key, value in want.items():
                    if q.get(key) != value:
                        wrong.append(f"{key} is {q.get(key)!r}, want {value!r}")
                if len(q.get("state", "")) < 16 or len(q.get("nonce", "")) < 16:
                    wrong.append(f"state {q.get('state')!r} or nonce {q.get('nonce')!r} too short")
                if not re.fullmatch(r"[A-Za-z0-9_\-]{43,128}", q.get("code_challenge", "")):
                    wrong.append(f"code_challenge {q.get('code_challenge')!r}")
                host_id = q.get("ext_agent_host_id")
                if not host_id:
                    wrong.append("no ext_agent_host_id in the first sign-in URL")
                dlg_press(win, "Cancel")
                ak.press(win, "openai", BUTTON)
                wait_dialog(win, "consent")
                second = to_waiting(win)
                for key in ("state", "nonce", "code_challenge"):
                    if second["q"].get(key) == q.get(key):
                        wrong.append(f"a second sign-in reused the {key}")
                if second["q"].get("ext_agent_host_id") != host_id or second["q"].get("client_id") != "dynamic_agent_client":
                    wrong.append("after a cancelled first attempt the second is not a registration with the same host id")
                for request in oauth.requests():
                    if "client_secret" in json.dumps(request.get("body")) or "client_secret" in request["path"]:
                        wrong.append("a client secret was sent")
                if "client_secret" in first["url"]:
                    wrong.append("a client secret is in the URL")
            with kit.PrivateKeyring() as keyring_two, window(app, oauth, keyring_two, fault, keep) as other:
                start(other)
                to_waiting(other)
                other_id = signin_url(other)["q"].get("ext_agent_host_id")
                if not other_id or other_id == host_id:
                    wrong.append(f"ext_agent_host_id across two installs: {host_id!r} and {other_id!r}")
        g.say("AO2", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


@G.check("AO3", "cancel")
def ao3(g, app, fault, keep):
    work = ak.scratch("boltty-ao3-")
    wrong = []
    try:
        with kit.PrivateKeyring() as keyring, ak.oauth(work / "o") as oauth, window(app, oauth, keyring, fault, keep) as win:
            ak.open_accounts(win)
            for how in ("Cancel", "Escape"):
                ak.press(win, "openai", BUTTON)
                if not wait_dialog(win, "consent"):
                    raise ak.Fail(f"no consent dialog after {BUTTON} (dialog {dialog(win)})")
                parsed = to_waiting(win)
                port = port_of(parsed)
                if how == "Cancel":
                    dlg_press(win, "Cancel", 0.2)
                else:
                    win.key("Escape")
                if not kit.wait_for(lambda port=port: refused(port), 2):
                    wrong.append(f"{how}: the listener on {port} is still open after 2 s")
                if token_requests(oauth):
                    wrong.append(f"{how}: a token request was made")
                if chatgpt_items(keyring):
                    wrong.append(f"{how}: a sign-in item exists")
                state = ak.card_state(win, "openai")
                if state != "Not set up":
                    wrong.append(f"{how}: card says {state!r}")
        g.say("AO3", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


@G.check("AO4", "bad-callbacks")
def ao4(g, app, fault, keep):
    print("note: AO4 skips the callback from a non-loopback source address; it cannot be sent from this machine", flush=True)
    work = ak.scratch("boltty-ao4-")
    wrong = []
    try:
        with kit.PrivateKeyring() as keyring, ak.oauth(work / "o") as oauth, window(app, oauth, keyring, fault, keep) as win:
            start(win)
            parsed = to_waiting(win)
            good = browser(parsed)
            for label, url in (
                ("wrong state", changed(good, state="not-the-state-0123456789")),
                ("no code", changed(good, code=None)),
                ("no state", changed(good, state=None)),
            ):
                try:
                    get(url)
                except OSError as error:
                    wrong.append(f"{label}: the listener closed or failed ({error})")
                    break
                time.sleep(0.4)
                if token_requests(oauth) or chatgpt_items(keyring) or dialog(win).get("which") != "waiting":
                    wrong.append(f"{label}: token requests {len(token_requests(oauth))}, items {len(chatgpt_items(keyring))}, dialog {dialog(win).get('which')!r}")
            try:
                get(changed(good, code=None, error="access_denied"))
            except OSError as error:
                wrong.append(f"access_denied: the listener is gone after the bad callbacks ({error})")
                g.say("AO4", False, "; ".join(wrong))
                return
            failed = wait_dialog(win, "failed")
            if not failed or failed.get("title") != "ChatGPT sign-in did not finish" or DENIED not in (failed.get("text") or ""):
                wrong.append(f"access_denied: dialog {dialog(win)}")
            if sorted(label for label in dialog_controls(win) if label) != ["Close", "Try again"]:
                wrong.append(f"failed dialog buttons {dialog_controls(win)}")
            if token_requests(oauth) or chatgpt_items(keyring):
                wrong.append("access_denied sent a token request or stored something")
            dlg_press(win, "Try again", 0.3)
            if not wait_dialog(win, "waiting"):
                raise ak.Fail("Try again did not return to waiting")
            second = signin_url(win)
            good = browser(second)
            get(good)
            if not kit.wait_for(lambda: dialog(win) == {}, 5):
                wrong.append("the second sign-in did not finish")
            record, count = record_of(keyring), len(token_requests(oauth))
            try:
                get(good, 1)
            except OSError:
                pass
            time.sleep(0.5)
            if len(token_requests(oauth)) != count or record_of(keyring) != record or not refused(port_of(second)):
                wrong.append("a second callback after success was not ignored or the listener stayed open")
        g.say("AO4", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


@G.check("AO5", "success")
def ao5(g, app, fault, keep):
    work = ak.scratch("boltty-ao5-")
    wrong = []
    try:
        with kit.PrivateKeyring() as keyring, ak.oauth(work / "o") as oauth, window(app, oauth, keyring, fault, keep) as win:
            parsed = sign_in(win, oauth)
            grants = [r for r in token_requests(oauth) if (r["body"] or {}).get("grant_type") == "authorization_code"]
            if len(grants) != 1:
                wrong.append(f"{len(grants)} code exchanges, want 1")
            else:
                body = grants[0]["body"]
                if body.get("redirect_uri") != parsed["redirect"]:
                    wrong.append(f"token redirect_uri {body.get('redirect_uri')!r}")
                if s256(body.get("code_verifier") or "") != parsed["q"].get("code_challenge"):
                    wrong.append("the code_verifier does not hash to the challenge")
                if "client_secret" in body:
                    wrong.append("a client secret was sent")
                if not (parsed.get("issued") or "").startswith("oaiapp_") or body.get("client_id") != parsed.get("issued"):
                    wrong.append(f"token client_id {body.get('client_id')!r}, want the issued {parsed.get('issued')!r}")
                if body.get("resource") != RESOURCE:
                    wrong.append(f"token resource {body.get('resource')!r}")
                if grants[0]["outcome"] != "granted":
                    wrong.append(f"the fake judged the exchange {grants[0]['outcome']!r}")
            card = signed_state(win)
            if card.get("state") != f"Signed in · {EMAIL}" or card.get("dot") != "green":
                wrong.append(f"card {card.get('state')!r}, dot {card.get('dot')!r}")
            record = record_of(keyring)
            need = ["client_id", "issuer", "subject", "email", "access_token", "refresh_token", "id_token", "scope", "expires_at"]
            if record is None or any(k not in record for k in need):
                wrong.append(f"sign-in record {sorted(record) if record else None}, want {need}")
            if len(ak.keyring_items(keyring)) != 1:
                wrong.append(f"{len(ak.keyring_items(keyring))} keyring items, want 1")
            host_id = parsed["q"].get("ext_agent_host_id")
            files = [p for p in Path(win.ai_work).rglob("*") if p.is_file() and host_id and host_id.encode() in p.read_bytes()]
            if not files:
                wrong.append("the install's ext_agent_host_id is in no state file")
            if record and host_id and host_id in json.dumps(record):
                wrong.append("the ext_agent_host_id is in the keyring record")
            if not refused(port_of(parsed)):
                wrong.append("the listener is still open")
        g.say("AO5", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


# ---------------------------------------------------------------- AO6 to AO10


def tokens_of(keyring):
    record = record_of(keyring) or {}
    return [record.get(k) for k in ("access_token", "refresh_token", "id_token") if record.get(k)]


def tab_of(win):
    return win.owner.call(1, "list_tabs")["tabs"][0]["tab_id"]


@G.check("AO6", "never-leaks")
def ao6(g, app, fault, keep):
    work = ak.scratch("boltty-ao6-")
    wrong = []
    try:
        with kit.PrivateKeyring() as keyring, ak.oauth(work / "o") as oauth:
            with window(app, oauth, keyring, fault, keep, models=[chatgpt_model(oauth.base)], default=PLAN_A) as win:
                sign_in(win, oauth)
                tokens = tokens_of(keyring)
                if len(tokens) != 3:
                    raise ak.Fail("no sign-in record to look for")
                tab = tab_of(win)
                api.ask(win.owner, tab, "hello", model=PLAN_A)
                win.owner.call(4, "ai_key_status", model=PLAN_A)
                surfaces = ak.record_text(win) + ak.config_text(win) + "".join(getattr(win.owner, "replies", []))
                for token in tokens:
                    if ak.leaks(surfaces, token):
                        wrong.append(f"{token[:12]}... is on the record, in config.xml or in a socket reply")
                    found = ak.scan(win.ai_work, [token], skip=("model.log",))
                    if found:
                        wrong.append(f"files: {found}")
            with api.Server(keyring=keyring) as server:
                agent = server.agent()
                for op, args in (
                    ("ai_models_set", {"ai_models": [chatgpt_model(oauth.base)], "ai_default": PLAN_A, "ai_ask_model": None, "ai_panel_model": None}),
                    ("ai_test", {"model": PLAN_A}),
                    ("ai_key_status", {"model": PLAN_A}),
                    ("ai_ask", {"tab_id": "t0", "feature": "ask", "text": "hi", "attach": None, "branch": "main", "model": PLAN_A}),
                    ("ai_conversation", {"tab_id": "t0"}),
                ):
                    reply = agent.ask(4, op, **args)
                    if reply.get("ok") is not False:
                        wrong.append(f"agent {op} was not refused: {reply}")
                owner = server.owner()
                tab = owner.call(1, "open_tab", rows=24, cols=80, allow_agent=True)["tab_id"]
                command = owner.call(1, "run", tab_id=tab, argv=["/bin/sh", "-c", f"printf 'v: %s\\n' {tokens[0]}"], cwd=str(server.home))["command_id"]
                agent2 = server.agent()
                agent2.call(1, "wait", tab_id=tab, command_id=command, timeout_ms=5000)
                read = json.dumps(agent2.call(1, "get_output", tab_id=tab, command_id=command, offset=0, limit=4096, encoding="utf8"))
                if ak.leaks(read, tokens[0]):
                    wrong.append("an agent reading a pane that printed the access token got it")
                if ak.leaks("".join(agent.replies + agent2.replies), tokens[1]):
                    wrong.append("an agent reply holds the refresh token")
        g.say("AO6", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


@G.check("AO13", "only-in-the-record")
def ao13(g, app, fault, keep):
    """The keyring record is the only place the access, refresh and id tokens live: after a sign-in, an ask, a refresh
    that rotates them and a sign-out, no 8 consecutive characters of any token that ever existed (the first set and
    the rotated one) are in the window's folders (state, config, logs, runtime), the control record or a socket reply;
    while signed in the record holds all three."""
    work = ak.scratch("boltty-ao13-")
    wrong = []
    try:
        with kit.PrivateKeyring() as keyring, ak.oauth(work / "o") as oauth, window(app, oauth, keyring, fault, keep, models=[chatgpt_model(oauth.base)], default=PLAN_A) as win:
            sign_in(win, oauth)
            first = tokens_of(keyring)
            if len(first) != 3:
                raise ak.Fail("the keyring record does not hold the three tokens")
            tab = tab_of(win)
            api.ask(win.owner, tab, "hello", model=PLAN_A)
            oauth.scenario("expire")
            api.ask(win.owner, tab, "again", model=PLAN_A)
            second = tokens_of(keyring)
            if second == first:
                wrong.append("no refresh happened, so the rotated tokens were not tested")
            everything = first + second
            surfaces = ak.record_text(win) + ak.config_text(win) + "".join(getattr(win.owner, "replies", []))
            for token in everything:
                if ak.leaks(surfaces, token):
                    wrong.append(f"{token[:12]}... is on the record, in config.xml or in a socket reply")
            found = ak.scan(win.ai_work, everything, skip=("model.log",))
            if found:
                wrong.append(f"files while signed in: {found}")
            ak.press(win, "openai", "Sign out")
            ak.press(win, "openai", "Sign out", 0.8)
            found = ak.scan(win.ai_work, everything, skip=("model.log",))
            if found or chatgpt_items(keyring):
                wrong.append(f"after sign-out: files {found}, items {len(chatgpt_items(keyring))}")
        g.say("AO13", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


@G.check("AO7", "the-card")
def ao7(g, app, fault, keep):
    work = ak.scratch("boltty-ao7-")
    wrong = []
    try:
        with kit.PrivateKeyring() as keyring, ak.oauth(work / "o") as oauth, window(app, oauth, keyring, fault, keep) as win:
            sign_in(win, oauth)
            row = (ak.lines(win, "chatgpt-row") or [{}])[0]
            if row.get("title") != "Signed in with ChatGPT":
                wrong.append(f"title {row.get('title')!r}")
            if row.get("text") != f"{EMAIL}. Plan usage for Ask and the help panel only.":
                wrong.append(f"text {row.get('text')!r}")
            note = row.get("note") or ""
            if "Responses API" not in note or "Most tokens asked for" not in note or "temperature" not in note:
                wrong.append(f"note {note!r}")
            rows = [r for r in ak.lines(win, "provider-model-row") if r.get("provider") == "openai"]
            if [r.get("model") for r in rows] != [PLAN_A, "signin/openai/plan-model-b"] or any(r.get("way") != "signin" for r in rows):
                wrong.append(f"model rows {[(r.get('model'), r.get('way')) for r in rows]}")
        g.say("AO7", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


@G.check("AO8", "requests")
def ao8(g, app, fault, keep):
    work = ak.scratch("boltty-ao8-")
    wrong = []
    try:
        with kit.PrivateKeyring() as keyring, ak.oauth(work / "o") as oauth, ak.provider(work / "p") as other, window(app, oauth, keyring, fault, keep, models=[chatgpt_model(oauth.base)], default=PLAN_A, settings={"ai_max_tokens": 1000}) as win:
            sign_in(win, oauth)
            api.ask(win.owner, tab_of(win), "list the files", model=PLAN_A)
            posts = [r for r in oauth.requests() if r["method"] == "POST" and r["path"] == "/v1/responses" and r["outcome"] == "answered"]
            if len(posts) != 1:
                raise ak.Fail(f"{len(posts)} answered requests on /v1/responses, want 1")
            body = posts[0]["body"] if isinstance(posts[0]["body"], dict) else {}
            if body.get("store") is not False or body.get("stream") is not True:
                wrong.append(f"store {body.get('store')!r}, stream {body.get('stream')!r}")
            for key in ("max_output_tokens", "max_tokens", "temperature", "top_p"):
                if key in body:
                    wrong.append(f"the body holds {key}")
            items = body.get("input") if isinstance(body.get("input"), list) else []
            if any(isinstance(i, dict) and i.get("role") == "system" for i in items) or not body.get("instructions"):
                wrong.append("a system item in input, or no instructions")
            token = (tokens_of(keyring) or [""])[0]
            if posts[0]["headers"].get("Authorization") != f"Bearer {token}":
                wrong.append("the bearer is not the access token")
            if any(token and token in json.dumps(r) for r in other.requests()):
                wrong.append("the access token reached another host")
        g.say("AO8", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


@G.check("AO9", "refresh-and-end")
def ao9(g, app, fault, keep):
    work = ak.scratch("boltty-ao9-")
    wrong = []
    try:
        with kit.PrivateKeyring() as keyring, ak.oauth(work / "o") as oauth, window(app, oauth, keyring, fault, keep, models=[chatgpt_model(oauth.base)], default=PLAN_A) as win:
            sign_in(win, oauth)
            old = (record_of(keyring) or {}).get("refresh_token")
            first = tab_of(win)
            second = win.owner.call(1, "open_tab", rows=24, cols=80, allow_agent=False)["tab_id"]
            oauth.scenario("expire")
            for tab in (first, second):
                win.owner.call(4, "ai_ask", tab_id=tab, feature="ask", text="hello", attach=None, branch="main", model=PLAN_A)
            ended = kit.wait_for(
                lambda: all(
                    (api.conversation(win.owner, t)[-1:] or [{}])[0].get("role") == "assistant"
                    and (api.conversation(win.owner, t)[-1:] or [{}])[0].get("state") != "streaming"
                    for t in (first, second)
                ),
                20,
            )
            states = [(api.conversation(win.owner, t)[-1:] or [{}])[0].get("state") for t in (first, second)]
            refreshes = [r for r in token_requests(oauth) if (r["body"] or {}).get("grant_type") == "refresh_token"]
            if not ended or states != ["done", "done"]:
                wrong.append(f"the two asks ended {states}")
            if len(refreshes) != 1 or sum(1 for r in refreshes if (r["body"] or {}).get("refresh_token") == old) != 1:
                wrong.append(f"{len(refreshes)} refresh requests for the two asks, want 1 presenting the old token")
            if (record_of(keyring) or {}).get("refresh_token") in (None, old):
                wrong.append("the keyring does not hold the new refresh token")
            if any(r["outcome"] == "reuse" for r in oauth.requests()):
                wrong.append("an old refresh token was presented again")
            oauth.scenario("expire refuse-refresh")
            _, answer = api.ask(win.owner, first, "again", model=PLAN_A)
            if answer.get("state") != "failed" or not all(w in (answer.get("error") or "") for w in ("no longer accepts this sign-in", "choose another model")):
                wrong.append(f"the ask after a refused refresh: state {answer.get('state')!r}, error {answer.get('error')!r}")
            kit.wait_for(lambda: ak.card_state(win, "openai") == "Sign-in ended", 3)
            manage(win)
            card = signed_state(win)
            row = (ak.lines(win, "chatgpt-row") or [{}])[0]
            labels = [c.get("label") for c in aset.controls(win) if c.get("group") == "provider:openai"]
            if card.get("state") != "Sign-in ended" or card.get("dot") != "yellow" or row.get("text") != ENDED:
                wrong.append(f"ended card {card.get('state')!r}, dot {card.get('dot')!r}, text {row.get('text')!r}")
            if "Sign in again" not in labels or "Sign out" not in labels:
                wrong.append(f"ended card buttons {labels}")
        g.say("AO9", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


@G.check("AO10", "sign-out")
def ao10(g, app, fault, keep):
    work = ak.scratch("boltty-ao10-")
    wrong = []
    try:
        with kit.PrivateKeyring() as keyring, ak.oauth(work / "o") as oauth:
            entry = chatgpt_model(oauth.base)
            with window(app, oauth, keyring, fault, keep, models=[entry], default=PLAN_A, ask=PLAN_A, panel=PLAN_A) as win:
                sign_in(win, oauth)
                config, items, seen = ak.config_text(win), chatgpt_items(keyring), len(oauth.requests())
                ak.press(win, "openai", "Sign out")
                question = (ak.lines(win, "provider-confirm") or [{}])[0]
                if SIGN_OUT not in (question.get("text") or "") or question.get("focus") != "Keep it":
                    wrong.append(f"question {question.get('text')!r}, focus {question.get('focus')!r}")
                win.key("Escape")
                time.sleep(0.4)
                if chatgpt_items(keyring) != items or ak.config_text(win) != config:
                    wrong.append("Esc changed the keyring or config.xml")
                ak.press(win, "openai", "Sign out")
                ak.press(win, "openai", "Sign out", 0.8)  # the question's own Sign out button
                if chatgpt_items(keyring):
                    wrong.append("the sign-in record is still in the keyring")
                if ak.card_state(win, "openai") != "Not set up":
                    wrong.append(f"card says {ak.card_state(win, 'openai')!r}")
                root = ET.fromstring(ak.config_text(win))
                if [e.findtext("name") for e in root.iter("ai_model")]:
                    wrong.append("the ChatGPT models are still in the lists")
                for tag in ("ai_default", "ai_ask_model", "ai_panel_model"):
                    if root.findtext(tag) == PLAN_A:
                        wrong.append(f"{tag} still names a ChatGPT model")
                if any(r.get("provider") == "openai" for r in ak.lines(win, "provider-model-row")):
                    wrong.append("model rows of the ChatGPT plan remain")
                if len(oauth.requests()) != seen:
                    wrong.append(f"signing out called the fake {len(oauth.requests()) - seen} times")
        g.say("AO10", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


@G.check("AO14", "second-sign-in")
def ao14(g, app, fault, keep):
    """A later sign-in reuses the client the first one registered: the issued id, an id_token_hint or login_hint, and no
    agent_name_hint; the fake sees one registration."""
    work = ak.scratch("boltty-ao14-")
    wrong = []
    try:
        with kit.PrivateKeyring() as keyring, ak.oauth(work / "o") as oauth, window(app, oauth, keyring, fault, keep) as win:
            first = sign_in(win, oauth)
            ak.press(win, "openai", "Sign out")
            ak.press(win, "openai", "Sign out", 0.8)
            start(win)
            second = to_waiting(win)
            q = second["q"]
            if q.get("client_id") != first.get("issued"):
                wrong.append(f"second client_id {q.get('client_id')!r}, want the issued {first.get('issued')!r}")
            if "agent_name_hint" in q:
                wrong.append("the second sign-in sends agent_name_hint")
            if not (q.get("id_token_hint") or q.get("login_hint")):
                wrong.append("the second sign-in sends neither id_token_hint nor login_hint")
            get(browser(second))
            if not kit.wait_for(lambda: dialog(win) == {}, 5):
                wrong.append(f"the second sign-in did not finish: {dialog(win)}")
            registered = [r for r in oauth.requests() if r["path"].startswith("/authorize") and r["outcome"] == "registered"]
            if len(registered) != 1:
                wrong.append(f"{len(registered)} registrations, want 1")
        g.say("AO14", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


@G.check("AO15", "id-token-checked")
def ao15(g, app, fault, keep):
    """The ID token is verified (RS256 against the JWKS, issuer, audience, expiry, nonce): each bad one ends the sign-in
    with the failed dialog, nothing stored, the card still Not set up."""
    work = ak.scratch("boltty-ao15-")
    wrong = []
    try:
        for scenario in ("bad-signature", "bad-nonce", "bad-aud", "bad-iss", "expired-id"):
            with kit.PrivateKeyring() as keyring, ak.oauth(work / scenario) as oauth, window(app, oauth, keyring, fault, keep) as win:
                oauth.scenario(scenario)
                start(win)
                parsed = to_waiting(win)
                get(browser(parsed))
                failed = wait_dialog(win, "failed", 6)
                if not failed or failed.get("title") != "ChatGPT sign-in did not finish":
                    wrong.append(f"{scenario}: dialog {dialog(win)}")
                if chatgpt_items(keyring):
                    wrong.append(f"{scenario}: a sign-in record was stored")
                if ak.card_state(win, "openai") != "Not set up":
                    wrong.append(f"{scenario}: card says {ak.card_state(win, 'openai')!r}")
        g.say("AO15", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


# ---------------------------------------------------------------- AO11, AO12


@G.check("AO11", "no-keyring-no-sign-in")
def ao11(g, app, fault, keep):
    work = ak.scratch("boltty-ao11-")
    wrong = []
    try:
        with kit.PrivateKeyring(secrets=False) as keyring, ak.oauth(work / "o") as oauth, window(app, oauth, keyring, fault, keep) as win:
            before = listeners(win)
            ak.open_accounts(win)
            button = aset.find(win, "provider:openai", BUTTON)
            card = ak.cards(win).get("openai") or {}
            if button is not None and button.get("enabled", True):
                wrong.append("Continue with ChatGPT is enabled without a keyring")
            if button is None and card.get("state") != "Needs the system keyring":
                wrong.append(f"no button, and the card says {card.get('state')!r}")
            if button is not None:
                win.click_box(button["box"])
                time.sleep(0.6)
            if dialog(win) or listeners(win) != before or oauth.requests():
                wrong.append(f"pressing started something: dialog {dialog(win)}, new listeners {sorted(listeners(win) - before)}, {len(oauth.requests())} requests")
        g.say("AO11", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


@G.check("AO12", "remote")
def ao12(g, app, fault, keep):
    """No sign-in in a remote window: no listener, no Continue with ChatGPT, no dialog or sign-in URL, and none of this
    computer's tokens or key on the host or in what the window sent over the lanes (this computer holds a ChatGPT
    sign-in and a key; the windows run on its keyring's bus). `harness-plant-token` is the gate's own fault: it writes the
    refresh token into the host's home, which the scan must see."""
    wrong = []
    with kit.PrivateKeyring() as keyring:
        wanted = ak.protect(keyring)
        suite, remote = ak.remote_accounts(app, fault, keep, keyring)
        import gate_remote_window as rw

        try:
            pids = sorted({p for p in ak.process_family(remote.pid)})
            if ak.listeners(pids):
                wrong.append(f"the remote window listens on {sorted(ak.listeners(pids))}")
            control = rw.control(remote, BUTTON, "settings")
            if control and control.get("enabled", True):
                rw.click(remote, control)
                time.sleep(0.8)
            latest = rw.landmark_lines(remote)
            if any(name in ("account-dialog", "signin-url") and line.get("box", [0, 0, 1, 1])[2] > 0 for (name, _), line in latest.items()):
                wrong.append("the remote window shows a sign-in dialog or URL")
            if control and control.get("enabled", True):
                wrong.append("the remote window offers Continue with ChatGPT")
            if ak.listeners(sorted({p for p in ak.process_family(remote.pid)})):
                wrong.append("a listener is open after the page was used")
            if fault == "harness-plant-token":
                (Path(suite.host.home) / ".local" / "share").mkdir(parents=True, exist_ok=True)
                (Path(suite.host.home) / ".local" / "share" / "planted.txt").write_text(wanted[2], encoding="utf-8")
            copies, _ = ak.host_copies(suite, wanted)
            found = [p.name for p in Path(suite.host.home).rglob("*") if p.is_file() and b"boltty-ai:chatgpt" in p.read_bytes()]
            if copies or found:
                wrong.append(f"the host holds a sign-in or key: {copies + found}")
        finally:
            suite.close()
    g.say("AO12", not wrong, "; ".join(wrong))


if __name__ == "__main__":
    sys.exit(G.main(sys.argv[1:]))
