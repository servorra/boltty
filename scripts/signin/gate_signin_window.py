#!/usr/bin/python3
"""Gate for the window's half of the sign-in, model name and prompt checks (designs/signin-prompts-plan.md section 11:
the dialog part of 3, 11, the window part of 12, 13, 17, 18, 20, 28 and the window part of 29).

Usage: gate_signin_window.py [--app PATH] [--fault NAME] [--only 3w,11,...] [--keep]

Each check opens a real window (scripts/ai-help/gate_ai_help.AiWindow: a private Xvfb, HOME, XDG folders, the control
record, and a private keyring) whose session server reaches fake_signin.py through the sign-in seams, with `claude` and
`grok` stand-ins first on PATH. Model ids are the stand-in's (claude-sonnet-5-5 and claude-opus-5-5 for Anthropic,
grok-4 for xAI); invented names are neutral.

The record, as the Accounts and AI help pages write it (fixed with the page's builder on 2026-12-09):
  card buttons in group provider:<id>; the sign-in row's button "Sign in" (row title "Sign in with Claude" or "Sign in
  with xAI"); signin-row {provider, title, text}; account-dialog {which: consent|waiting|device|failed, provider,
  error, code, address} with buttons in group account-dialog and the paste field (its record label is its placeholder,
  "Paste the code or the address you land on", under the label "Browser on another computer?");
  provider-confirm {provider, text, focus, removes}; provider-model-row {provider, model (full name), id, way, on};
  prompt-preview {feature, model, blocks, parts}; help-panel {model}; Ask's model chip, a chip control in group ask-input; keyring-notice,
  remote-notice; signin-url {url} (the browser's address while the control record is on).

Expected values, fixed before the build (2026-12-09):
  3w paste-dialog   Anthropic's "Sign in": the consent dialog (provider anthropic) with Cancel and "Open browser to
                    sign in"; then the waiting dialog with the paste field; Continue with the
                    field empty sets error "Paste the code or the address first." and posts nothing; the address the
                    browser landed on, typed there with Continue, closes the dialog within 8 s with one granted token
                    request, and the signin-row says "Signed in with Claude". xAI's "Sign in": consent with "Get a
                    code", then the device dialog with code WDJB-MJHT and the stand-in's https address; once the stand-in
                    approves, signin-row "Signed in with xAI". Fault paste-error-hidden.
  11 sign-out       signed in to Anthropic with signin/anthropic/claude-sonnet-5-5 switched on (and
                    key/anthropic/claude-sonnet-5-5 too): Sign out opens provider-confirm with focus "Keep it" and
                    removes exactly the signin/anthropic/ entries config.xml then holds (claude-sonnet-5-5's among them); Keep it changes neither the keyring nor
                    config.xml; Sign out and its Sign out: the record is gone from the keyring, config.xml has no
                    signin/anthropic entry and still has the key/ one, and no `claude` or `grok` was started. Fault
                    signout-asks-nothing.
  12w no-keyring    a bus with no Secret Service: the Anthropic and xAI cards are off with a reason (provider-card `dead`
                    not empty) and offer no enabled "Sign in"; keyring-notice holds text; nothing reaches the stand-in.
                    Fault signin-card-alive-without-keyring (the server's signin-without-keyring is gate_signin.py's 12).
  13 remote         in a remote window's Accounts page, neither card offers an enabled "Sign in" (a card without one is
                    off with a reason) and remote-notice holds text; the stand-in got no request. Fault
                    signin-remote-enabled.
  17 two-rows       a key and a sign-in for Anthropic and both routes of claude-sonnet-5-5 in the config: the card has two
                    provider-model-rows for it, models key/anthropic/claude-sonnet-5-5 (way key) and
                    signin/anthropic/claude-sonnet-5-5 (way signin), each with its own switch labelled "<model> in
                    Boltty's model lists"; no control of the card is labelled "Key" or "Sign-in". After the key's first
                    Test (which switches its models on) the lists are set to 31 other models: switching on the key row
                    gives 32 and the sign-in row's switch then stays off with a provider-alert naming 32. Fault model-rows-merged.
  18 full-names     the full names show in: the card rows (17), the Settings > AI help model menu (each choice's label
                    starts with its full name), Ask's chip (the chip control of group ask-input, in Ask, labelled with the Ask model's full name), the
                    help panel's model, and the preview's model. Fault chip-short-name.
  20 remove-key     with a key and a sign-in for Anthropic and both routes on: Remove opens provider-confirm whose removes
                    is exactly ["key/anthropic/claude-sonnet-5-5"]; Keep it changes nothing; Remove key: config.xml keeps
                    the signin/ entry and has no key/anthropic one. Fault key-removal-takes-signin.
  28 preview        Settings > AI help's prompt-preview for Ask over key/anthropic/claude-sonnet-5-5, with a global and a
                    provider prompt set, has `blocks` equal to the system blocks the stand-in then receives for an Ask
                    with that model (the text of each `system` block). Fault preview-own-composer.
  28b preview-level Settings > AI help's Preview shows the prompt of the level chosen: Help panel shows feature "panel"
                    with the panel prompt; Ask shows feature "ask" with the Ask prompt (never the panel prompt, even
                    after clicking "Help panel" in the preview tray); Global shows feature "ask" with the global prompt
                    (never the panel prompt, even after clicking "Help panel" in the preview tray). Fault
                    preview-panel-sticky.
  29w rows          Settings > AI help has rows ai_default_prompt, ai_system_prompt, ai_ask_prompt, ai_panel_prompt,
                    ai_compact_at, ai_compact_keep_tokens, ai_auto_compact, ai_retry_max, ai_conversation_days; with
                    every prompt set, "Reset page to defaults" leaves ai_ask_prompt, ai_panel_prompt, the provider
                    prompt and the model's prompt in config.xml; the global prompt's own Reset (its row's "Reset to
                    default") removes ai_system_prompt. Fault page-reset-clears-prompts.
"""

