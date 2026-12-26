#!/usr/bin/python3
"""Gate for Accounts & models, part one: the page in a real window (designs/gates-accounts.md section 3, AP1 to AP16).

Each check drives a window as a person does (clicks, typing, the palette) and reads the control record. Expected values
were worked out from the approved mockup (mockups/accounts.html) and designs/gates-accounts.md and are fixed here; the
planted fault of each check is the build's `BOLTTY_CONTROL_FAULT` name listed in the design. The page's record contract
is the design's section 7 (accounts_kit.py lists it). Fake providers, a private keyring, never the user's.

Usage: gate_accounts_page.py [--app PATH] [--fault NAME] [--only APn] [--keep]
"""

import json
import os.path
import re
import sys
import time
import xml.etree.ElementTree as ET
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))  # importable from any folder, as gate-final loads it
import accounts_kit as ak

kit = ak.kit
aset = ak.aset
# Every planted fault and the checks it must fail (gate-final's prove reads this map and runs each with --only).
FAULTS = {
    "accounts-page-last": ["AP1"],
    "cards-reordered": ["AP2"],
    "reset-page-offered": ["AP2"],
    "chatgpt-on-every-card": ["AP3"],
    "state-dot-only": ["AP4"],
    "key-field-plain": ["AP5"],
    "empty-key-saved": ["AP5"],
    "key-shown-after-save": ["AP6"],
    "remove-focus-on-remove": ["AP7"],
    "remove-keeps-item": ["AP7"],
    "toggle-off-leaves-default": ["AP8"],
    "cap-33-accepted": ["AP8"],
    "endpoint-token-over-http": ["AP9"],
    "endpoint-credentials-accepted": ["AP9"],
    "endpoint-host-by-prefix": ["AP9"],
    "token-row-no-401": ["AP10"],
    "ai-help-lists-all-models": ["AP11"],
    "palette-entry-missing": ["AP12"],
    "postai-accounts-page": ["AP13"],
    "key-fallback-file": ["AP14"],
    "remote-window-sends-ai-ops": ["AP15"],
    "harness-plant-key": ["AP15"],
    "dialog-wider-than-window": ["AP16"],
    "late-status-overwrites": ["AP17", "AP18"],
    "keyring-notice-chatgpt-only": ["AP19"],
}
G = ak.Gate("page", FAULTS)
PAGE = "Accounts & models"
# The pages in docs/settings.md, in its order.
SECTIONS = [
    "General",
    PAGE,
    "Appearance",
    "Terminal",
    "Sessions",
    "Servers",
    "Editor",
    "Agents",
    "AI help",
    "History",
    "Keys",
]
SUBS = ["Claude models", "GPT models", "Grok models", "Gemini models", "LM Studio, Ollama, others"]
NAMES = ["Anthropic", "OpenAI", "xAI", "Google", "Local endpoints"]
NOTE = "Opening this page sends nothing. A key is tried only when you press Test."
CAP = "Boltty's lists hold at most 32 models. Switch one off first."
CHATGPT = "Continue with ChatGPT"
NO_KEYRING = (
    "No system keyring was found. Cloud keys and the Anthropic, ChatGPT and xAI sign-ins need one,"
    " so they are off. Local models work without it."
)
REMOTE = "This window is connected to {host}. AI help is off in remote windows for now, so these are greyed. Keys and sign-ins stay on this computer; they are never copied to a host."
KEY_FIELD_MIN = 280  # logical px a key field keeps beside a long description
SCALE = 1  # the gate's windows run at scale 1 (no GPUI_X11_SCALE_FACTOR), so a record box's px are logical px
ADDR_BAD ="The address must start with http:// or https:// and have no spaces."
ADDR_CRED = "Leave the user name and password out of the address; use the token field."
ADDR_TOKEN = "A token is sent only over https, or to an address on this computer. Use https:// or remove the token."
HINTS = {
    "LM Studio": "Start the server in LM Studio (Developer, then Start Server), or choose another model.",
    "Ollama": "Start Ollama (ollama serve), or choose another model.",
    "Other": "Start the model's server, or choose another model.",
}


def entry(name, pid, url, model=None):
    return kit.model_entry(name, "cloud", ak.PROVIDERS[pid]["protocol"], url, model or name, provider=pid)


def full(model_id, pid="anthropic", auth="key"):
    """A model's full name, `auth/provider/model`, as the cards, the switches and the config name it."""
    return f"{auth}/{pid}/{model_id}"


def full_entry(model_id, pid, url):
    """An `ai_models` entry under its full name, for the provider's key route."""
    return entry(full(model_id, pid), pid, url, model_id)


def models_in(win):
    return [e for e in ET.fromstring(ak.config_text(win)).iter("ai_model")]


def row_of(win, pid, model):
    for r in ak.lines(win, "provider-model-row"):
        if r.get("provider") == pid and r.get("model") == model:
            return r
    return None


def switch_of(win, model):
    """The switch labelled `<model> in Boltty's model lists`, once it is drawn and in view."""
    label = f"{model} in Boltty's model lists"
    return kit.wait_for(
        lambda: next((c for c in aset.controls(win) if c.get("kind") == "switch" and c.get("label") == label and c.get("visible", True)), None), 3
    )


def flip(win, model):
    control = switch_of(win, model)
    if control is None and model.count("/") >= 2:
        # Full names make the rows taller: a switch below the panel's edge is turned into view as a person would.
        control = ak.reveal(win, model.split("/")[1], f"{model} in Boltty's model lists", "switch")
    if control is None:
        seen = [c.get("label") for c in aset.controls(win) if c.get("kind") == "switch"]
        raise ak.Fail(f"no switch for {model} (switches {seen})")
    win.click_box(control["box"])
    time.sleep(0.4)


def palette_rows(win):
    line = win.screen("palette")
    rows = [c for c in (line.get("controls", []) if line else []) if c.get("kind") == "palette-row"]
    return [c.get("label") for c in sorted(rows, key=lambda c: c["box"][1])]


def palette(win, words):
    win.key("ctrl+shift+p")
    time.sleep(0.5)
    win.type(words)
    time.sleep(0.5)
    rows = palette_rows(win)
    return rows


