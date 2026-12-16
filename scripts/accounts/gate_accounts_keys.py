#!/usr/bin/python3
"""Gate for Accounts & models, part two: keys, requests and logs (designs/gates-accounts.md section 4, checks AK1 to AK15).

Runs a real window with the page's test seams, or a private session server, against the fake provider
(fake_provider.py) and a private keyring, never the user's. Expected values were worked out before the build, from the
design and the approved mockup (mockups/accounts.html), and are fixed here:

  AK1  where it lives   KEY saved on Anthropic and KEY2 on xAI through the page: the keyring holds exactly two items,
                        url boltty-ai:<provider>@<address>, user name <provider>, holding the keys; Test and switching
                        three Anthropic models on adds no item; config.xml holds neither key. Fault key-per-model.
  AK2  never leaks      After Test, switching models on, an Ask per provider, closing and reopening Settings: 8
                        consecutive characters of KEY or KEY2 are in no file of the window's scratch folder (the fake's
                        own log apart), not in the control record, and in no reply of any socket operation of a private
                        server, owner or agent, nor its standard error. Faults key-in-config, key-in-record, key-in-log.
  AK3  errors           The fake answers 401 with a body that repeats the key: the card's alert is exactly the provider's
                        sentence, and neither the alert, the server's error for ai_test, the Ask's error, nor any file
                        holds the key. Fault error-quotes-provider-body.
  AK4  the masker       A pane prints KEY; an agent reading its output gets no 8 consecutive characters of it, while the
                        owner's own display keeps its text. Fault key-not-masked.
  AK5  right requests   OpenAI, xAI and Google: Authorization Bearer <key> only, address path kept (Google's
                        /v1beta/openai/models); Anthropic: x-api-key and anthropic-version, no Authorization,
                        /v1/models; the key in no URL and no body; one GET per Test and no completion. Faults key-in-query,
                        anthropic-no-version.
  AK6  opening sends    Four keys stored, four addresses on the fake: opening Settings, every card, other pages and
       nothing          closing it: 0 request lines (and no TCP connection beyond this computer, sampled with ss);
                        then Test on xAI: exactly one line, on the xAI path. Faults open-tests-keys, card-open-lists-models.
  AK7  bound to its     A key stored for one address, the card pointed at another: the card says "No key is stored for
       address          this endpoint: enter it again in Accounts & models", Set up is offered, and neither fake sees a
                        request. Fault key-any-endpoint.
  AK8  provider errors  401, 403, 500, refused, silent (Connect 2 and the default 5), untrusted certificate: the card's
                        alert and dot are exactly those of the design's section 8; none says "Settings > AI help". Fault
                        connect-seconds-hardcoded.
  AK9  key only over    A key with an http address that is not on this machine (192.0.2.1, localhost.evil.example): Test
       https            refuses within 2 s with "<Provider> sends its key only over https: change its endpoint to
                        https:// in Accounts & models" and nothing reaches the fake. Fault cloud-plain-http-allowed.
  AK10 no key in file   A config entry with key, api_key or token (any case) is refused with the design's text.
                        Fault config-accepts-key.
  AK11 older keys       A model with its own per-model item and no provider item: its row says own, nothing in the keyring
                        changes through a full visit, Test sends that key. Faults legacy-key-dropped, legacy-key-migrated.
  AK12 shared key       Two models of one provider both send the provider's key; with the item removed behind the page's
                        back both fail with the "No key is stored" text. Fault second-model-no-key.
  AK13 remove           The question says the provider's models go too; Keep it, Esc and Enter change nothing; Remove key
                        deletes the item and that provider's entries and choices, nothing else. Faults keep-removes-models,
                        remove-keeps-entries, remove-clears-other-provider.
  AK14 AI off           With post_ai: every ai_* operation is refused, the fake sees nothing, and the Secret Service is
                        not called. Fault postai-reads-keyring.
  AK15 no model         An Ask (and the help panel's) with no model set up is refused, error not_found, with exactly "No model is
                        set up for AI help: add one in Accounts & models". Fault no-model-old-page.

Usage: gate_accounts_keys.py [--app PATH] [--fault NAME] [--only AKn] [--keep]
"""

import json
import os.path
import re
import shutil
import subprocess
import sys
import time
import xml.etree.ElementTree as ET

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))  # importable from any folder, as gate-final loads it
import accounts_kit as ak
import gate_ai_config as cfg
import gate_ai_help_api as api

