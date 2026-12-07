"""What the Accounts & models gates share (designs/gates-accounts.md): the fake provider, a window with the page's test
seams, the page's record contract, the keyring's items, a scan for leaked secrets, and the check runner.

The window and the keyring come from the AI help kit (scripts/ai-help/gate_ai_help.py) and its Settings helpers
(gate_ai_settings.py); nothing of theirs is changed. Test seams (honoured by the build only while the control record is
on, designs/gates-accounts.md section 1):

  BOLTTY_GATE_PROVIDER_URLS   JSON {"anthropic": url, "openai": url, "xai": url, "google": url}: the cards' addresses
  BOLTTY_GATE_OPENAI_BASE     JSON {"authorize": url, "token": url, "api": url, "jwks": url, "issuer": url}: the ChatGPT sign-in
  the control record's `signin-url` landmark (field `url`): the URL the browser would have been sent to

The page's record contract is section 7 of the design: landmarks provider-card (provider, state, dot, open, dead),
provider-alert (provider, text), provider-confirm (provider, text), provider-key-row (provider, stored, masked, own),
provider-model-row (provider, model, on, default, way), endpoint-row (index, kind, url, token, state, result),
page-note, keyring-notice, remote-notice (text), account-dialog (which, text), signin-url (url); controls are in the
group `provider:<id>` (`account-dialog` for the dialogs).
"""

import json
import os
import re
import secrets
import shutil
import subprocess
import sys
import tempfile
import time
import traceback
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(REPO / "scripts/ai-help"))
sys.path.insert(0, str(REPO / "scripts/side-tabs"))
import gate_ai_help as kit
import gate_ai_settings as aset

Fail = kit.Fail
PYTHON = "/usr/bin/python3"
KEY = "acct-fixture-key-Q7w2E9r4T6y8U1i3O5p0A2s4D6f8"
KEY2 = "acct-second-key-Z1x3C5v7B9n2M4l6K8j0H2g4F6d8"
LEGACY_KEY = "acct-legacy-key-L3k5J7h9G1f2D4s6A8p0O2i4U6y8"
EM = {"anthropic": "Anthropic", "openai": "OpenAI", "xai": "xAI", "google": "Google", "local": "Local endpoints"}
PROVIDERS = {
    "anthropic": {"name": "Anthropic", "url": "https://api.anthropic.com", "protocol": "anthropic", "where": "the Claude Console"},
    "openai": {"name": "OpenAI", "url": "https://api.openai.com/v1", "protocol": "openai", "where": "OpenAI's API dashboard"},
    "xai": {"name": "xAI", "url": "https://api.x.ai/v1", "protocol": "openai", "where": "the xAI console"},
    "google": {
        "name": "Google",
        "url": "https://generativelanguage.googleapis.com/v1beta/openai/",
        "protocol": "openai",
        "where": "Google AI Studio",
    },
}
ORDER = ["anthropic", "openai", "xai", "google", "local"]
SUBS = ["Claude models", "GPT models", "Grok models", "Gemini models", "LM Studio, Ollama, others"]
FAKE_IDS = ["qwen3-coder-30b-a3b", "gpt-oss-20b", "gemma-3-12b-it"]


def leaks(text, secret, window=8):
    """Whether `text` holds `window` consecutive characters of `secret`."""
    return any(secret[i : i + window] in text for i in range(len(secret) - window + 1))


def scan(folder, secrets, skip=()):
    """The files under `folder` (names containing none of `skip`) that hold 8 consecutive characters of any secret."""
    found = []
    for path in Path(folder).rglob("*"):
        if not path.is_file() or any(part in str(path) for part in skip):
            continue
        try:
            text = path.read_bytes().decode("utf-8", "replace")
        except OSError:
            continue
        for secret in secrets:
            if leaks(text, secret):
                found.append(f"{path.name} holds {secret[:6]}...")
    return found