import json
import sys
import time
import xml.etree.ElementTree as ET
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import signin_kit as sk

sys.path.insert(0, str(HERE.parent / "accounts"))
import accounts_kit as ak
import gate_ai_settings as aset

kit = sk.kit
FAULTS = {
    "paste-error-hidden": ["3w"],
    "signout-asks-nothing": ["11"],
    "signin-card-alive-without-keyring": ["12w"],
    "signin-remote-enabled": ["13"],
    "model-rows-merged": ["17"],
    "chip-short-name": ["18"],
    "key-removal-takes-signin": ["20"],
    "preview-own-composer": ["28"],
    "preview-panel-sticky": ["28b"],
    "page-reset-clears-prompts": ["29w"],
}
G = sk.Gate("gate-signin-window", FAULTS)
KEY_ROW, SIGNIN_ROW = "key/anthropic/claude-sonnet-5-5", "signin/anthropic/claude-sonnet-5-5"
PASTE_FIELD = "Paste the code or the address you land on"  # the field's label in the record (its placeholder)


class Rig:
    """A stand-in, a keyring (with or without the Secret Service) and a window pointed at both."""

    def __init__(
        self,
        app,
        fault,
        keep,
        models=(),
        default=None,
        ask=None,
        panel=None,
        settings=None,
        extra_config="",
        secrets=True,
        key=False,
    ):
        self.args = {"app": app, "fault": fault, "keep": keep}
        self.models, self.default, self.ask, self.panel = list(models), default, ask, panel
        self.settings, self.extra_config, self.secrets, self.key = settings, extra_config, secrets, key

    def __enter__(self):
        self.work = sk.scratch("boltty-sgnw-")
        self.keyring = kit.PrivateKeyring(secrets=self.secrets).__enter__()
        self.fake = sk.Fake(self.work / "fake").__enter__()
        if not self.models:
            # A config always names a model it lists: one local model at the stand-in, so the file is never refused.
            self.models = [sk.local_entry("qwen3-coder", self.fake)]
        if self.key:
            sk.store_key(self.keyring, "anthropic", self.fake)
        bin_dir, self.started_log = sk.stand_ins(self.work / "stand-ins")
        cards = {
            "anthropic": self.fake.base,
            "openai": self.fake.base + "/v1",
            "xai": self.fake.base + "/v1",
            "google": self.fake.base + "/v1",
        }
        env = {
            **self.fake.seams(sk.free_port()),
            "BOLTTY_GATE_PROVIDER_URLS": json.dumps(cards),
            "PATH": f"{bin_dir}:{kit.FIXED_PATH}",
        }
        self.window = kit.AiWindow(
            self.args["app"],
            fault=self.args["fault"],
            keep=self.args["keep"],
            models=self.models,
            default=self.default or (self.models[0]["name"] if self.models else kit.LOCAL),
            ask=self.ask,
            panel=self.panel,
            settings=self.settings,
            keyring=self.keyring,
            extra_config=self.extra_config,
            extra_env=env,
        )
        self.win = self.window.__enter__()
        return self

    def started(self):
        return self.started_log.read_text().splitlines() if self.started_log.exists() else []

    def __exit__(self, *exc):
        for part in (self.window, self.fake, self.keyring):
            try:
                part.__exit__(None, None, None)
            except Exception as problem:  # noqa: BLE001  (tidying goes on with the next part)
                print(f"note: closing {type(part).__name__}: {problem!r}", file=sys.stderr)
        sk.remove_folder(self.work, self.args["keep"])
        return False