kit = ak.kit
aset = ak.aset
# Every planted fault and the checks it must fail (gate-final's prove reads this map and runs each with --only).
FAULTS = {
    "key-per-model": ["AK1"],
    "key-in-config": ["AK2"],
    "key-in-record": ["AK2"],
    "key-in-log": ["AK2"],
    "error-quotes-provider-body": ["AK3"],
    "key-not-masked": ["AK4"],
    "key-in-query": ["AK5"],
    "anthropic-no-version": ["AK5"],
    "open-tests-keys": ["AK6"],
    "card-open-lists-models": ["AK6"],
    "key-any-endpoint": ["AK7"],
    "connect-seconds-hardcoded": ["AK8"],
    "cloud-plain-http-allowed": ["AK9"],
    "config-accepts-key": ["AK10"],
    "legacy-key-dropped": ["AK11"],
    "legacy-key-migrated": ["AK11"],
    "second-model-no-key": ["AK12"],
    "keep-removes-models": ["AK13"],
    "remove-keeps-entries": ["AK13"],
    "remove-clears-other-provider": ["AK13"],
    "postai-reads-keyring": ["AK14"],
    "no-model-old-page": ["AK15"],
}
G = ak.Gate("keys", FAULTS)
NO_KEY = "No key is stored for this endpoint: enter it again in Accounts & models"
POST_AI = api.POST_AI
KEY_IN_CONFIG = "ai_models entries never hold a key; enter it in Accounts & models, which keeps it in the system keyring"


def entry(name, provider_id, url, model=None):
    spec = ak.PROVIDERS[provider_id]
    return kit.model_entry(name, "cloud", spec["protocol"], url, model or name, provider=provider_id)


def tree_leaks(folder, secrets):
    return ak.scan(folder, secrets, skip=("provider.log", "model.log", "keyrings", "/run/"))


def provider_urls(fake):
    """One fake, five paths: each card gets its own prefix so the log says which card asked."""
    return {
        "anthropic": fake.base,
        "openai": fake.base + "/openai/v1",
        "xai": fake.base + "/xai/v1",
        "google": fake.base + "/google/v1beta/openai/",
    }


def pre_store(keyring, urls, keys):
    for pid, key in keys.items():
        keyring.store(key, url=ak.item_url(pid, urls[pid]), username=pid)


def full(model_id, pid, auth="key"):
    """A model's full name, `auth/provider/model`, as the cards, the switches and the config name it."""
    return f"{auth}/{pid}/{model_id}"


def switch(win, pid, model):
    """Flips the switch of the provider's model `model` (its id), turned into view first: the row names it in full."""
    label = f"{full(model, pid)} in Boltty's model lists"
    control = kit.wait_for(lambda: ak.button(win, pid, label, "switch"), 3)
    if control is not None and not control.get("visible", True):
        control = ak.reveal(win, pid, label, "switch")
    if control is None:
        seen = [c.get("label") for c in aset.controls(win) if c.get("kind") == "switch"]
        raise ak.Fail(f"no switch for {full(model, pid)} on the {pid} card (switches {seen})")
    win.click_box(control["box"])
    time.sleep(0.3)


# ---------------------------------------------------------------- AK1