# ---------------------------------------------------------------- the fake provider and the fake sign-in


class Fake:
    """fake_provider.py or fake_oauth_server.py on a free port with its log and scenario file."""

    def __init__(self, script, folder, extra=()):
        self.script, self.folder, self.extra = script, Path(folder), list(extra)
        self.proc = self.port = None

    def __enter__(self):
        self.folder.mkdir(parents=True, exist_ok=True)
        self.scenario_file = self.folder / "scenario"
        self.log = kit.ModelLog(self.folder / "provider.log")
        port_file = self.folder / "port"
        port_file.unlink(missing_ok=True)
        self.proc = subprocess.Popen(
            [PYTHON, str(HERE / self.script), "--log", str(self.log.path), "--port-file", str(port_file), "--scenario-file", str(self.scenario_file), *self.extra],
            env={"PATH": kit.FIXED_PATH},
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
        )
        text = kit.wait_for(lambda: port_file.exists() and port_file.read_text().strip(), 10)
        if not text:
            self.__exit__()
            raise Fail(f"setup: {self.script} did not start within 10 s")
        self.port = int(text)
        return self

    @property
    def base(self):
        return f"http://127.0.0.1:{self.port}"

    @property
    def url(self):
        return self.base + "/v1"

    def scenario(self, name):
        self.scenario_file.write_text(name + "\n", encoding="utf-8")

    def requests(self, path_end=None):
        return self.log.requests(path_end)

    def __exit__(self, *exc):
        if self.proc is not None and self.proc.poll() is None:
            self.proc.terminate()
            try:
                self.proc.wait(5)
            except subprocess.TimeoutExpired:
                self.proc.kill()
                self.proc.wait()
        return False


def provider(folder, require_key=None):
    return Fake("fake_provider.py", folder, ["--require-key", require_key] if require_key else [])


def oauth(folder):
    return Fake("fake_oauth_server.py", folder)


# ---------------------------------------------------------------- the keyring


def _busctl(keyring, *args):
    done = subprocess.run(
        ["busctl", "--user", *args],
        env={**keyring.base_env, **keyring.env()},
        capture_output=True,
        text=True,
        timeout=10,
        check=False,
    )
    return done.stdout


def keyring_items(keyring):
    """Every item of the private keyring as {url, username}, read over D-Bus (Secret Service), never the secret."""
    out = _busctl(keyring, "call", "org.freedesktop.secrets", "/org/freedesktop/secrets", "org.freedesktop.Secret.Service", "SearchItems", "a{ss}", "0")
    items = []
    for path in re.findall(r'"(/org/freedesktop/secrets/collection/[^"]+)"', out):
        props = _busctl(keyring, "get-property", "org.freedesktop.secrets", path, "org.freedesktop.Secret.Item", "Attributes")
        pairs = dict(re.findall(r'"([^"]*)"\s+"([^"]*)"', props))
        items.append({"url": pairs.get("url"), "username": pairs.get("username")})
    return sorted(items, key=lambda i: (i["url"] or "", i["username"] or ""))


def item_url(provider_id, endpoint):
    return f"boltty-ai:{provider_id}@{endpoint}"


# ---------------------------------------------------------------- a window with the page's seams


def window(app, urls=None, keyring=None, fault=None, keep=False, post_ai=False, models=None, default=None, extra_env=None, settings=None, signin=None, ask=None, panel=None, extra_config=""):
    """An AiWindow with no models (or `models`), the cards pointed at `urls` ({provider: address}) and, for the sign-in,
    `signin` (a fake_oauth_server's base)."""
    env = dict(extra_env or {})
    if urls:
        env["BOLTTY_GATE_PROVIDER_URLS"] = json.dumps(urls)
    if signin:
        env["BOLTTY_GATE_OPENAI_BASE"] = json.dumps(
            {"authorize": signin + "/authorize", "token": signin + "/oauth/token", "api": signin + "/v1", "jwks": signin + "/jwks", "issuer": signin}
        )
    return kit.AiWindow(app, fault=fault, keep=keep, post_ai=post_ai, models=models if models is not None else [], default=default, ask=ask, panel=panel, keyring=keyring, extra_env=env, settings=settings, extra_config=extra_config)