def entries(fake):
    return [sk.key_entry("anthropic", "claude-sonnet-5-5", fake), sk.signin_entry("anthropic", "claude-sonnet-5-5")]


def dialog(win):
    return ak.dialog(win) or {}


def wait_dialog(win, which, seconds=4):
    return kit.wait_for(lambda: dialog(win).get("which") == which and dialog(win), seconds)


def dialog_labels(win):
    return [c.get("label") for c in aset.controls(win) if c.get("group") == "account-dialog"]


def dlg_press(win, label, wait=0.5):
    control = kit.wait_for(lambda: aset.find(win, "account-dialog", label), 3)
    if control is None:
        raise sk.Fail(f"no {label!r} in the dialog (it has {dialog_labels(win)})")
    win.click_box(control["box"])
    time.sleep(wait)


def open_card(win, provider):
    """Opens a provider's card: "Manage" on a set-up card, "Set up" on one that is not; the sign-in row is inside."""
    ak.open_accounts(win)
    if not (ak.cards(win).get(provider) or {}).get("open"):
        for label in ("Manage", "Set up"):
            if ak.button(win, provider, label):
                ak.press(win, provider, label)
                break


def signin_rows(win):
    return {line.get("provider"): line for line in ak.lines(win, "signin-row")}


def consent(win, provider):
    open_card(win, provider)
    ak.press(win, provider, "Sign in")
    got = wait_dialog(win, "consent")
    if not got or got.get("provider") != provider:
        raise sk.Fail(f"no consent dialog for {provider} after Sign in: {dialog(win)}")
    return got


def sign_in_window(rig):
    """Anthropic's sign-in through the window, the gate playing the browser; returns the location it landed on."""
    consent(rig.win, "anthropic")
    dlg_press(rig.win, "Open browser to sign in")
    if not wait_dialog(rig.win, "waiting"):
        raise sk.Fail(f"no waiting dialog: {dialog(rig.win)}")
    url = kit.wait_for(lambda: (ak.lines(rig.win, "signin-url") or [{}])[-1].get("url"), 4)
    if not url:
        raise sk.Fail("no signin-url landmark")
    _, location = sk.get(url)
    return location


def type_paste(win, text):
    field = kit.wait_for(lambda: aset.find(win, "account-dialog", PASTE_FIELD, "field"), 3)
    if field is None:
        raise sk.Fail(f"no {PASTE_FIELD!r} field (the dialog has {dialog_labels(win)})")
    win.click_box(field["box"])
    win.key("ctrl+a")
    if text:
        win.type(text)
    else:
        win.key("BackSpace")
    time.sleep(0.2)


def config_root(win):
    return ET.fromstring(Path(win.config_path).read_text(encoding="utf-8"))


def entry_names(win):
    return [e.findtext("name") for e in config_root(win).iter("ai_model")]