@G.check("AK1", "where-it-lives")
def ak1(g, app, fault, keep):
    work = ak.scratch("boltty-ak1-")
    try:
        with kit.PrivateKeyring() as keyring, ak.provider(work / "p") as fake:
            urls = {"anthropic": fake.base, "xai": fake.url}
            with ak.window(app, urls, keyring, fault, keep) as win:
                ak.open_accounts(win)
                ak.save_key(win, "anthropic", ak.KEY)
                ak.save_key(win, "xai", ak.KEY2)
                want = sorted(
                    [
                        {"url": ak.item_url("anthropic", fake.base), "username": "anthropic"},
                        {"url": ak.item_url("xai", fake.url), "username": "xai"},
                    ],
                    key=lambda i: i["url"],
                )
                first = ak.keyring_items(keyring)
                holds = (
                    keyring.lookup(url=want[0]["url"], username="anthropic") == ak.KEY
                    and keyring.lookup(url=want[1]["url"], username="xai") == ak.KEY2
                )
                ak.press(win, "anthropic", "Test", 1.0)
                for model in ak.FAKE_IDS:
                    switch(win, "anthropic", model)
                after = ak.keyring_items(keyring)
                config = ak.config_text(win)
                wrong = []
                if first != want:
                    wrong.append(f"items after two saves {first}, want {want}")
                if not holds:
                    wrong.append("an item does not hold its key")
                if after != want:
                    wrong.append(f"items after Test and three switches {after}")
                if ak.leaks(config, ak.KEY) or ak.leaks(config, ak.KEY2):
                    wrong.append("a key is in config.xml")
                g.say("AK1", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


# ---------------------------------------------------------------- AK2


@G.check("AK2", "never-leaks")
def ak2(g, app, fault, keep):
    work = ak.scratch("boltty-ak2-")
    wrong = []
    try:
        with kit.PrivateKeyring() as keyring, ak.provider(work / "p") as fake:
            urls = provider_urls(fake)
            with ak.window(app, urls, keyring, fault, keep) as win:
                ak.open_accounts(win)
                ak.save_key(win, "anthropic", ak.KEY)
                ak.save_key(win, "xai", ak.KEY2)
                for pid in ("anthropic", "xai"):
                    ak.press(win, pid, "Test", 1.0)
                    switch(win, pid, ak.FAKE_IDS[0])
                win.key("Escape")
                time.sleep(0.3)
                ak.open_accounts(win)
                record = ak.record_text(win)
                if ak.leaks(record, ak.KEY) or ak.leaks(record, ak.KEY2):
                    wrong.append("a key is in the control record")
                found = tree_leaks(win.ai_work, [ak.KEY, ak.KEY2])
                if found:
                    wrong.append(f"files: {found}")
        with kit.PrivateKeyring() as keyring, api.Server(keyring=keyring) as server, ak.provider(work / "q") as fake:
            urls = provider_urls(fake)
            pre_store(keyring, urls, {"anthropic": ak.KEY, "xai": ak.KEY2})
            owner, agent = server.owner(), server.agent()
            models = [entry("a1", "anthropic", urls["anthropic"]), entry("x1", "xai", urls["xai"])]
            owner.call(4, "ai_models_set", ai_models=models, ai_default="a1", ai_ask_model=None, ai_panel_model=None)
            tab = api.pane(owner, allow_agent=True)
            for name in ("a1", "x1"):
                api.ask(owner, tab, "hello", model=name)
                owner.call(4, "ai_test", model=name)
                owner.call(4, "ai_key_status", model=name)
            agent.ask(1, "list_tabs")
            owner.call(1, "list_tabs")
            replies = "".join(owner.replies + agent.replies)
            if ak.leaks(replies, ak.KEY) or ak.leaks(replies, ak.KEY2):
                wrong.append("a key is in a socket reply")
            if ak.leaks(server.stderr(), ak.KEY) or ak.leaks(server.stderr(), ak.KEY2):
                wrong.append("a key is in the server's standard error")
            found = tree_leaks(server.work, [ak.KEY, ak.KEY2])
            if found:
                wrong.append(f"server files: {found}")
        g.say("AK2", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


# ---------------------------------------------------------------- AK3


@G.check("AK3", "errors-never-quote-it")
def ak3(g, app, fault, keep):
    work = ak.scratch("boltty-ak3-")
    wrong = []
    try:
        with kit.PrivateKeyring() as keyring, ak.provider(work / "p") as fake:
            fake.scenario("http-401-echo")
            urls = {"anthropic": fake.base}
            sentence = "Anthropic did not accept this key (401). Check it, or make a new one in the Claude Console."
            with ak.window(app, urls, keyring, fault, keep) as win:
                ak.open_accounts(win)
                ak.save_key(win, "anthropic", ak.KEY)
                ak.press(win, "anthropic", "Test", 1.0)
                shown = ak.alert(win, "anthropic")
                if shown != sentence:
                    wrong.append(f"alert {shown!r}")
                if ak.leaks(ak.record_text(win), ak.KEY) or tree_leaks(win.ai_work, [ak.KEY]):
                    wrong.append("the key is on a surface of the window")
        with kit.PrivateKeyring() as keyring, api.Server(keyring=keyring) as server, ak.provider(work / "q") as fake:
            fake.scenario("http-401-echo")
            keyring.store(ak.KEY, url=ak.item_url("anthropic", fake.base), username="anthropic")
            owner = server.owner()
            owner.call(4, "ai_models_set", ai_models=[entry("a1", "anthropic", fake.base)], ai_default="a1", ai_ask_model=None, ai_panel_model=None)
            reply = owner.ask(4, "ai_test", model="a1")
            tab = api.pane(owner)
            try:
                _, answer = api.ask(owner, tab, "hello", model="a1")
            except ak.Fail as error:
                answer = {"error": str(error)}
            if ak.leaks(json.dumps(reply) + json.dumps(answer) + server.stderr(), ak.KEY):
                wrong.append("the key is in the server's error text")
        g.say("AK3", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


# ---------------------------------------------------------------- AK4


@G.check("AK4", "the-masker")
def ak4(g, app, fault, keep):
    work = ak.scratch("boltty-ak4-")
    try:
        with kit.PrivateKeyring() as keyring, api.Server(keyring=keyring) as server, ak.provider(work / "p") as fake:
            keyring.store(ak.KEY, url=ak.item_url("anthropic", fake.base), username="anthropic")
            owner, agent = server.owner(), server.agent()
            owner.call(4, "ai_models_set", ai_models=[entry("a1", "anthropic", fake.base)], ai_default="a1", ai_ask_model=None, ai_panel_model=None)
            tab = owner.call(1, "open_tab", rows=24, cols=80, allow_agent=True)["tab_id"]
            command = agent.call(1, "run", tab_id=tab, argv=["/bin/sh", "-c", f"printf 'value: %s\\n' {ak.KEY}"], cwd=str(server.home))["command_id"]
            agent.call(1, "wait", tab_id=tab, command_id=command, timeout_ms=5000)
            out = agent.call(1, "get_output", tab_id=tab, command_id=command, offset=0, limit=4096, encoding="utf8")
            text = json.dumps(out)
            mine = owner.call(1, "get_output", tab_id=tab, command_id=command, offset=0, limit=4096, encoding="utf8")
            wrong = []
            if ak.leaks(text, ak.KEY):
                wrong.append("the agent's read holds the key")
            if "value:" not in text:
                wrong.append("the agent's read lost the line itself")
            if not ak.leaks(json.dumps(mine), ak.KEY):
                wrong.append("the owner's raw archive should keep the text as printed (strict masking is for agents)")
            g.say("AK4", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


# ---------------------------------------------------------------- AK5


@G.check("AK5", "right-requests")
def ak5(g, app, fault, keep):
    work = ak.scratch("boltty-ak5-")
    wrong = []
    try:
        keys = {"anthropic": ak.KEY, "openai": ak.KEY2, "xai": ak.LEGACY_KEY, "google": ak.KEY[::-1]}
        with kit.PrivateKeyring() as keyring, api.Server(keyring=keyring) as server, ak.provider(work / "p", require_key=None) as fake:
            urls = provider_urls(fake)
            pre_store(keyring, urls, keys)
            owner = server.owner()
            models = [entry(f"m-{pid}", pid, urls[pid]) for pid in ak.ORDER[:4]]
            owner.call(4, "ai_models_set", ai_models=models, ai_default="m-anthropic", ai_ask_model=None, ai_panel_model=None)
            for pid in ak.ORDER[:4]:
                before = len(fake.requests())
                owner.call(4, "ai_test", model=f"m-{pid}")
                new = fake.requests()[before:]
                if len(new) != 1 or new[0]["method"] != "GET":
                    wrong.append(f"{pid}: {len(new)} requests, want one GET")
                    continue
                request = new[0]
                headers = {k.lower(): v for k, v in request["headers"].items()}
                if pid == "anthropic":
                    ok = headers.get("x-api-key") == keys[pid] and "anthropic-version" in headers and "authorization" not in headers
                    want_path = "/v1/models"
                else:
                    ok = headers.get("authorization") == f"Bearer {keys[pid]}" and "x-api-key" not in headers
                    want_path = urls[pid].replace(fake.base, "").rstrip("/") + "/models"
                if not ok:
                    wrong.append(f"{pid}: headers {sorted(headers)}")
                if request["path"].rstrip("/") != want_path:
                    wrong.append(f"{pid}: path {request['path']}, want {want_path}")
                if keys[pid] in request["path"] or keys[pid] in json.dumps(request.get("body")):
                    wrong.append(f"{pid}: the key is in the URL or the body")
            if [r for r in fake.requests() if r["method"] == "POST"]:
                wrong.append("a completion was sent by Test")
        g.say("AK5", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


# ---------------------------------------------------------------- AK6


@G.check("AK6", "opening-sends-nothing")
def ak6(g, app, fault, keep):
    work = ak.scratch("boltty-ak6-")
    wrong = []
    try:
        with kit.PrivateKeyring() as keyring, ak.provider(work / "p") as fake:
            urls = provider_urls(fake)
            pre_store(keyring, urls, {pid: ak.KEY + pid for pid in ak.ORDER[:4]})
            with ak.window(app, urls, keyring, fault, keep) as win:
                ak.open_accounts(win)
                for pid in ak.ORDER[:4]:
                    ak.press(win, pid, "Manage")
                    # The header's fold chevron closes the card (it was a "Hide" button before 2.4).
                    ak.press(win, pid, f"Fold {ak.EM[pid]}")
                aset_pages = ["Appearance", "AI help", "Accounts & models"]
                for page in aset_pages:
                    ak.aset.open_ai_page(win, page)
                time.sleep(1.0)
                opened = fake.requests()
                if opened:
                    wrong.append(f"{len(opened)} requests before any Test: {[r['path'] for r in opened]}")
                traced = ak.outside_connects(ak.window_pids(win), 3)
                if traced:
                    wrong.append(f"connections beyond this computer: {traced[:2]}")
                ak.press(win, "xai", "Manage")
                ak.press(win, "xai", "Test", 1.0)
                tested = fake.requests()
                if len(tested) != 1 or not tested[0]["path"].startswith("/xai/v1"):
                    wrong.append(f"Test on xAI sent {[r['path'] for r in tested]}, want one request on /xai/v1")
        g.say("AK6", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


# ---------------------------------------------------------------- AK7


@G.check("AK7", "bound-to-its-address")
def ak7(g, app, fault, keep):
    work = ak.scratch("boltty-ak7-")
    try:
        with kit.PrivateKeyring() as keyring, ak.provider(work / "one") as one, ak.provider(work / "two") as two:
            keyring.store(ak.KEY, url=ak.item_url("anthropic", one.base), username="anthropic")
            with ak.window(app, {"anthropic": two.base}, keyring, fault, keep) as win:
                ak.open_accounts(win)
                ak.press(win, "anthropic", "Set up")
                shown = ak.alert(win, "anthropic")
                offered = ak.button(win, "anthropic", "Save key") is not None
                sent = one.requests() + two.requests()
                wrong = []
                if shown != NO_KEY:
                    wrong.append(f"alert {shown!r}")
                if not offered:
                    wrong.append("no key field is offered")
                if sent:
                    wrong.append(f"{len(sent)} requests were sent")
                g.say("AK7", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


# ---------------------------------------------------------------- AK8


def provider_error(pid, status):
    spec = ak.PROVIDERS[pid]
    return f"{spec['name']} did not accept this key ({status}). Check it, or make a new one in {spec['where']}."


@G.check("AK8", "provider-errors")
def ak8(g, app, fault, keep):
    work = ak.scratch("boltty-ak8-")
    wrong = []
    try:
        cases = [
            ("http-401", "red", provider_error("anthropic", 401), None),
            ("http-403", "red", provider_error("anthropic", 403), None),
            ("http-500", "yellow", "The model server failed (500)", None),
            ("stall", "yellow", "Could not reach {host}: no answer in 2 seconds. Check the connection, then press Test.", {"ai_connect_timeout_s": 2}),
        ]
        with ak.provider(work / "p") as fake:
            for scenario, dot, text, settings in cases:
                fake.scenario(scenario)
                with kit.PrivateKeyring() as keyring, ak.window(app, {"anthropic": fake.base}, keyring, fault, keep, settings=settings) as win:
                    ak.open_accounts(win)
                    try:
                        ak.save_key(win, "anthropic", ak.KEY)
                        ak.press(win, "anthropic", "Test", 3.5 if scenario == "stall" else 1.0)
                    except ak.Fail as error:
                        wrong.append(f"{scenario}: {error}; alert {ak.alert(win, 'anthropic')!r}; items {len(ak.keyring_items(keyring))}")
                        continue
                    got = ak.alert(win, "anthropic")
                    want = text.format(host=f"127.0.0.1:{fake.port}")
                    if got != want:
                        wrong.append(f"{scenario}: alert {got!r}, want {want!r}")
                    if (ak.cards(win).get("anthropic") or {}).get("dot") != dot:
                        wrong.append(f"{scenario}: dot {(ak.cards(win).get('anthropic') or {}).get('dot')}")
                    if got and "Settings > AI help" in got:
                        wrong.append(f"{scenario}: names the old page")
        # Silent with the default limit: 5 seconds.
        with kit.PrivateKeyring() as keyring, ak.provider(work / "d") as fake:
            fake.scenario("stall")
            with ak.window(app, {"anthropic": fake.base}, keyring, fault, keep) as win:
                ak.open_accounts(win)
                ak.save_key(win, "anthropic", ak.KEY)
                ak.press(win, "anthropic", "Test", 6.5)
                want = f"Could not reach 127.0.0.1:{fake.port}: no answer in 5 seconds. Check the connection, then press Test."
                if ak.alert(win, "anthropic") != want:
                    wrong.append(f"default silent: alert {ak.alert(win, 'anthropic')!r}")
        # Refused: nothing listens.
        port = kit.free_port()
        with kit.PrivateKeyring() as keyring, ak.window(app, {"anthropic": f"http://127.0.0.1:{port}"}, keyring, fault, keep) as win:
            ak.open_accounts(win)
            ak.save_key(win, "anthropic", ak.KEY)
            ak.press(win, "anthropic", "Test", 1.0)
            want = f"Could not reach 127.0.0.1:{port}: nothing is listening there. Check the address, then press Test."
            if ak.alert(win, "anthropic") != want:
                wrong.append(f"refused: alert {ak.alert(win, 'anthropic')!r}")
        # An untrusted certificate: the AI help fake with a throwaway one.
        with kit.PrivateKeyring() as keyring, kit.FakeModel("propose", folder=work / "tls", tls=True) as tls, ak.window(app, {"xai": tls.url}, keyring, fault, keep) as win:
            ak.open_accounts(win)
            ak.save_key(win, "xai", ak.KEY)
            ak.press(win, "xai", "Test", 1.5)
            want = f"The model server's certificate is not trusted ({tls.url})"
            if ak.alert(win, "xai") != want:
                wrong.append(f"certificate: alert {ak.alert(win, 'xai')!r}")
        g.say("AK8", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


# ---------------------------------------------------------------- AK9


@G.check("AK9", "key-only-over-https")
def ak9(g, app, fault, keep):
    work = ak.scratch("boltty-ak9-")
    wrong = []
    try:
        for address in ("http://192.0.2.1:9", "http://localhost.evil.example"):
            with kit.PrivateKeyring() as keyring, ak.provider(work / "p") as fake, ak.window(app, {"anthropic": address}, keyring, fault, keep) as win:
                ak.open_accounts(win)
                ak.save_key(win, "anthropic", ak.KEY)
                started = time.monotonic()
                ak.press(win, "anthropic", "Test", 0.2)
                shown = kit.wait_for(lambda: ak.alert(win, "anthropic"), 2)
                took = time.monotonic() - started
                want = "Anthropic sends its key only over https: change its endpoint to https:// in Accounts & models"
                if shown != want:
                    wrong.append(f"{address}: alert {shown!r}")
                if took > 2.5:
                    wrong.append(f"{address}: took {took:.1f} s, so it tried to connect")
                if fake.requests():
                    wrong.append(f"{address}: the fake saw a request")
        g.say("AK9", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


# ---------------------------------------------------------------- AK10


@G.check("AK10", "no-key-in-the-file")
def ak10(g, app, fault, keep):
    work = ak.scratch("boltty-ak10-")
    wrong = []
    try:
        good = kit.model_entry("a1", "cloud", "anthropic", "https://api.anthropic.com", "claude-x", provider="anthropic")
        for field in ("key", "api_key", "token", "KEY", "Api_Key"):
            xml = kit.ai_config_xml([{**good, field: "x"}], "a1")
            out = cfg.parse_xml(work, xml, f"{field}.xml")
            if not cfg.refused_with(out, KEY_IN_CONFIG):
                wrong.append(f"{field}: {out}")
        with api.Server() as server:
            owner = server.owner()
            reply = owner.ask(4, "ai_models_set", ai_models=[{**good, "api_key": "x"}], ai_default="a1", ai_ask_model=None, ai_panel_model=None)
            if reply.get("ok") is not False or "never hold a key" not in json.dumps(reply):
                wrong.append(f"ai_models_set with a key gave {reply}")
        g.say("AK10", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


# ---------------------------------------------------------------- AK11


@G.check("AK11", "older-keys")
def ak11(g, app, fault, keep):
    work = ak.scratch("boltty-ak11-")
    wrong = []
    try:
        with kit.PrivateKeyring() as keyring, ak.provider(work / "p", require_key=ak.LEGACY_KEY) as fake:
            keyring.store(ak.LEGACY_KEY, url=f"boltty-ai:legacy@{fake.base}", username="legacy")
            before = ak.keyring_items(keyring)
            models = [entry("legacy", "anthropic", fake.base, "claude-x")]
            with ak.window(app, {"anthropic": fake.base}, keyring, fault, keep, models=models, default="legacy") as win:
                ak.open_accounts(win)
                ak.press(win, "anthropic", "Manage")
                rows = [r for r in ak.lines(win, "provider-model-row") if r.get("provider") == "anthropic"]
                if not any(r.get("own") for r in rows) and not any(k.get("own") for k in ak.lines(win, "provider-key-row")):
                    wrong.append("no row says it has its own key")
                ak.press(win, "anthropic", "Test", 1.0)
                requests = fake.requests()
                if not requests or requests[-1]["headers"].get("x-api-key") != ak.LEGACY_KEY and requests[-1]["headers"].get("Authorization") != f"Bearer {ak.LEGACY_KEY}":
                    wrong.append("Test did not send the older key")
                for page in ("AI help", "Accounts & models"):
                    ak.aset.open_ai_page(win, page)
                if ak.keyring_items(keyring) != before:
                    wrong.append(f"the keyring changed: {ak.keyring_items(keyring)}")
                if keyring.lookup(url=f"boltty-ai:legacy@{fake.base}", username="legacy") != ak.LEGACY_KEY:
                    wrong.append("the older item's value changed")
        g.say("AK11", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


# ---------------------------------------------------------------- AK12


@G.check("AK12", "two-models-share-a-key")
def ak12(g, app, fault, keep):
    work = ak.scratch("boltty-ak12-")
    wrong = []
    try:
        with kit.PrivateKeyring() as keyring, api.Server(keyring=keyring) as server, ak.provider(work / "p", require_key=ak.KEY) as fake:
            url = fake.url
            keyring.store(ak.KEY, url=ak.item_url("xai", url), username="xai")
            owner = server.owner()
            models = [entry("g1", "xai", url, "grok-a"), entry("g2", "xai", url, "grok-b")]
            owner.call(4, "ai_models_set", ai_models=models, ai_default="g1", ai_ask_model=None, ai_panel_model=None)
            tab = api.pane(owner)
            for name in ("g1", "g2"):
                api.ask(owner, tab, "hello", model=name)
            posts = [r for r in fake.requests() if r["method"] == "POST"]
            if len(posts) != 2 or any(p["headers"].get("Authorization") != f"Bearer {ak.KEY}" for p in posts):
                wrong.append(f"{len(posts)} completions, keys {[p['headers'].get('Authorization') for p in posts]}")
            keyring.secret_tool("clear", "url", ak.item_url("xai", url), "username", "xai")
            for name in ("g1", "g2"):
                _, answer = api.ask(owner, tab, "again", model=name)
                if answer.get("error") != NO_KEY:
                    wrong.append(f"{name}: error {answer.get('error')!r}")
        g.say("AK12", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


# ---------------------------------------------------------------- AK13


def elements(text):
    root = ET.fromstring(text)
    return {child.tag: ET.tostring(child) for child in root}


@G.check("AK13", "remove")
def ak13(g, app, fault, keep):
    work = ak.scratch("boltty-ak13-")
    wrong = []
    try:
        with kit.PrivateKeyring() as keyring, ak.provider(work / "p") as fake:
            urls = provider_urls(fake)
            pre_store(keyring, urls, {"anthropic": ak.KEY, "xai": ak.KEY2})
            keyring.store(ak.LEGACY_KEY, url=f"boltty-ai:legacy@{urls['openai']}", username="legacy")
            first, second, third = full("qwen3-coder-30b-a3b", "anthropic"), full("gpt-oss-20b", "anthropic"), full("grok-a", "xai")
            models = [
                entry(first, "anthropic", urls["anthropic"], "qwen3-coder-30b-a3b"),
                entry(second, "anthropic", urls["anthropic"], "gpt-oss-20b"),
                entry(third, "xai", urls["xai"], "grok-a"),
                entry("legacy", "openai", urls["openai"], "gpt-x"),
            ]
            with ak.window(app, urls, keyring, fault, keep, models=models, default=first, ask=second, panel=third) as win:
                ak.open_accounts(win)
                ak.press(win, "anthropic", "Manage")
                items = ak.keyring_items(keyring)
                config = ak.config_text(win)
                ak.press(win, "anthropic", "Remove", 0.8)
                question = (ak.lines(win, "provider-confirm") or [{}])[0].get("text")
                want = f"Remove the key from the keyring? These rows leave Boltty's lists: {first}, {second}."
                if question != want:
                    wrong.append(f"question {question!r}")
                focused = (ak.lines(win, "provider-confirm") or [{}])[0].get("focus")
                if focused != "Keep it":
                    wrong.append(f"focus on {focused!r}, want Keep it")
                for how in ("click", "escape", "enter"):
                    if how == "click":
                        ak.press(win, "anthropic", "Keep it")
                    else:
                        win.key("Escape" if how == "escape" else "Return")
                        time.sleep(0.3)
                    if ak.keyring_items(keyring) != items or ak.config_text(win) != config:
                        wrong.append(f"{how}: the keyring or config.xml changed")
                    if not ak.button(win, "anthropic", "Remove"):
                        wrong.append(f"{how}: the card is not back to normal")
                    ak.press(win, "anthropic", "Remove", 0.8)
                ak.press(win, "anthropic", "Remove key", 0.8)
                kit.wait_for(lambda: not any(i["username"] == "anthropic" for i in ak.keyring_items(keyring)), 4)
                left = ak.keyring_items(keyring)
                now = ak.config_text(win)
                if any(i["username"] == "anthropic" for i in left) or len(left) != len(items) - 1:
                    wrong.append(f"items after Remove {left}")
                before, after = elements(config), elements(now)
                names = [e.findtext("name") for e in ET.fromstring(now).iter("ai_model")]
                if names != [third, "legacy"]:
                    wrong.append(f"entries after Remove {names}")
                for tag in ("ai_default", "ai_ask_model"):
                    if tag in after:
                        wrong.append(f"{tag} survived Remove")
                if after.get("ai_panel_model") != before.get("ai_panel_model"):
                    wrong.append("the panel choice (xAI's model) changed")
                out = cfg.parse_xml(work, now, "after.xml")
                if "error" in json.dumps(out).lower() and "refused" in json.dumps(out).lower():
                    wrong.append(f"the file no longer loads: {out}")
                if not ak.keyring_items(keyring):
                    wrong.append("the keyring is empty")
        g.say("AK13", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


# ---------------------------------------------------------------- AK14


@G.check("AK14", "ai-features-off-at-the-server")
def ak14(g, app, fault, keep):
    work = ak.scratch("boltty-ak14-")
    wrong = []
    try:
        with kit.PrivateKeyring() as keyring, api.Server(post_ai=True, keyring=keyring) as server, ak.provider(work / "p") as fake:
            monitor = None
            owner = server.owner()
            keyring.store(ak.KEY, url=ak.item_url("anthropic", fake.base), username="anthropic")
            if shutil.which("dbus-monitor"):
                # Every message on the private bus from here on (the key was stored before): a call to the Secret
                # Service while AI features are off is the fault.
                out = open(work / "bus.log", "wb")  # noqa: SIM115
                monitor = subprocess.Popen(["dbus-monitor", "--session"], env={**keyring.base_env, **keyring.env()}, stdout=out, stderr=subprocess.DEVNULL)
                time.sleep(0.8)
            for op, args in (("ai_models_set", {"ai_models": [entry("a1", "anthropic", fake.base)], "ai_default": "a1", "ai_ask_model": None, "ai_panel_model": None}), ("ai_test", {"model": "a1"}), ("ai_key_status", {"model": "a1"}), ("ai_conversation", {"tab_id": "t0"})):
                reply = owner.ask(4, op, **args)
                error = reply.get("error") or {}
                if (error.get("code"), error.get("message")) != POST_AI:
                    wrong.append(f"{op}: {error}")
            if fake.requests():
                wrong.append("the fake saw a request")
            if monitor:
                time.sleep(0.8)
                monitor.terminate()
                monitor.wait(5)
                out.close()
                calls = (work / "bus.log").read_text(errors="replace")
                if re.search(r"member=(SearchItems|GetSecret|Unlock|OpenSession|CreateCollection|ReadAlias)", calls):
                    wrong.append("the Secret Service was called")
            else:
                wrong.append("dbus-monitor is missing: the keyring calls cannot be seen")
        g.say("AK14", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


@G.check("AK15", "no-model-names-the-page")
def ak15(g, app, fault, keep):
    """An Ask with no model set up at all is refused with the text that names the page that has the models (decided
    2026-12-06: every pointer to where models are set up names Accounts & models)."""
    wrong = []
    with api.Server() as server:
        owner = server.owner()
        tab = api.pane(owner)
        reply = owner.ask(4, "ai_ask", tab_id=tab, feature="ask", text="hello", attach=None, branch="main", model=None)
        error = reply.get("error") or {}
        want = "No model is set up for AI help: add one in Accounts & models"
        if reply.get("ok") is not False or (error.get("code"), error.get("message")) != ("not_found", want):
            wrong.append(f"ai_ask with no model gave {reply}")
        owner.call(4, "ai_models_set", ai_models=[], ai_default=None, ai_ask_model=None, ai_panel_model=None)
        again = owner.ask(4, "ai_ask", tab_id=tab, feature="panel", text="hello", attach=None, branch="main", model=None)
        if (again.get("error") or {}).get("message") != want:
            wrong.append(f"the panel's ask with an empty list gave {again}")
    g.say("AK15", not wrong, "; ".join(wrong))


if __name__ == "__main__":
    sys.exit(G.main(sys.argv[1:]))