def lines(win, name):
    """The landmark lines called `name`, in index order. A landmark that has gone is written once more with a zero box
    and no fields; it is not a line."""
    found = win.landmark_lines(name)
    return [found[i] for i in sorted(found) if any(found[i].get("box") or [])]


def open_accounts(win):
    aset.open_ai_page(win, "Accounts & models")
    kit.wait_for(lambda: lines(win, "provider-card"), 3)


def cards(win):
    return {c.get("provider"): c for c in lines(win, "provider-card")}


def card_state(win, provider_id):
    card = cards(win).get(provider_id) or {}
    return card.get("state")


def alert(win, provider_id=None):
    got = [a.get("text") for a in lines(win, "provider-alert") if provider_id is None or a.get("provider") == provider_id]
    return got[0] if got else None


def locate(win, provider_id, label, kind=None):
    """The control `label` in the card's group, drawn in view or not (the record lists every control at its laid-out
    place, and one scrolled out of the body carries visible false). A card's own Hide (the header's) and the key row's
    Hide (Show once pressed) share a label: the one below the header wins when both are there."""
    found = [
        c
        for c in aset.controls(win)
        if c.get("group") == f"provider:{provider_id}" and c.get("label") == label and (kind is None or c.get("kind") == kind)
    ]
    if label in ("Show", "Hide") and len(found) > 1:
        card = cards(win).get(provider_id) or {}
        box = card.get("box") or [0, 0, 0, 0]
        below = [c for c in found if c["box"][1] >= box[1] + box[3]]
        found = below or found
    return found[0] if found else None


def button(win, provider_id, label, kind=None):
    """`locate`, under the name the checks use to ask whether a control is there."""
    return locate(win, provider_id, label, kind)


def reveal(win, provider_id, label, kind=None):
    """The control in view: the page is turned with the wheel (down, then up) until it is drawn inside the panel."""
    control = kit.wait_for(lambda: locate(win, provider_id, label, kind), 3)
    if control is None:
        return None
    if control.get("visible", True):
        return control
    x, y = aset.panel_point(win)
    for down in (True, False):
        for _ in range(40):
            win.wheel(x, y, 2, down=down)
            time.sleep(0.08)
            control = locate(win, provider_id, label, kind)
            if control is not None and control.get("visible", True):
                return control
    raise Fail(f"the {label!r} control of the {provider_id} card cannot be brought into view")


def press(win, provider_id, label, wait=0.3):
    control = reveal(win, provider_id, label)
    if control is None:
        have = [c.get("label") for c in aset.controls(win) if c.get("group") == f"provider:{provider_id}"]
        raise Fail(f"no {label!r} on the {provider_id} card (it has {have})")
    win.click_box(control["box"])
    time.sleep(wait)


def type_in(win, provider_id, label, text, enter=False):
    control = reveal(win, provider_id, label, "field")
    if control is None:
        have = [(c.get("kind"), c.get("label")) for c in aset.controls(win) if c.get("group") == f"provider:{provider_id}"]
        raise Fail(f"no {label!r} field on the {provider_id} card (it has {have})")
    win.click_box(control["box"])
    win.key("ctrl+a")
    if text:
        win.type(text)
    else:
        win.key("BackSpace")
    if enter:
        win.key("Return")
    time.sleep(0.3)