@G.check("3w", "paste-dialog")
def c3w(g, app, fault, keep):
    wrong = []
    with Rig(app, fault, keep) as rig:
        consent(rig.win, "anthropic")
        for label in ("Cancel", "Open browser to sign in"):
            if label not in dialog_labels(rig.win):
                wrong.append(f"the consent dialog lacks {label!r}: {dialog_labels(rig.win)}")
        dlg_press(rig.win, "Open browser to sign in")
        if not wait_dialog(rig.win, "waiting"):
            raise sk.Fail(f"no waiting dialog: {dialog(rig.win)}")
        url = kit.wait_for(lambda: (ak.lines(rig.win, "signin-url") or [{}])[-1].get("url"), 4)
        _, location = sk.get(url)
        type_paste(rig.win, "")
        dlg_press(rig.win, "Continue")
        if dialog(rig.win).get("error") != "Paste the code or the address first.":
            wrong.append(f"an empty Continue: error {dialog(rig.win).get('error')!r}")
        if rig.fake.requests("/v1/oauth/token"):
            wrong.append("an empty Continue posted a token request")
        type_paste(rig.win, location)
        dlg_press(rig.win, "Continue")
        if not kit.wait_for(lambda: dialog(rig.win) == {}, 8):
            wrong.append(f"the dialog stayed after the pasted address: {dialog(rig.win)}")
        granted = [r for r in rig.fake.requests("/v1/oauth/token") if r["outcome"] == "granted"]
        if len(granted) != 1:
            wrong.append(f"{len(granted)} granted token requests, want 1")
        if not kit.wait_for(
            lambda: (signin_rows(rig.win).get("anthropic") or {}).get("title") == "Signed in with Claude", 5
        ):
            wrong.append(f"signin-row {signin_rows(rig.win).get('anthropic')}")
        rig.fake.scenario("pending-1")
        consent(rig.win, "xai")
        if "Get a code" not in dialog_labels(rig.win):
            wrong.append(f"xAI's consent lacks 'Get a code': {dialog_labels(rig.win)}")
        dlg_press(rig.win, "Get a code")
        device = wait_dialog(rig.win, "device") or {}
        if device.get("code") != "WDJB-MJHT" or not str(device.get("address", "")).startswith(
            "https://accounts.x.example/device"
        ):
            wrong.append(f"the device dialog: code {device.get('code')!r} address {device.get('address')!r}")
        if not kit.wait_for(lambda: (signin_rows(rig.win).get("xai") or {}).get("title") == "Signed in with xAI", 10):
            wrong.append(f"xAI's signin-row {signin_rows(rig.win).get('xai')}")
        if rig.started():
            wrong.append(f"a stand-in was started: {rig.started()}")
    g.say("3w", wrong)


def confirm(win, provider):
    found = [c for c in ak.lines(win, "provider-confirm") if c.get("provider") == provider]
    return found[0] if found else {}


@G.check("11", "sign-out")
def c11(g, app, fault, keep):
    wrong = []
    with Rig(app, fault, keep, models=[], key=True) as rig:
        location = sign_in_window(rig)
        try:
            sk.get(location)
        except OSError:
            pass
        kit.wait_for(lambda: dialog(rig.win) == {}, 8)
        # Both rows switched on, as a person would after signing in: written through ai_models_set's config path.
        for label in (f"{KEY_ROW} in Boltty's model lists", f"{SIGNIN_ROW} in Boltty's model lists"):
            control = kit.wait_for(
                lambda label=label: next((c for c in aset.controls(rig.win) if c.get("label") == label), None), 5
            )
            if control is None:
                ak.press(rig.win, "anthropic", "Test", 1.5)
                control = kit.wait_for(
                    lambda label=label: next((c for c in aset.controls(rig.win) if c.get("label") == label), None), 5
                )
            if control is None:
                raise sk.Fail(f"no switch {label!r}")
            if not control.get("on") and not control.get("checked"):
                rig.win.click_box(control["box"])
                time.sleep(0.6)
        before_items, before_config = sk.record(rig.keyring, "anthropic"), Path(rig.win.config_path).read_text()
        ak.press(rig.win, "anthropic", "Sign out")
        question = confirm(rig.win, "anthropic")
        signin_on = sorted(n for n in entry_names(rig.win) if n.startswith("signin/anthropic/"))
        if SIGNIN_ROW not in signin_on:
            wrong.append(f"{SIGNIN_ROW} was not on before Sign out: {entry_names(rig.win)}")
        if question.get("focus") != "Keep it" or sorted(question.get("removes") or []) != signin_on:
            wrong.append(
                f"the question: focus {question.get('focus')!r}, removes {question.get('removes')!r}, on {signin_on}"
            )
        ak.press(rig.win, "anthropic", "Keep it")
        if (
            sk.record(rig.keyring, "anthropic") != before_items
            or Path(rig.win.config_path).read_text() != before_config
        ):
            wrong.append("Keep it changed the keyring or config.xml")
        ak.press(rig.win, "anthropic", "Sign out")
        ak.press(rig.win, "anthropic", "Sign out", 1.0)
        if sk.record(rig.keyring, "anthropic") is not None:
            wrong.append("the sign-in record is still in the keyring")
        names = entry_names(rig.win)
        if SIGNIN_ROW in names or KEY_ROW not in names:
            wrong.append(f"config.xml's entries after Sign out: {names}")
        if rig.started():
            wrong.append(f"a stand-in was started: {rig.started()}")
    g.say("11", wrong)


def signin_buttons(win):
    found = {}
    for provider in ("anthropic", "xai"):
        found[provider] = ak.button(win, provider, "Sign in")
    return found