def app_menu(win):
    button = next((c for c in (win.screen("main-window") or {}).get("controls", []) if c.get("label") == "Boltty menu"), None)
    if button is None:
        return None
    win.click_box(button["box"])
    time.sleep(0.8)
    found = (win.screen("app-menu") or {}).get("controls") or (win.screen("main-window") or {}).get("controls", [])
    return found


def with_keys(keyring, fake, keys):
    urls = {"anthropic": fake.base, "openai": fake.base + "/openai/v1", "xai": fake.base + "/xai/v1", "google": fake.base + "/google/v1beta/openai/"}
    for pid, key in keys.items():
        keyring.store(key, url=ak.item_url(pid, urls[pid]), username=pid)
    return urls


# ---------------------------------------------------------------- AP1 to AP3


@G.check("AP1", "section-list")
def ap1(g, app, fault, keep):
    with ak.window(app, None, None, fault, keep) as win:
        ak.open_accounts(win)
        pages = aset.labels_of(aset.controls(win), "settings-pages")
        footer = (ak.lines(win, "settings-footer") or [{}])[0].get("text")
        title = (win.screen(aset.SCREEN) or {}).get("page")
        wrong = []
        if pages != SECTIONS:
            wrong.append(f"sections {pages}")
        if title != PAGE:
            wrong.append(f"title {title!r}")
        if footer != "Changes apply and save as you go.":
            wrong.append(f"footer {footer!r}")
        g.say("AP1", not wrong, "; ".join(wrong))


@G.check("AP2", "cards-fresh")
def ap2(g, app, fault, keep):
    with kit.PrivateKeyring() as keyring, ak.window(app, None, keyring, fault, keep) as win:
        ak.open_accounts(win)
        found = ak.lines(win, "provider-card")
        wrong = []
        if [c.get("provider") for c in found] != ak.ORDER:
            wrong.append(f"order {[c.get('provider') for c in found]}")
        if [c.get("title") for c in found] != NAMES:
            wrong.append(f"names {[c.get('title') for c in found]}")
        if [c.get("sub") for c in found] != SUBS:
            wrong.append(f"sub lines {[c.get('sub') for c in found]}")
        want = ["Not set up"] * 4 + ["No endpoint"]
        if [c.get("state") for c in found] != want:
            wrong.append(f"states {[c.get('state') for c in found]}")
        short = [c.get("provider") for c in found if (c.get("box") or [0, 0, 0, 0])[3] < 64]
        if short:
            wrong.append(f"card headers under 64 high: {short}")
        buttons = {c["box"][3] for c in aset.controls(win) if str(c.get("group", "")).startswith("provider:") and str(c.get("kind")).startswith("button")}
        fields = {c["box"][3] for c in aset.controls(win) if str(c.get("group", "")).startswith("provider:") and c.get("kind") == "field"}
        if buttons - {24}:
            wrong.append(f"button heights {sorted(buttons)}, want 24")
        if fields - {32}:
            wrong.append(f"field heights {sorted(fields)}, want 32")
        note = (ak.lines(win, "page-note") or [{}])[0].get("text")
        if note != NOTE:
            wrong.append(f"page note {note!r}")
        if aset.find(win, "settings-page", "Reset page to defaults"):
            wrong.append("Reset page to defaults is offered")
        g.say("AP2", not wrong, "; ".join(wrong))