def save_key(win, provider_id, key):
    """What a person does: Set up (or Manage), the key into the field, Save key."""
    if not button(win, provider_id, "Save key"):
        press(win, provider_id, "Set up" if button(win, provider_id, "Set up") else "Manage")
    type_in(win, provider_id, f"{PROVIDERS[provider_id]['name']} API key", key)
    press(win, provider_id, "Save key", 0.6)
    # The page swaps the field for Test, Replace and Remove once the key is stored (or says why not).
    kit.wait_for(lambda: button(win, provider_id, "Test") or alert(win, provider_id), 4)


def dialog(win):
    found = lines(win, "account-dialog")
    return found[0] if found else None


def config_text(win):
    return Path(win.config_path).read_text(encoding="utf-8")


def record_text(win):
    return Path(win.record_path).read_text(encoding="utf-8", errors="replace")


# ---------------------------------------------------------------- the runner


class Gate:
    """Registers checks by id; `main` runs them the way the other gates do (--app, --only, --fault, --keep)."""

    def __init__(self, title, faults=None):
        """`faults`: {fault: [checks it must fail]}, the gate's FAULTS map."""
        self.title, self.names, self.checks, self.results = title, {}, {}, {}
        self.faults = {fault: checks[0] for fault, checks in (faults or {}).items()}

    def check(self, number, name):
        def register(function):
            self.names[number] = name
            self.checks[number] = function
            return function

        return register

    def say(self, number, passed, why=""):
        self.results[number] = passed
        print(f"PASS {number} {self.names[number]}" if passed else f"FAIL {number} {self.names[number]}: {why}", flush=True)

    def main(self, argv):
        def arg(name, default=None):
            return argv[argv.index(name) + 1] if name in argv else default

        app = Path(arg("--app", os.environ.get("BOLTTY_BIN", REPO / "target/release/boltty"))).resolve()
        fault, only, keep = arg("--fault"), arg("--only"), "--keep" in argv
        if fault is not None and fault not in self.faults:
            print(f"FAIL: unknown fault {fault!r}; the faults are {', '.join(self.faults)}")
            return 1
        chosen = [only] if only else list(self.checks)
        for number in chosen:
            try:
                self.checks[number](self, app, fault, keep)
            except Exception as error:  # noqa: BLE001
                if number not in self.results:
                    self.say(number, False, f"{type(error).__name__}: {error}")
                if os.environ.get("BOLTTY_GATE_TRACE"):
                    traceback.print_exc()
        passed = all(self.results.get(number) for number in chosen)
        print("PASS" if passed else "FAIL")
        return 0 if passed else 1


def process_family(pid):
    """`pid` and its descendants, read from /proc."""
    parents = {}
    for stat in Path("/proc").glob("[0-9]*/stat"):
        try:
            parents[int(stat.parent.name)] = int(stat.read_text().rsplit(")", 1)[1].split()[1])
        except (OSError, IndexError, ValueError):
            continue
    family, grew = {pid}, True
    while grew:
        grew = False
        for child, parent in parents.items():
            if parent in family and child not in family:
                family.add(child)
                grew = True
    return sorted(family)


def window_pids(win):
    """The window's process, its session server and everything under them."""
    roots = {win.procs[-1].pid, int(win.server)}
    return sorted({pid for root in roots for pid in process_family(root)})


def sockets(pids, state=None):
    """(state, local, peer) of the TCP sockets these processes own, from `ss`."""
    args = ["ss", "-tnpH"] + (["state", state] if state else ["state", "all"])
    out = subprocess.run(args, capture_output=True, text=True, check=False).stdout
    found = []
    for line in out.splitlines():
        parts = line.split()
        owners = {int(n) for n in re.findall(r"pid=(\d+)", line)}
        if len(parts) >= 4 and owners & set(pids):
            found.append((parts[0], parts[3], parts[4] if len(parts) > 4 else ""))
    return found


def listeners(pids):
    """{(address, port)} the processes listen on."""
    out = subprocess.run(["ss", "-tlnpH"], capture_output=True, text=True, check=False).stdout
    found = set()
    for line in out.splitlines():
        owners = {int(n) for n in re.findall(r"pid=(\d+)", line)}
        parts = line.split()
        if owners & set(pids) and len(parts) >= 4:
            address, _, port = parts[3].rpartition(":")
            found.add((address.strip("[]"), int(port)))
    return found