@G.check("12w", "no-keyring")
def c12w(g, app, fault, keep):
    wrong = []
    with Rig(app, fault, keep, secrets=False) as rig:
        ak.open_accounts(rig.win)
        for provider in ("anthropic", "xai"):
            # A card says "Not set up" until the server's first answer about the keyring.
            kit.wait_for(lambda provider=provider: (ak.cards(rig.win).get(provider) or {}).get("dead"), 5)
            card = ak.cards(rig.win).get(provider) or {}
            if not card.get("dead"):
                wrong.append(f"{provider}'s card is not off: {card.get('state')!r}")
            button = ak.button(rig.win, provider, "Sign in")
            if button is not None and button.get("enabled") is not False:
                wrong.append(f"{provider}'s Sign in is enabled")
        if not (ak.lines(rig.win, "keyring-notice") or [{}])[0].get("text"):
            wrong.append("no keyring-notice text")
        if rig.fake.requests():
            wrong.append(f"the stand-in got {len(rig.fake.requests())} request(s)")
    g.say("12w", wrong)


@G.check("13", "remote")
def c13(g, app, fault, keep):
    wrong = []
    work = sk.scratch("boltty-sgnw13-")
    try:
        with kit.PrivateKeyring() as keyring, sk.Fake(work / "fake") as fake:
            suite, remote = ak.remote_accounts(app, fault, keep, keyring)
            import gate_remote_window as rw

            try:
                for provider in ("anthropic", "xai"):

                    def card_controls(provider=provider):
                        return [c for c in rw.controls(remote, "settings") if c.get("group") == f"provider:{provider}"]

                    if not any(c.get("label") == "Sign in" for c in card_controls()):
                        opener = next((c for c in card_controls() if c.get("label") in ("Manage", "Set up")), None)
                        if opener is not None:
                            rw.click(remote, opener)
                            time.sleep(0.8)
                    button = next((c for c in card_controls() if c.get("label") == "Sign in"), None)
                    card = next(
                        (
                            line
                            for (name, _), line in rw.landmark_lines(remote).items()
                            if name == "provider-card" and line.get("provider") == provider
                        ),
                        {},
                    )
                    if button is not None and button.get("enabled") is not False:
                        wrong.append(f"{provider}'s Sign in is enabled in a remote window")
                    if button is None and not card.get("dead"):
                        wrong.append(
                            f"{provider}'s card in a remote window: no Sign in and not off ({card.get('state')!r})"
                        )
                notice = [
                    line
                    for (name, _), line in rw.landmark_lines(remote).items()
                    if name == "remote-notice" and any((line.get("box") or [0, 0, 0, 0])[2:])
                ]
                if not notice or not notice[0].get("text"):
                    wrong.append("no remote-notice text")
                if fake.requests():
                    wrong.append("the stand-in got a request")
            finally:
                suite.close()
    finally:
        sk.remove_folder(work, keep)
    g.say("13", wrong)


def model_rows(win, provider):
    return [r for r in ak.lines(win, "provider-model-row") if r.get("provider") == provider]


def settled_switch(win, name):
    """A model row's switch, brought into view and read again once the page has stopped moving: a record line written
    during the scroll can hold the place the row had before it."""
    label = f"{name} in Boltty's model lists"
    if ak.reveal(win, "anthropic", label) is None:
        return None
    time.sleep(0.8)
    control = ak.locate(win, "anthropic", label)
    return control if control is not None and control.get("visible", True) else ak.reveal(win, "anthropic", label)


@G.check("17", "two-rows")
def c17(g, app, fault, keep):
    wrong = []
    with Rig(app, fault, keep, key=True) as rig:
        sign_in_window_and_finish(rig)
        # A key's first Test switches its models on; then the lists are set to 31 other models, so both rows of
        # claude-sonnet-5-5 are shown off with one place left under the cap of 32.
        open_card(rig.win, "anthropic")
        ak.press(rig.win, "anthropic", "Test", 1.5)
        others = [sk.local_entry(f"filler-{n:02d}", rig.fake) for n in range(31)]
        write_models(rig, others, others[0]["name"])
        rows = {}
        for name in (KEY_ROW, SIGNIN_ROW):
            # A row's landmark is written while it is in view: bring its switch there first.
            if ak.reveal(rig.win, "anthropic", f"{name} in Boltty's model lists") is None:
                wrong.append(f"no switch for {name}")
            rows.update({r.get("model"): r for r in model_rows(rig.win, "anthropic")})
        for name, way in ((KEY_ROW, "key"), (SIGNIN_ROW, "signin")):
            if (rows.get(name) or {}).get("way") != way:
                wrong.append(f"row {name}: {rows.get(name)}")
        group = [c for c in aset.controls(rig.win) if c.get("group") == "provider:anthropic"]
        if any(c.get("label") in ("Key", "Sign-in") for c in group):
            wrong.append("a Key | Sign-in control is on the card")
        # One click at a time: switching a row on adds its window and prompt rows under it, so the page moves; each
        # switch is found afresh once the previous click has reached config.xml.
        switch = settled_switch(rig.win, KEY_ROW)
        if switch is not None:
            rig.win.click_box(switch["box"])
            if not kit.wait_for(lambda: KEY_ROW in entry_names(rig.win), 5):
                wrong.append("the key row's switch did not put it in the lists")
            time.sleep(1.0)
        switch = settled_switch(rig.win, SIGNIN_ROW)
        if switch is not None:
            rig.win.click_box(switch["box"])
            time.sleep(1.5)
        names = entry_names(rig.win)
        if KEY_ROW not in names or SIGNIN_ROW in names:
            wrong.append(
                f"at the cap: entries {len(names)}, key row {KEY_ROW in names}, sign-in row {SIGNIN_ROW in names}"
            )
        if "32" not in str(ak.alert(rig.win, "anthropic") or ""):
            wrong.append(f"the cap message: {ak.alert(rig.win, 'anthropic')!r}")
    g.say("17", wrong)