@G.check("AP3", "openai-two-ways")
def ap3(g, app, fault, keep):
    with kit.PrivateKeyring() as keyring, ak.window(app, None, keyring, fault, keep) as win:
        ak.open_accounts(win)
        wrong = []
        for pid in ak.ORDER:
            labels = [c.get("label") for c in aset.controls(win) if c.get("group") == f"provider:{pid}"]
            has = CHATGPT in labels
            if has != (pid == "openai"):
                wrong.append(f"{pid}: {CHATGPT!r} {'present' if has else 'absent'}")
            if any("ChatGPT" in (label or "") for label in labels) and pid != "openai":
                wrong.append(f"{pid} mentions ChatGPT")
        main = aset.find(win, "provider:openai", CHATGPT)
        if main is None or main.get("primary") is not True:
            wrong.append("Continue with ChatGPT is not the primary button")
        if not aset.find(win, "provider:openai", "Use a key"):
            wrong.append("no Use a key beside it")
        for pid, card in ak.cards(win).items():
            if pid != "openai" and "ChatGPT" in (card.get("text") or ""):
                wrong.append(f"the {pid} card's text holds ChatGPT")
        g.say("AP3", not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- AP4 to AP8


@G.check("AP4", "state-texts")
def ap4(g, app, fault, keep):
    work = ak.scratch("boltty-ap4-")
    wrong = []
    try:
        with kit.PrivateKeyring() as keyring, ak.provider(work / "p", require_key=ak.KEY) as fake, ak.window(app, {"anthropic": fake.base}, keyring, fault, keep) as win:
            ak.open_accounts(win)
            ak.save_key(win, "anthropic", ak.KEY)
            if ak.card_state(win, "anthropic") != "Key stored, not tested":
                wrong.append(f"stored: {ak.card_state(win, 'anthropic')!r}")
            ak.press(win, "anthropic", "Test", 1.2)
            if ak.card_state(win, "anthropic") != "Key works · 3 models":
                wrong.append(f"works: {ak.card_state(win, 'anthropic')!r}")
            ids = [r.get("model") for r in ak.lines(win, "provider-model-row") if r.get("provider") == "anthropic"]
            if ids != [full(i) for i in ak.FAKE_IDS]:
                wrong.append(f"model rows {ids}")
        with kit.PrivateKeyring() as keyring, ak.provider(work / "q", require_key="another-key") as fake, ak.window(app, {"anthropic": fake.base}, keyring, fault, keep) as win:
            ak.open_accounts(win)
            ak.save_key(win, "anthropic", ak.KEY)
            ak.press(win, "anthropic", "Test", 1.2)
            card = ak.cards(win).get("anthropic") or {}
            if card.get("state") != "Key not accepted" or card.get("dot") != "red":
                wrong.append(f"401: {card.get('state')!r} dot {card.get('dot')!r}")
            if ak.alert(win, "anthropic") != "Anthropic did not accept this key (401). Check it, or make a new one in the Claude Console.":
                wrong.append(f"401 alert {ak.alert(win, 'anthropic')!r}")
        port = kit.free_port()
        with kit.PrivateKeyring() as keyring, ak.window(app, {"anthropic": f"http://127.0.0.1:{port}"}, keyring, fault, keep) as win:
            ak.open_accounts(win)
            ak.save_key(win, "anthropic", ak.KEY)
            ak.press(win, "anthropic", "Test", 1.2)
            card = ak.cards(win).get("anthropic") or {}
            if card.get("state") != f"Can't reach 127.0.0.1:{port}" or card.get("dot") != "yellow":
                wrong.append(f"refused: {card.get('state')!r} dot {card.get('dot')!r}")
        g.say("AP4", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


@G.check("AP5", "key-field")
def ap5(g, app, fault, keep):
    work = ak.scratch("boltty-ap5-")
    wrong = []
    try:
        with kit.PrivateKeyring() as keyring, ak.provider(work / "p", require_key=ak.KEY) as fake, ak.window(app, {"anthropic": fake.base}, keyring, fault, keep) as win:
            ak.open_accounts(win)
            ak.press(win, "anthropic", "Set up")
            field = "Anthropic API key"
            row = (ak.lines(win, "provider-key-row") or [{}])[0]
            if row.get("masked") is not True:
                wrong.append("the field starts unmasked")
            focused = aset.find(win, "provider:anthropic", field, "field")
            if not focused or (win.screen(aset.SCREEN) or {}).get("focus") != focused.get("id"):
                wrong.append("the field has no keyboard focus")
            # The field shares its row with the card's description and must keep room to type in.
            if focused and focused["box"][2] < KEY_FIELD_MIN * SCALE:
                wrong.append(f"the field is {focused['box'][2]} px wide, under {KEY_FIELD_MIN} logical px")
            ak.type_in(win, "anthropic", field, "typed-text-1234")
            ak.press(win, "anthropic", "Show")
            if (ak.lines(win, "provider-key-row") or [{}])[0].get("masked") is not False or (ak.lines(win, "provider-key-row") or [{}])[0].get("text") != "typed-text-1234":
                wrong.append("Show does not show the same text")
            ak.press(win, "anthropic", "Hide")
            if (ak.lines(win, "provider-key-row") or [{}])[0].get("masked") is not True:
                wrong.append("Hide does not mask again")
            ak.type_in(win, "anthropic", field, "")
            before = len(ak.keyring_items(keyring))
            ak.press(win, "anthropic", "Save key")
            if ak.alert(win, "anthropic") != "Paste the key first." or ak.card_state(win, "anthropic") != "Not set up" or len(ak.keyring_items(keyring)) != before:
                wrong.append(f"empty save: alert {ak.alert(win, 'anthropic')!r}, state {ak.card_state(win, 'anthropic')!r}")
            ak.type_in(win, "anthropic", field, "sk ant 123")
            ak.press(win, "anthropic", "Save key")
            if ak.alert(win, "anthropic") != "A key has no spaces or line breaks.":
                wrong.append(f"spaces: alert {ak.alert(win, 'anthropic')!r}")
            for text in (f"  {ak.KEY}  ", f"{ak.KEY}\n"):
                for item in ak.keyring_items(keyring):
                    keyring.secret_tool("clear", "url", item["url"], "username", item["username"])
                ak.type_in(win, "anthropic", field, text)
                ak.press(win, "anthropic", "Save key", 0.6)
                stored = keyring.lookup(url=ak.item_url("anthropic", fake.base), username="anthropic")
                if stored != ak.KEY:
                    wrong.append(f"{text!r} was saved as {stored!r}")
                ak.press(win, "anthropic", "Remove", 0.8)
                ak.press(win, "anthropic", "Remove key", 0.5)
                if ak.button(win, "anthropic", "Set up"):
                    ak.press(win, "anthropic", "Set up")
        g.say("AP5", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


@G.check("AP6", "after-save")
def ap6(g, app, fault, keep):
    work = ak.scratch("boltty-ap6-")
    wrong = []
    try:
        with kit.PrivateKeyring() as keyring, ak.provider(work / "p") as fake:
            with ak.window(app, {"anthropic": fake.base}, keyring, fault, keep) as win:
                ak.open_accounts(win)
                ak.save_key(win, "anthropic", ak.KEY)

                def looks():
                    row = (ak.lines(win, "provider-key-row") or [{}])[0]
                    labels = sorted(c.get("label") for c in aset.controls(win) if c.get("group") == "provider:anthropic" and str(c.get("kind")).startswith("button"))
                    return row.get("text"), "Anthropic API key" in [c.get("label") for c in aset.controls(win)], labels

                text, field, labels = looks()
                if text != "In the system keyring. Boltty cannot show it again.":
                    wrong.append(f"row {text!r}")
                if field:
                    wrong.append("the key field is still there")
                for button in ("Test", "Replace", "Remove"):
                    if button not in labels:
                        wrong.append(f"no {button} button ({labels})")
                everything = ak.record_text(win) + json.dumps(aset.controls(win)) + json.dumps(ak.lines(win, "provider-key-row"))
                if ak.leaks(everything, ak.KEY):
                    wrong.append("the record holds the key")
                first = looks()
                win.key("Escape")
                time.sleep(0.4)
                ak.open_accounts(win)
                if looks() != first:
                    wrong.append("reopening Settings changed the row")
            with ak.window(app, {"anthropic": fake.base}, keyring, fault, keep) as again:
                ak.open_accounts(again)
                if ak.button(again, "anthropic", "Manage"):
                    ak.press(again, "anthropic", "Manage")
                row = (ak.lines(again, "provider-key-row") or [{}])[0]
                if row.get("text") != "In the system keyring. Boltty cannot show it again.":
                    wrong.append(f"after a restart: {row.get('text')!r}")
        g.say("AP6", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


@G.check("AP7", "replace-and-remove")
def ap7(g, app, fault, keep):
    work = ak.scratch("boltty-ap7-")
    wrong = []
    try:
        with kit.PrivateKeyring() as keyring, ak.provider(work / "p") as fake:
            keyring.store(ak.KEY, url=ak.item_url("anthropic", fake.base), username="anthropic")
            models = [full_entry("qwen3-coder-30b-a3b", "anthropic", fake.base)]
            with ak.window(app, {"anthropic": fake.base}, keyring, fault, keep, models=models, default=full("qwen3-coder-30b-a3b")) as win:
                ak.open_accounts(win)
                ak.press(win, "anthropic", "Manage")
                item = ak.item_url("anthropic", fake.base)
                ak.press(win, "anthropic", "Replace")
                field = aset.find(win, "provider:anthropic", "Anthropic API key", "field")
                row = (ak.lines(win, "provider-key-row") or [{}])[0]
                if field is None or row.get("masked") is not True or row.get("text"):
                    wrong.append(f"Replace field: present {field is not None}, masked {row.get('masked')}, text {row.get('text')!r}")
                ak.press(win, "anthropic", "Cancel")
                if keyring.lookup(url=item, username="anthropic") != ak.KEY:
                    wrong.append("Cancel changed the item")
                ak.press(win, "anthropic", "Replace")
                ak.type_in(win, "anthropic", "Anthropic API key", ak.KEY2)
                ak.press(win, "anthropic", "Save key", 0.6)
                if keyring.lookup(url=item, username="anthropic") != ak.KEY2 or len(ak.keyring_items(keyring)) != 1:
                    wrong.append("Replace did not leave one item holding only the new key")
                config, items = ak.config_text(win), ak.keyring_items(keyring)
                ak.press(win, "anthropic", "Remove", 0.8)
                question = (ak.lines(win, "provider-confirm") or [{}])[0]
                want = f"Remove the key from the keyring? These rows leave Boltty's lists: {full('qwen3-coder-30b-a3b')}."
                if question.get("text") != want:
                    wrong.append(f"question {question.get('text')!r}")
                if question.get("focus") != "Keep it":
                    wrong.append(f"focus on {question.get('focus')!r}")
                for how in ("Escape", "Return"):
                    win.key(how)
                    time.sleep(0.4)
                    if ak.keyring_items(keyring) != items or ak.config_text(win) != config:
                        wrong.append(f"{how} changed the keyring or config.xml")
                    if not ak.button(win, "anthropic", "Remove"):
                        wrong.append(f"{how}: the card did not return")
                    ak.press(win, "anthropic", "Remove", 0.8)
                ak.press(win, "anthropic", "Remove key", 0.6)
                if keyring.lookup(url=item, username="anthropic") is not None:
                    wrong.append("Remove key left the item")
        g.say("AP7", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


@G.check("AP8", "models-list")
def ap8(g, app, fault, keep):
    work = ak.scratch("boltty-ap8-")
    wrong = []
    try:
        with kit.PrivateKeyring() as keyring, ak.provider(work / "p") as fake:
            keyring.store(ak.KEY, url=ak.item_url("anthropic", fake.base), username="anthropic")
            with ak.window(app, {"anthropic": fake.base}, keyring, fault, keep) as win:
                ak.open_accounts(win)
                ak.press(win, "anthropic", "Manage")
                ak.press(win, "anthropic", "Test", 1.2)
                rows = [r for r in ak.lines(win, "provider-model-row") if r.get("provider") == "anthropic"]
                on = [r.get("model") for r in rows if r.get("on")]
                if on != [full(i) for i in ak.FAKE_IDS[:2]]:
                    wrong.append(f"on after Test: {on}")
                chips = [r.get("model") for r in rows if r.get("default")]
                default = ET.fromstring(ak.config_text(win)).findtext("ai_default")
                names = [e.findtext("name") for e in models_in(win)]
                if names != [full(i) for i in ak.FAKE_IDS[:2]]:
                    wrong.append(f"entries {names}")
                want = {"name": full(ak.FAKE_IDS[0]), "kind": "cloud", "provider": "anthropic", "protocol": "anthropic", "model": ak.FAKE_IDS[0]}
                first = models_in(win)[0] if models_in(win) else None
                if first is not None and {k: first.findtext(k) for k in want} != want:
                    wrong.append(f"entry fields {[(c.tag, c.text) for c in first]}")
                if chips != ([default] if default in on else []):
                    wrong.append(f"default chip on {chips}, ai_default {default!r}")
                flip(win, full(ak.FAKE_IDS[2]))
                if [e.findtext("name") for e in models_in(win)] != [full(i) for i in ak.FAKE_IDS]:
                    wrong.append("switching the third on did not add exactly one entry")
                flip(win, full(ak.FAKE_IDS[2]))
                if [e.findtext("name") for e in models_in(win)] != [full(i) for i in ak.FAKE_IDS[:2]]:
                    wrong.append("switching it off did not remove it")
        # A switched-off default returns to "Same as default" (D4); the file still loads.
        with kit.PrivateKeyring() as keyring, ak.provider(work / "d") as fake:
            keyring.store(ak.KEY, url=ak.item_url("anthropic", fake.base), username="anthropic")
            models = [full_entry(i, "anthropic", fake.base) for i in ak.FAKE_IDS[:2]]
            with ak.window(app, {"anthropic": fake.base}, keyring, fault, keep, models=models, default=full(ak.FAKE_IDS[0]), ask=full(ak.FAKE_IDS[1]), panel=full(ak.FAKE_IDS[1])) as win:
                ak.open_accounts(win)
                ak.press(win, "anthropic", "Manage")
                flip(win, full(ak.FAKE_IDS[1]))
                root = ET.fromstring(ak.config_text(win))
                if root.findtext("ai_ask_model") or root.findtext("ai_panel_model"):
                    wrong.append("a choice still names the model that was switched off")
                if root.findtext("ai_default") != full(ak.FAKE_IDS[0]):
                    wrong.append("the default changed with an unrelated model")
        # The 33rd.
        with kit.PrivateKeyring() as keyring, ak.provider(work / "c") as fake:
            keyring.store(ak.KEY, url=ak.item_url("anthropic", fake.base), username="anthropic")
            models = [full_entry(f"filler-{i:02d}", "anthropic", fake.base) for i in range(31)] + [full_entry(ak.FAKE_IDS[0], "anthropic", fake.base)]
            with ak.window(app, {"anthropic": fake.base}, keyring, fault, keep, models=models, default=full(ak.FAKE_IDS[0])) as win:
                ak.open_accounts(win)
                ak.press(win, "anthropic", "Manage")
                ak.press(win, "anthropic", "Test", 1.2)
                before = ak.config_text(win)
                flip(win, full(ak.FAKE_IDS[1]))
                notes = [a.get("text") for a in ak.lines(win, "provider-alert")]
                if CAP not in notes or ak.config_text(win) != before:
                    wrong.append(f"33rd: notes {notes}, file changed {ak.config_text(win) != before}")
                flip(win, full(ak.FAKE_IDS[0]))
                flip(win, full(ak.FAKE_IDS[1]))
                if full(ak.FAKE_IDS[1]) not in [e.findtext("name") for e in models_in(win)]:
                    wrong.append("after one went off the 33rd would not go on")
        g.say("AP8", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


# ---------------------------------------------------------------- AP9, AP10


def endpoint_form(win, address, token=None):
    """Opens the add-endpoint form (once), fills it and submits it; returns the row's alert text. As in the mockup, the
    button that opens the form and the form's own primary button are both labelled "Add endpoint" (a press while the form
    is open submits it); the fields are "Address" and "Token (optional)"."""
    if not ak.button(win, "local", "Address", "field"):
        if not (ak.cards(win).get("local") or {}).get("open"):
            ak.press(win, "local", "Set up" if ak.button(win, "local", "Set up") else "Manage")
        ak.press(win, "local", "Add endpoint")
    for _ in range(4):
        time.sleep(0.3)
        ak.type_in(win, "local", "Address", address)
        shown = ak.button(win, "local", "Address", "field") or {}
        if shown.get("field_text", "") == address:
            break
    if token:
        ak.type_in(win, "local", "Token (optional)", token)
    ak.press(win, "local", "Add endpoint", 0.6)
    return ak.alert(win, "local")


@G.check("AP9", "local-endpoints")
def ap9(g, app, fault, keep):
    work = ak.scratch("boltty-ap9-")
    wrong = []
    try:
        with kit.PrivateKeyring() as keyring, ak.provider(work / "p") as fake, ak.window(app, None, keyring, fault, keep) as win:
            ak.open_accounts(win)
            refusals = [("", None, "Type the address.")]
            refusals += [(a, None, ADDR_BAD) for a in ("ftp://x", "localhost:1234", "http://a b")]
            refusals += [(a, None, ADDR_CRED) for a in ("http://user:pw@localhost:1234/v1", "http://localhost@evil.example/")]
            refusals += [
                (a, "tok-1234567890", ADDR_TOKEN)
                for a in (
                    "http://192.168.1.5:1234/v1",
                    "http://10.0.0.2",
                    "http://0.0.0.0:1234",
                    "http://localhost.evil.example",
                    "http://127.0.0.1.evil.example",
                    "http://evil.example#@localhost",
                )
            ]
            for address, token, text in refusals:
                config, items, seen = ak.config_text(win), len(ak.keyring_items(keyring)), len(fake.requests())
                got = endpoint_form(win, address, token)
                if got != text:
                    wrong.append(f"{address!r}: alert {got!r}")
                if ak.config_text(win) != config or len(ak.keyring_items(keyring)) != items or len(fake.requests()) != seen:
                    wrong.append(f"{address!r}: a refusal changed the file, the keyring or sent a request")
            accepted = ["http://localhost:11434", "http://127.0.0.1:1234/v1", "http://[::1]:11434", "HTTP://LOCALHOST:1/v1", "https://gpu.example/v1"]
            for address in accepted:
                before = len(ak.keyring_items(keyring))
                got = endpoint_form(win, address, "tok-1234567890")
                rows = ak.lines(win, "endpoint-row")
                if got or len(ak.keyring_items(keyring)) != before + 1:
                    wrong.append(f"{address!r}: not accepted with a token (alert {got!r})")
                if not any(r.get("token") == "token in the keyring" for r in rows):
                    wrong.append(f"{address!r}: the row does not say the token is in the keyring")
            if ak.leaks(ak.record_text(win) + ak.config_text(win), "tok-1234567890"):
                wrong.append("a token is in the record or config.xml")
        g.say("AP9", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


@G.check("AP10", "token-asked-for")
def ap10(g, app, fault, keep):
    work = ak.scratch("boltty-ap10-")
    wrong = []
    try:
        with kit.PrivateKeyring() as keyring, ak.provider(work / "p", require_key="tok-asked-for-1") as fake, ak.window(app, None, keyring, fault, keep) as win:
            ak.open_accounts(win)
            endpoint_form(win, fake.base + "/v1")
            row = (ak.lines(win, "endpoint-row") or [{}])[0]
            kind = row.get("kind")
            want = f"{kind} asked for a token (401). Add the token you set in {kind}."
            if row.get("state") != want and ak.alert(win, "local") != want:
                wrong.append(f"row says {row.get('state')!r}")
            ak.type_in(win, "local", f"{kind} token", "tok-asked-for-1")
            ak.press(win, "local", "Save token", 1.0)
            row = (ak.lines(win, "endpoint-row") or [{}])[0]
            if row.get("state") != "2 models" and row.get("state") != "3 models":
                wrong.append(f"after Save token: {row.get('state')!r}")
            if ak.leaks(ak.record_text(win) + json.dumps(aset.controls(win)), "tok-asked-for-1"):
                wrong.append("the token is shown")
            ak.press(win, "local", "Test", 1.0)
            result = (ak.lines(win, "endpoint-row") or [{}])[0].get("result") or ""
            if not re.fullmatch(r"Answered in \d+ ms\. \d+ models\.", result):
                wrong.append(f"Test result {result!r}")
        port = kit.free_port()
        with kit.PrivateKeyring() as keyring, ak.window(app, None, keyring, fault, keep) as win:
            ak.open_accounts(win)
            endpoint_form(win, f"http://127.0.0.1:{port}/v1")
            ak.press(win, "local", "Test", 1.0)
            row = (ak.lines(win, "endpoint-row") or [{}])[0]
            kind = row.get("kind")
            hint = HINTS.get(kind, HINTS["Other"])
            want = f"{kind} did not answer. Nothing is listening at http://127.0.0.1:{port}/v1. {hint}"
            if (row.get("result") or "").rstrip(".") + "." != want.rstrip(".") + ".":
                wrong.append(f"unreachable: {row.get('result')!r}, want {want!r}")
        g.say("AP10", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


# ---------------------------------------------------------------- AP11 to AP13


@G.check("AP11", "ai-help-page")
def ap11(g, app, fault, keep):
    work = ak.scratch("boltty-ap11-")
    wrong = []
    try:
        with kit.PrivateKeyring() as keyring, ak.provider(work / "p") as fake:
            models = [
                entry("claude-a", "anthropic", fake.base),
                entry("grok-a", "xai", fake.url),
                kit.model_entry("local-a", "local", "openai", fake.url, "local-a"),
                entry("gpt-off", "openai", fake.url),
            ]
            models_on = models[:3]
            keyring.store(ak.KEY, url=ak.item_url("anthropic", fake.base), username="anthropic")
            with ak.window(app, {"anthropic": fake.base}, keyring, fault, keep, models=models_on, default="claude-a") as win:
                # A Test on the Anthropic card lists three ids the provider offers, none switched on: they exist in
                # this window only as that list, and the choices must not offer them.
                ak.open_accounts(win)
                ak.press(win, "anthropic", "Manage")
                ak.press(win, "anthropic", "Test", 1.2)
                aset.open_ai_page(win, "AI help")
                for key in ("ai_default", "ai_ask_model", "ai_panel_model"):
                    control = aset.control_of(win, key)
                    win.click_box(control["box"])
                    menu = kit.wait_for(lambda: (win.screen("model-menu") or {}).get("controls"), 3) or []
                    labels = [m.get("label") for m in menu if m.get("label")]
                    want = {"key/anthropic/claude-a", "key/xai/grok-a", "local/local-a"}
                    got = {label for label in labels if label != "Same as default"}
                    if got != want:
                        wrong.append(f"{key} offers {sorted(got)}")
                    if key != "ai_default" and "Same as default" not in labels:
                        wrong.append(f"{key} has no Same as default")
                    win.key("Escape")
                    time.sleep(0.3)
                button = aset.control_of(win, "ai_accounts", PAGE)
                win.click_box(button["box"])
                if not kit.wait_for(lambda: (win.screen(aset.SCREEN) or {}).get("page") == PAGE, 3):
                    wrong.append("the Accounts & models button did not open the page")
        g.say("AP11", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


@G.check("AP12", "reach")
def ap12(g, app, fault, keep):
    wrong = []
    with ak.window(app, None, None, fault, keep) as win:
        for words in ("accounts", "models"):
            rows = palette(win, words)
            if not rows or rows[0] != "Accounts & models…":
                wrong.append(f"palette {words!r}: {rows[:3]}")
            win.key("Escape")
            time.sleep(0.3)
        rows = palette(win, "keys")
        if "Accounts & models…" not in rows:
            wrong.append(f"palette 'keys': {rows[:5]}")
        win_rows = win.screen("palette") or {}
        entry_row = next((c for c in win_rows.get("controls", []) if c.get("label") == "Accounts & models…"), None)
        if entry_row and entry_row.get("shortcut"):
            wrong.append(f"the entry shows a shortcut {entry_row.get('shortcut')!r}")
        win.key("Escape")
        time.sleep(0.3)
        rows = palette(win, "accounts")
        win.key("Return")
        if not kit.wait_for(lambda: (win.screen(aset.SCREEN) or {}).get("page") == PAGE, 3):
            wrong.append("Enter on the palette entry did not open the page")
        win.key("Escape")
        time.sleep(0.8)
        menu = app_menu(win)
        labels = [c.get("label") for c in menu or []]
        if "Settings" not in labels or "Accounts & models…" not in labels or labels.index("Accounts & models…") != labels.index("Settings") + 1:
            wrong.append(f"app menu {labels}")
        else:
            win.click_box(next(c for c in menu if c.get("label") == "Accounts & models…")["box"])
            if not kit.wait_for(lambda: (win.screen(aset.SCREEN) or {}).get("page") == PAGE, 3):
                wrong.append("the app menu entry did not open the page")
    g.say("AP12", not wrong, "; ".join(wrong))


@G.check("AP13", "ai-features-off")
def ap13(g, app, fault, keep):
    wrong = []
    with ak.window(app, None, None, fault, keep, post_ai=True) as win:
        aset.open_settings(win)
        kit.wait_for(lambda: aset.find(win, "settings-pages", "General"), 3)
        pages = aset.labels_of(aset.controls(win), "settings-pages")
        if PAGE in pages or "AI help" in pages:
            wrong.append(f"sections {pages}")
        if (win.screen(aset.SCREEN) or {}).get("page") != "General":
            wrong.append(f"opened on {(win.screen(aset.SCREEN) or {}).get('page')!r}")
        win.key("Escape")
        time.sleep(0.5)
        if "Accounts & models…" in palette(win, "accounts"):
            wrong.append("the palette offers the page")
        win.key("Escape")
        time.sleep(0.3)
        menu = app_menu(win)
        if menu and "Accounts & models…" in [c.get("label") for c in menu]:
            wrong.append("the app menu offers the page")
        win.key("Escape")
        # AI features on again, in place: the setting row on General.
        aset.open_settings(win)
        row = kit.wait_for(lambda: aset.find(win, "row:post_ai", None, "switch"), 3) or aset.control_of(win, "post_ai")
        win.click_box(row["box"])
        time.sleep(0.8)
        pages = aset.labels_of(aset.controls(win), "settings-pages")
        if pages != SECTIONS:
            wrong.append(f"after turning AI features on: {pages}")
    g.say("AP13", not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- AP14 to AP16


def keyring_notice(win):
    """The notice that there is no keyring. The cards and the notice change together with the server's first answer, which
    a busy machine delays past the page's first drawing."""

    def text():
        return (ak.lines(win, "keyring-notice") or [{}])[0].get("text") or ""

    kit.wait_for(text, 5)
    return text()


@G.check("AP14", "no-keyring")
def ap14(g, app, fault, keep):
    work = ak.scratch("boltty-ap14-")
    wrong = []
    try:
        with kit.PrivateKeyring(secrets=False) as keyring, ak.provider(work / "p") as fake, ak.window(app, {"anthropic": fake.base}, keyring, fault, keep) as win:
            ak.open_accounts(win)
            banner = keyring_notice(win)
            if banner != NO_KEYRING:
                wrong.append(f"banner {banner!r}")
            for pid in ak.ORDER[:4]:
                card = ak.cards(win).get(pid) or {}
                labels = [c.get("label") for c in aset.controls(win) if c.get("group") == f"provider:{pid}" and str(c.get("kind")).startswith("button")]
                if card.get("state") != "Needs the system keyring" or not card.get("dead") or labels:
                    wrong.append(f"{pid}: state {card.get('state')!r}, dim {card.get('dead')}, buttons {labels}")
            # every route the window offers for typing a key: the cards offer none, the shortcuts and the palette
            # must not open one either
            win.type(ak.KEY)
            win.key("Return")
            aset.open_ai_page(win, "AI help")
            aset.open_ai_page(win, PAGE)
            # Local endpoints still work without the keyring.
            endpoint_form(win, fake.url)
            ak.press(win, "local", "Test", 1.0)
            row = (ak.lines(win, "endpoint-row") or [{}])[0]
            if not re.search(r"\d+ models", row.get("result") or row.get("state") or ""):
                wrong.append(f"the local endpoint did not list models: {row}")
            token = aset.find(win, "provider:local", "Token (optional)", "field")
            if token is not None and token.get("enabled", True):
                wrong.append("the token field is not disabled")
            found = ak.scan(win.ai_work, [ak.KEY], skip=("provider.log", "model.log"))
            if found:
                wrong.append(f"files: {found}")
            if ak.leaks(ak.record_text(win), ak.KEY):
                wrong.append("the record holds the key")
        g.say("AP14", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


@G.check("AP15", "remote-window")
def ap15(g, app, fault, keep):
    """The page in a remote window: greyed with the banner, no button to press, no ai_* operation sent to the host (the
    operations travel as JSON over the lanes, which the harness records), and nothing of this computer's key or sign-in
    on the host. This computer holds a cloud key and a ChatGPT sign-in, and the windows run on its keyring's bus.
    `harness-plant-key` is the gate's own fault: it writes the key into the host's home, which the scan must see."""
    wrong = []
    with kit.PrivateKeyring() as keyring:
        wanted = ak.protect(keyring)
        suite, remote = ak.remote_accounts(app, fault, keep, keyring)
        import gate_remote_window as rw

        try:
            latest = rw.landmark_lines(remote)
            notice = (latest.get(("remote-notice", 0)) or {}).get("text")
            want = REMOTE.format(host="gate")
            if notice != want:
                wrong.append(f"banner {notice!r}")
            cards = [v for (name, _), v in sorted(latest.items(), key=lambda kv: kv[0][1]) if name == "provider-card"]
            if [c.get("state") for c in cards] != ["Not in remote windows yet"] * 5:
                wrong.append(f"states {[c.get('state') for c in cards]}")
            for control in [c for c in rw.controls(remote, "settings") if str(c.get("group", "")).startswith("provider:")]:
                rw.click(remote, control)
                time.sleep(0.2)
            time.sleep(1.0)
            buttons = [c for c in rw.controls(remote, "settings") if str(c.get("group", "")).startswith("provider:") and str(c.get("kind")).startswith("button")]
            if buttons:
                wrong.append(f"buttons {[c.get('label') for c in buttons]}")
            if fault == "harness-plant-key":
                (Path(suite.host.home) / ".local" / "share").mkdir(parents=True, exist_ok=True)
                (Path(suite.host.home) / ".local" / "share" / "planted.txt").write_text(ak.KEY, encoding="utf-8")
            copies, ops = ak.host_copies(suite, wanted)
            if ops:
                wrong.append(f"{ops} ai_* operations reached the host")
            if copies:
                wrong.append(f"copies on the host: {copies}")
        finally:
            suite.close()
    g.say("AP15", not wrong, "; ".join(wrong))


@G.check("AP16", "light-and-widths")
def ap16(g, app, fault, keep):
    work = ak.scratch("boltty-ap16-")
    wrong = []
    try:
        with kit.PrivateKeyring() as keyring, ak.provider(work / "p") as fake, ak.oauth(work / "o") as oauth:
            keyring.store(ak.KEY, url=ak.item_url("anthropic", fake.base), username="anthropic")
            for width in (900, 390):
                with ak.window(app, {"anthropic": fake.base}, keyring, fault, keep, signin=oauth.base, extra_config="  <theme>light</theme>\n") as win:
                    win.x("windowsize", "--sync", win.wid, str(width), "760")
                    time.sleep(0.8)
                    ak.open_accounts(win)
                    panel = win.landmark_box("settings-panel") or [0, 0, width, 760]
                    manage = ak.locate(win, "anthropic", "Manage")
                    if manage is None or manage["box"][0] < panel[0] - 1 or manage["box"][0] + manage["box"][2] > panel[0] + panel[2] + 1:
                        wrong.append(f"{width}: Manage is {manage and manage['box']}, outside the panel {panel}")
                        continue
                    # The sign-in's consent dialog, over the panel: at most 440 wide and inside it.
                    chatgpt = ak.locate(win, "openai", "Continue with ChatGPT")
                    if chatgpt is None or chatgpt["box"][0] + chatgpt["box"][2] > panel[0] + panel[2] + 1:
                        wrong.append(f"{width}: Continue with ChatGPT is {chatgpt and chatgpt['box']}, outside the panel {panel}")
                        continue
                    ak.press(win, "openai", "Continue with ChatGPT")
                    if not kit.wait_for(lambda: ak.dialog(win), 4):
                        wrong.append(f"{width}: Continue with ChatGPT opened no dialog")
                    else:
                        for line in ak.lines(win, "account-dialog"):
                            x, _, w, _ = line["box"]
                            if w > 440 or x < panel[0] - 1 or x + w > panel[0] + panel[2] + 1:
                                wrong.append(f"{width}: the sign-in dialog box {line['box']} against panel {panel} (at most 440 wide)")
                        win.key("Escape")
                        kit.wait_for(lambda: not ak.dialog(win), 3)
                    ak.press(win, "anthropic", "Manage")
                    ak.press(win, "anthropic", "Remove", 0.8)
                    seen = list(aset.controls(win))
                    for item in seen:
                        x, _, w, _ = item["box"]
                        if item.get("visible", True) and (x < panel[0] - 1 or x + w > panel[0] + panel[2] + 1):
                            wrong.append(f"{width}: {item.get('label')!r} leaves the panel sideways")
                            break
                    # The Remove question is a row of the card (the mockup draws it inline), so it only has to sit inside the
                    # panel; a sign-in dialog is a dialog over the panel and is at most 440 wide.
                    for name, widest in (("provider-confirm", panel[2]),):
                        for line in ak.lines(win, name):
                            x, _, w, _ = line["box"]
                            if w > widest or x < panel[0] - 1 or x + w > panel[0] + panel[2] + 1:
                                wrong.append(f"{width}: {name} box {line['box']} against panel {panel} (at most {widest} wide)")
                    scroll = (win.landmark_lines("settings-panel").get(0) or {}).get("scroll_x")
                    if scroll:
                        wrong.append(f"{width}: the page scrolls sideways")
                    shade = (win.screen("main-window") or {}).get("theme")
                    if shade not in (None, "light"):
                        wrong.append(f"{width}: theme {shade!r}")
        g.say("AP16", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


LATE = 12000  # ms the page's key-status answer is held back (BOLTTY_GATE_STATUS_DELAY_MS)


def late_window(app, fault, keep, keyring, fake):
    return ak.window(app, {"anthropic": fake.base}, keyring, fault, keep, extra_env={"BOLTTY_GATE_STATUS_DELAY_MS": str(LATE)})


def late_wait(opened):
    """Sleeps until the held-back answer has come (LATE ms after the page opened, and a margin); False when the
    actions took so long that the answer was already in before they were done."""
    done = time.monotonic() - opened
    time.sleep(max(0.0, LATE / 1000 + 1.5 - done))
    return done < LATE / 1000 - 0.5


@G.check("AP17", "late-answer-after-save")
def ap17(g, app, fault, keep):
    """The page asks the session server for every card's key status when it opens; that answer comes late (held back
    6 s) and must not undo a key saved in the meantime: after it arrives the card is still stored, with Test."""
    work = ak.scratch("boltty-ap17-")
    wrong = []
    try:
        with kit.PrivateKeyring() as keyring, ak.provider(work / "p") as fake, late_window(app, fault, keep, keyring, fake) as win:
            opened = time.monotonic()
            ak.open_accounts(win)
            ak.save_key(win, "anthropic", ak.KEY)
            if ak.card_state(win, "anthropic") != "Key stored, not tested":
                wrong.append(f"right after the save the card says {ak.card_state(win, 'anthropic')!r}")
            if not late_wait(opened):
                wrong.append("the steps took longer than the held-back answer: nothing was tested")
            row = (ak.lines(win, "provider-key-row") or [{}])[0]
            labels = [c.get("label") for c in aset.controls(win) if c.get("group") == "provider:anthropic"]
            if ak.card_state(win, "anthropic") != "Key stored, not tested":
                wrong.append(f"after the late answer the card says {ak.card_state(win, 'anthropic')!r}")
            if "Test" not in labels or "Anthropic API key" in labels:
                wrong.append(f"after the late answer the card shows {labels}")
            if row.get("text") != "In the system keyring. Boltty cannot show it again.":
                wrong.append(f"after the late answer the key row reads {row.get('text')!r}")
            if keyring.lookup(url=ak.item_url("anthropic", fake.base), username="anthropic") != ak.KEY:
                wrong.append("the key is not in the keyring")
        g.say("AP17", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


@G.check("AP18", "late-answer-after-remove")
def ap18(g, app, fault, keep):
    """The same for Remove: a key is stored before the page opens, the page is opened a second time (its new answer,
    which says "stored", is held back), the key is removed meanwhile, and after the answer arrives the card is still
    not set up: no Test, and the item stays gone."""
    work = ak.scratch("boltty-ap18-")
    wrong = []
    try:
        with kit.PrivateKeyring() as keyring, ak.provider(work / "p") as fake:
            keyring.store(ak.KEY, url=ak.item_url("anthropic", fake.base), username="anthropic")
            with late_window(app, fault, keep, keyring, fake) as win:
                # A card shows "Not set up" until the first answer is in, so wait for it; then leave the page and come
                # back: that asks again (the new answer is held back too, and says "stored") while the card keeps
                # its state, so the key can be removed before the answer comes.
                ak.open_accounts(win)
                if not kit.wait_for(lambda: ak.button(win, "anthropic", "Manage"), LATE / 1000 + 4):
                    raise ak.Fail("the Anthropic card never showed the stored key (Manage)")
                aset.open_ai_page(win, "AI help")
                ak.open_accounts(win)
                opened = time.monotonic()
                if not ak.button(win, "anthropic", "Manage"):
                    raise ak.Fail("the card lost its state when the page was opened again")
                ak.press(win, "anthropic", "Manage")
                ak.press(win, "anthropic", "Remove", 0.8)
                ak.press(win, "anthropic", "Remove key", 0.8)
                if ak.card_state(win, "anthropic") != "Not set up":
                    wrong.append(f"right after the removal the card says {ak.card_state(win, 'anthropic')!r}")
                if not late_wait(opened):
                    wrong.append("the steps took longer than the held-back answer: nothing was tested")
                labels = [c.get("label") for c in aset.controls(win) if c.get("group") == "provider:anthropic"]
                if ak.card_state(win, "anthropic") != "Not set up":
                    wrong.append(f"after the late answer the card says {ak.card_state(win, 'anthropic')!r}")
                if "Test" in labels:
                    wrong.append(f"after the late answer the card offers {labels}")
                if keyring.lookup(url=ak.item_url("anthropic", fake.base), username="anthropic") is not None:
                    wrong.append("the item is back in the keyring")
        g.say("AP18", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


@G.check("AP19", "no-keyring-signins")
def ap19(g, app, fault, keep):
    """Without a system keyring, the keyring-notice banner matches NO_KEYRING, naming every sign-in that needs one
    (Anthropic, ChatGPT and xAI), not only ChatGPT. Fault keyring-notice-chatgpt-only."""
    work = ak.scratch("boltty-ap19-")
    wrong = []
    try:
        with (
            kit.PrivateKeyring(secrets=False) as keyring,
            ak.provider(work / "p") as fake,
            ak.window(app, {"anthropic": fake.base}, keyring, fault, keep) as win,
        ):
            ak.open_accounts(win)
            banner = keyring_notice(win)
            if banner != NO_KEYRING:
                wrong.append(f"banner {banner!r} (want {NO_KEYRING!r})")
        g.say("AP19", not wrong, "; ".join(wrong))
    finally:
        ak.remove(work, keep)


if __name__ == "__main__":
    sys.exit(G.main(sys.argv[1:]))