def outside_connects(pids, seconds):
    """TCP connections of these processes to anything but this computer, sampled over `seconds`."""
    seen, end = set(), time.monotonic() + seconds
    while time.monotonic() < end:
        for state, local, peer in sockets(pids):
            host = peer.rpartition(":")[0].strip("[]")
            if peer and host not in ("127.0.0.1", "::1", "*", "0.0.0.0", "") and state != "LISTEN":
                seen.add(peer)
        time.sleep(0.1)
    return sorted(seen)


def remote_accounts(app, fault, keep, keyring=None):
    """A local window connected to the remote-window gate's host, its Accounts & models page open in the remote window.
    The harness records every byte the window sends over the lanes (`suite.host.lanes_in`); with `keyring`, both windows
    run on its bus. Returns (suite, remote window); the caller ends it with `suite.close()`."""
    import argparse

    sys.path.insert(0, str(REPO / "scripts/remote"))
    sys.path.insert(0, str(REPO / "scripts/terminal-pane"))
    import gate_remote_window as rw

    suite = rw.Suite(argparse.Namespace(app=app, server=None, cli=None, fault=fault, keep=keep, record_lanes=True))
    try:
        remote = suite.remote(suite.local(extra_env=keyring.env() if keyring else None))
        if not kit.wait_for(remote.connected, 15):
            raise Fail("the remote window did not connect within 15 s")
        remote.key("ctrl+comma")
        time.sleep(1.0)
        item = next((c for c in rw.controls(remote, "settings") if c.get("group") == "settings-pages" and c.get("label") == "Accounts & models"), None)
        if item is None:
            raise Fail("no Accounts & models in the remote window's section list")
        rw.click(remote, item)
        time.sleep(0.8)
        return suite, remote
    except BaseException:
        suite.close()
        raise


def protect(keyring):
    """Puts what a remote window must never copy into the keyring: the cloud key KEY for Anthropic and a ChatGPT sign-in
    record (access, refresh and id token, all random). Returns the secrets, to look for afterwards."""
    keyring.store(KEY, url=item_url("anthropic", PROVIDERS["anthropic"]["url"]), username="anthropic")
    tokens = {
        "access_token": "at_" + secrets.token_hex(24),
        "refresh_token": "rt_" + secrets.token_hex(24),
        "id_token": ".".join(secrets.token_hex(20) for _ in range(3)),
    }
    record = {"client_id": "oaiapp_" + secrets.token_hex(6), "issuer": "https://auth.example", "subject": "sub-1", "email": "sam@example.com", **tokens, "scope": "openid", "expires_at": 4102444800}
    keyring.store(json.dumps(record), url="boltty-ai:chatgpt@https://auth.example", username="chatgpt")
    return [KEY, *tokens.values()]


def host_copies(suite, wanted):
    """What of `wanted` (8 consecutive characters of any) is on the host: its home and runtime folders and every byte
    the window sent over the lanes. Returns (copies, operations): the places holding a copy, and how many ai_* operations
    the window sent."""
    found = scan(suite.host.home, wanted) + scan(suite.host.run, wanted)
    sent = Path(suite.host.lanes_in).read_bytes() if Path(suite.host.lanes_in).exists() else b""
    text = sent.decode("utf-8", "replace")
    found += [f"lanes: {secret[:6]}..." for secret in wanted if leaks(text, secret)]
    return found, len(re.findall(rb'"op"\s*:\s*"ai_', sent))


def scratch(prefix):
    return Path(tempfile.mkdtemp(prefix=prefix))


def remove(folder, keep=False):
    if not keep:
        shutil.rmtree(folder, ignore_errors=True)