def sign_in_window_and_finish(rig):
    location = sign_in_window(rig)
    try:
        sk.get(location)
    except OSError:
        pass
    if not kit.wait_for(lambda: dialog(rig.win) == {}, 8):
        raise sk.Fail(f"the sign-in did not finish: {dialog(rig.win)}")


def write_models(rig, models, default):
    """Replaces the window's ai_models in config.xml (the window applies a changed file live)."""
    path = Path(rig.win.config_path)
    root = ET.fromstring(path.read_text(encoding="utf-8"))
    for tag in ("ai_models", "ai_default"):
        for old in root.findall(tag):
            root.remove(old)
    xml = kit.ai_config_xml(models, default)
    for element in ET.fromstring(f"<x>{xml}</x>"):
        root.append(element)
    path.write_text(ET.tostring(root, encoding="unicode"), encoding="utf-8")
    time.sleep(2)


def open_preview(win):
    """Opens the prompt preview from the global prompt's Preview button on Settings > AI help (the preview of Ask with
    the model Ask uses); returns its landmark line."""
    button = aset.scroll_to(win, lambda: aset.find(win, "row:ai_prompt", "Preview"))
    win.click_box(button["box"])
    line = kit.wait_for(lambda: (ak.lines(win, "prompt-preview") or [None])[0], 3)
    if line is None:
        raise sk.Fail("Preview opened no prompt-preview")
    return line


@G.check("18", "full-names")
def c18(g, app, fault, keep):
    wrong = []
    with Rig(app, fault, keep, key=True) as rig:
        sign_in_window_and_finish(rig)
        write_models(rig, entries(rig.fake), KEY_ROW)
        aset.open_ai_page(rig.win)
        preview = open_preview(rig.win)
        if preview.get("model") != KEY_ROW:
            wrong.append(f"the preview's model {preview.get('model')!r}")
        close = aset.find(rig.win, "prompt-preview", "Close")
        if close is not None:
            rig.win.click_box(close["box"])
            time.sleep(0.4)
        control = aset.control_of(rig.win, "ai_ask_model")
        rig.win.click_box(control["box"])
        menu = (
            kit.wait_for(
                lambda: [str(c.get("label")) for c in (rig.win.screen("model-menu") or {}).get("controls", [])], 3
            )
            or []
        )
        for name in (KEY_ROW, SIGNIN_ROW):
            if not any(label.startswith(name) for label in menu):
                wrong.append(f"the model menu lacks {name}: {menu}")
        rig.win.key("Escape")
        time.sleep(0.3)
        if aset.settings_open(rig.win):
            rig.win.key("Escape")
        time.sleep(0.5)
        # Ask's model chip: a chip control in group ask-input, drawn while the input is in Ask (Ctrl+Shift+K).
        rig.win.key("ctrl+shift+k")

        def ask_chips():
            screen = rig.win.screen("main-window") or {}
            return [
                str(c.get("label"))
                for c in screen.get("controls", [])
                if c.get("group") == "ask-input" and c.get("kind") == "chip"
            ]

        if not kit.wait_for(lambda: KEY_ROW in ask_chips(), 3):
            wrong.append(f"Ask's chip shows {ask_chips()}, want {KEY_ROW}")
        rig.win.key("Escape")
        rig.win.key("ctrl+shift+h")
        panel = kit.wait_for(lambda: (ak.lines(rig.win, "help-panel") or [{}])[0].get("model"), 3)
        if panel != KEY_ROW:
            wrong.append(f"the help panel's model {panel!r}")
    g.say("18", wrong)


@G.check("20", "remove-key")
def c20(g, app, fault, keep):
    wrong = []
    with Rig(app, fault, keep, key=True) as rig:
        sign_in_window_and_finish(rig)
        write_models(rig, entries(rig.fake), KEY_ROW)
        open_card(rig.win, "anthropic")
        before = Path(rig.win.config_path).read_text()
        ak.press(rig.win, "anthropic", "Remove")
        question = confirm(rig.win, "anthropic")
        if question.get("removes") != [KEY_ROW]:
            wrong.append(f"Remove's question removes {question.get('removes')!r}")
        ak.press(rig.win, "anthropic", "Keep it")
        if Path(rig.win.config_path).read_text() != before:
            wrong.append("Keep it changed config.xml")
        ak.press(rig.win, "anthropic", "Remove")
        ak.press(rig.win, "anthropic", "Remove key", 1.0)
        names = entry_names(rig.win)
        if KEY_ROW in names or SIGNIN_ROW not in names:
            wrong.append(f"entries after Remove key: {names}")
    g.say("20", wrong)


PROMPTS_XML = (
    "  <ai_system_prompt>Global words here.</ai_system_prompt>\n"
    "  <ai_provider_prompts>\n    <anthropic><prompt>Provider words here.</prompt><mode>add</mode></anthropic>\n"
    "  </ai_provider_prompts>\n"
)


@G.check("28", "preview")
def c28(g, app, fault, keep):
    wrong = []
    with Rig(app, fault, keep, key=True) as rig:
        write_models(rig, entries(rig.fake), KEY_ROW)
        path = Path(rig.win.config_path)
        path.write_text(path.read_text().replace("</boltty>", PROMPTS_XML + "</boltty>"), encoding="utf-8")
        time.sleep(2)
        aset.open_ai_page(rig.win)
        preview = open_preview(rig.win).get("blocks")
        if aset.settings_open(rig.win):
            rig.win.key("Escape")
        time.sleep(0.5)
        tab = rig.win.owner.call(1, "open_tab", rows=24, cols=80, allow_agent=False)["tab_id"]
        sk.ask(rig.win.owner, tab, "hello", model=KEY_ROW)
        sent = rig.fake.requests("/v1/messages")
        system = (sent[-1]["body"] or {}).get("system") if sent else None
        texts = [system] if isinstance(system, str) else [b.get("text") for b in system or []]
        if not preview or texts != preview:
            wrong.append(
                f"preview blocks {[str(b)[:50] for b in preview or []]} vs sent {[str(t)[:50] for t in texts]}"
            )
        if "Global words here." not in json.dumps(texts):
            wrong.append("the global prompt is not in what was sent (the prompts did not apply)")
    g.say("28", wrong)


def preview_buttons(win):
    """The three Preview buttons in group row:ai_prompt (Global, Ask, Help panel), ordered by id."""
    return sorted(
        (
            c
            for c in aset.controls(win)
            if c.get("group") == "row:ai_prompt" and c.get("label") == "Preview"
        ),
        key=lambda c: c.get("id", 0),
    )


def open_prompt_preview(win, index):
    """Scrolls to the `index`-th Preview button in row:ai_prompt (0 Global, 1 Ask, 2 Help panel) and opens it."""
    button = aset.scroll_to(
        win,
        lambda: (
            buttons[index]
            if len(buttons := preview_buttons(win)) > index and buttons[index].get("visible", True) is not False
            else None
        ),
    )
    win.click_box(button["box"])
    line = kit.wait_for(lambda: (ak.lines(win, "prompt-preview") or [None])[0], 3)
    if line is None:
        raise sk.Fail(f"Preview[{index}] opened no prompt-preview")
    return line


def close_prompt_preview(win):
    close = aset.find(win, "prompt-preview", "Close")
    if close is not None:
        win.click_box(close["box"])
        time.sleep(0.4)


@G.check("28b", "preview-level")
def c28b(g, app, fault, keep):
    wrong = []
    settings = {"ai_ask_prompt": "Ask words here.", "ai_panel_prompt": "Panel words here."}
    with Rig(app, fault, keep, key=True, settings=settings, extra_config=PROMPTS_XML) as rig:
        write_models(rig, entries(rig.fake), KEY_ROW)
        aset.open_ai_page(rig.win)
        # Help panel row (index 2): shows feature "panel" and the panel prompt.
        line = open_prompt_preview(rig.win, 2)
        text = line.get("text") or ""
        if line.get("feature") != "panel" or "Panel words here." not in text:
            wrong.append(f"panel preview: feature={line.get('feature')!r}, has_panel={'Panel words here.' in text}")
        close_prompt_preview(rig.win)
        # Ask row (index 1): shows feature "ask" with Ask's prompt, never the panel's even after clicking "Help panel".
        line = open_prompt_preview(rig.win, 1)
        text = line.get("text") or ""
        if line.get("feature") != "ask" or "Ask words here." not in text or "Panel words here." in text:
            wrong.append(f"ask preview open: feature={line.get('feature')!r}")
        panel_btn = aset.find(rig.win, "prompt-preview", "Help panel")
        if panel_btn is not None:
            rig.win.click_box(panel_btn["box"])
            time.sleep(0.4)
        after = (ak.lines(rig.win, "prompt-preview") or [{}])[0]
        if after.get("feature") != "ask" or "Panel words here." in (after.get("text") or ""):
            wrong.append(f"ask preview after Help panel click: feature={after.get('feature')!r}")
        close_prompt_preview(rig.win)
        # Global row (index 0): shows feature "ask" with the global prompt, never the panel's.
        line = open_prompt_preview(rig.win, 0)
        text = line.get("text") or ""
        if line.get("feature") != "ask" or "Global words here." not in text or "Panel words here." in text:
            wrong.append(f"global preview open: feature={line.get('feature')!r}")
        panel_btn = aset.find(rig.win, "prompt-preview", "Help panel")
        if panel_btn is not None:
            rig.win.click_box(panel_btn["box"])
            time.sleep(0.4)
        after = (ak.lines(rig.win, "prompt-preview") or [{}])[0]
        if after.get("feature") != "ask" or "Panel words here." in (after.get("text") or ""):
            wrong.append(f"global preview after Help panel click: feature={after.get('feature')!r}")
        close_prompt_preview(rig.win)
    g.say("28b", wrong)


ROWS_29 = [
    "ai_default_prompt",
    "ai_system_prompt",
    "ai_ask_prompt",
    "ai_panel_prompt",
    "ai_compact_at",
    "ai_compact_keep_tokens",
    "ai_auto_compact",
    "ai_retry_max",
    "ai_conversation_days",
]


@G.check("29w", "rows")
def c29w(g, app, fault, keep):
    wrong = []
    settings = {"ai_ask_prompt": "Ask words.", "ai_panel_prompt": "Panel words."}
    with Rig(app, fault, keep, key=True, settings=settings, extra_config=PROMPTS_XML) as rig:
        write_models(rig, [dict(entries(rig.fake)[0], prompt="Model words.")], KEY_ROW)
        aset.open_ai_page(rig.win)
        press_page_reset(rig.win)
        for key in ROWS_29:
            try:
                aset.scroll_to(rig.win, lambda key=key: aset.rows(rig.win).get(key))
            except sk.Fail:
                wrong.append(f"no row {key}")
        text = Path(rig.win.config_path).read_text()
        for kept in ("Ask words.", "Panel words.", "Provider words here.", "Model words."):
            if kept not in text:
                wrong.append(f"the page reset took out {kept!r}")
        path = Path(rig.win.config_path)
        if "ai_system_prompt>" not in path.read_text():
            path.write_text(
                path.read_text().replace(
                    "</boltty>", "  <ai_system_prompt>Global words here.</ai_system_prompt>\n</boltty>"
                )
            )
            time.sleep(2)
        aset.press(rig.win, "ai_system_prompt", "Reset to default")
        time.sleep(1)
        if "<ai_system_prompt>" in path.read_text():
            wrong.append("the global prompt's Reset left ai_system_prompt in config.xml")
    g.say("29w", wrong)


def press_page_reset(win):
    # The page's title bar holds it while a row of the page is changed (Settings > every page).
    button = kit.wait_for(lambda: aset.find(win, "settings-page", "Reset page to defaults"), 3)
    if button is None:
        raise sk.Fail("no Reset page to defaults in the AI help page's title bar")
    win.click_box(button["box"])
    time.sleep(0.6)
    sure = kit.wait_for(
        lambda: next(
            (c for c in (win.screen("reset-confirm") or {}).get("controls", []) if c.get("label") == "Reset page"), None
        ),
        3,
    )
    if sure:
        win.click_box(sure["box"])
    time.sleep(1)


if __name__ == "__main__":
    sys.exit(G.main(sys.argv[1:]))
