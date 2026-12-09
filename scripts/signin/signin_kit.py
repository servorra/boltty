"""What the sign-in, model name, prompt and coding-agent gates share (designs/gates-signin-prompts.md).

- `Fake`: fake_signin.py on a free port (Anthropic's and xAI's sign-in and APIs, a key route, an OpenAI-style route).
- `Server`: a private session server (`boltty-server --server --socket ...`) with HOME and the XDG folders in a scratch
  folder, PATH limited to the system's programs plus the gate's own `claude` and `grok` stand-ins (which record any
  start), the sign-in seams pointed at the fake, and, when given, a private keyring.
- Model entries in the plan's naming (section 3), the sign-in flows through the server's owner operations, the ask
  helper, and a scan for leaked tokens.

The server contract the gates use (the sign-in part's own contract, fixed with its builder on 2026-12-09):
  ai_signin_start {provider: "anthropic"} -> {url, port, redirect}; {provider: "xai"} -> {user_code, verification_uri,
      verification_uri_complete, expires_in, interval}
  ai_signin_code {provider: "anthropic", code} -> {}; errors no_code, no_attempt, wrong_state, signin_failed
  ai_signin_status {provider} -> {state: waiting|failed|signed_in|ended|refused|none, reason?, email?, keyring?}
  ai_signin_cancel, ai_signin_dismiss, ai_signout {provider} -> {}
  keyring items: url boltty-ai:anthropic@platform.claude.com, user name signin:anthropic; url boltty-ai:xai@auth.x.ai,
      user name signin:xai; the secret is JSON {access_token, refresh_token, expires_at, email?, ended?}
  seams (control-faults builds): BOLTTY_GATE_ANTHROPIC_BASE {authorize, token, api}, BOLTTY_GATE_XAI_BASE {device,
      token, api}, BOLTTY_GATE_ANTHROPIC_PORT (the listener's port instead of 53692)
"""

import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
for folder in ("ai-help", "accounts", "side-tabs"):
    sys.path.insert(0, str(REPO / "scripts" / folder))
import gate_ai_help as kit

Fail = kit.Fail
PYTHON = "/usr/bin/python3"
KEY = "sgn-fixture-key-R4t6Y8u0I2o4P6a8S0d2F4g6H8j0"
ANTHROPIC_CLIENT = "9d1c250a-e61b-44d9-88ed-5944d1962f5e"
XAI_CLIENT = "b1a00492-073a-47ea-816f-4c329264a828"
ANTHROPIC_SCOPE = (
    "org:create_api_key user:profile user:inference user:sessions:claude_code user:mcp_servers user:file_upload"
)
XAI_SCOPE = "openid profile email offline_access grok-cli:access api:access"
IDENTITY = "You are Claude Code, Anthropic's official CLI for Claude."
RECORDS = {
    "anthropic": {"url": "boltty-ai:anthropic@platform.claude.com", "username": "signin:anthropic"},
    "xai": {"url": "boltty-ai:xai@auth.x.ai", "username": "signin:xai"},
}
STAND_INS = ("claude", "grok")


def free_port():
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        return probe.getsockname()[1]


def wait_for(test, seconds, step=0.05):
    return kit.wait_for(test, seconds, step)


def scratch(prefix):
    return Path(tempfile.mkdtemp(prefix=prefix))


def remove_folder(folder, keep=False):
    """Removes a scratch folder unless --keep was given, in which case its path is printed."""
    if keep:
        print(f"note: kept {folder}", file=sys.stderr)
    else:
        shutil.rmtree(folder, ignore_errors=True)


class Fake:
    """fake_signin.py on a free port, with its log and scenario file."""

    def __init__(self, folder, key=KEY):
        self.folder, self.key, self.proc = Path(folder), key, None

    def __enter__(self):
        self.folder.mkdir(parents=True, exist_ok=True)
        self.scenario_file = self.folder / "scenario"
        self.scenario_file.write_text("\n", encoding="utf-8")
        self.log_path = self.folder / "fake.log"
        port_file = self.folder / "port"
        self.proc = subprocess.Popen(
            [
                PYTHON,
                str(HERE / "fake_signin.py"),
                "--log",
                str(self.log_path),
                "--port-file",
                str(port_file),
                "--scenario-file",
                str(self.scenario_file),
                "--key",
                self.key,
            ],
            env={"PATH": "/usr/bin:/bin"},
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        text = wait_for(lambda: port_file.exists() and port_file.read_text().strip(), 10)
        if not text:
            self.__exit__()
            raise Fail("setup: fake_signin.py did not start within 10 s")
        self.port = int(text)
        return self

    @property
    def base(self):
        return f"http://127.0.0.1:{self.port}"

    def scenario(self, *words):
        self.scenario_file.write_text(" ".join(words) + "\n", encoding="utf-8")

    def requests(self, path=None):
        if not self.log_path.exists():
            return []
        lines = [json.loads(line) for line in self.log_path.read_text(encoding="utf-8").splitlines() if line.strip()]
        return [r for r in lines if path is None or r["path"] == path]

    def seams(self, port):
        return {
            "BOLTTY_GATE_ANTHROPIC_BASE": json.dumps(
                {"authorize": self.base + "/oauth/authorize", "token": self.base + "/v1/oauth/token", "api": self.base}
            ),
            "BOLTTY_GATE_XAI_BASE": json.dumps(
                {
                    "device": self.base + "/oauth2/device/code",
                    "token": self.base + "/oauth2/token",
                    "api": self.base + "/v1",
                }
            ),
            "BOLTTY_GATE_ANTHROPIC_PORT": str(port),
        }

    def __exit__(self, *exc):
        if self.proc is not None and self.proc.poll() is None:
            self.proc.terminate()
            try:
                self.proc.wait(5)
            except subprocess.TimeoutExpired:
                self.proc.kill()
        return False


def stand_ins(folder):
    """A bin folder holding `claude` and `grok` stand-ins that append one line per start to folder/started.log."""
    bin_dir = folder / "bin"
    bin_dir.mkdir(parents=True, exist_ok=True)
    log = folder / "started.log"
    for name in STAND_INS:
        script = bin_dir / name
        script.write_text(f'#!/bin/sh\necho "{name} $*" >> "{log}"\nexit 0\n', encoding="utf-8")
        script.chmod(0o755)
    return bin_dir, log


class Server:
    """A private session server pointed at `fake`, with the stand-ins on PATH and an optional private keyring."""

    def __init__(self, app, fake, keyring=None, fault=None, keep=False, post_ai=False, extra_env=None):
        self.app, self.fake, self.keyring, self.fault, self.keep = Path(app), fake, keyring, fault, keep
        self.work = scratch("boltty-sgn-")
        self.sock = self.work / "s.sock"
        self.home = self.work / "home"
        self.home.mkdir()
        self.port = free_port()
        bin_dir, self.started_log = stand_ins(self.work / "stand-ins")
        runtime = self.work / "runtime"
        runtime.mkdir(mode=0o700)
        settings = self.work / "config/boltty"
        settings.mkdir(parents=True)
        (settings / "config.xml").write_text(
            '<?xml version="1.0"?>\n<boltty version="1">\n  <post_ai>false</post_ai>\n</boltty>\n', encoding="utf-8"
        )
        env = {
            "HOME": str(self.home),
            "PATH": f"{bin_dir}:/usr/bin:/bin",
            "SHELL": "/bin/bash",
            "LANG": "C.UTF-8",
            "TZ": "UTC",
            "XDG_RUNTIME_DIR": str(runtime),
            "XDG_CONFIG_HOME": str(self.work / "config"),
            "XDG_DATA_HOME": str(self.work / "data"),
            "XDG_STATE_HOME": str(self.work / "state"),
            "XDG_CACHE_HOME": str(self.work / "cache"),
            **fake.seams(self.port),
            **(keyring.env() if keyring else {}),
            **(extra_env or {}),
        }
        if fault:
            env["BOLTTY_CONTROL_FAULT"] = fault
        self.err_path = self.work / "server.err"
        self.errors = self.err_path.open("wb")
        self.process = subprocess.Popen(
            [
                str(self.app.with_name("boltty-server")),
                "--server",
                "--socket",
                str(self.sock),
                *(["--post-ai"] if post_ai else []),
            ],
            env=env,
            cwd=self.home,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=self.errors,
            start_new_session=True,
        )
        self.conns = []
        token = Path(str(self.sock) + ".owner")
        if not wait_for(lambda: self.process.poll() is not None or (self.sock.exists() and token.exists()), 20):
            self.close()
            raise Fail("setup: the server made no socket within 20 s")
        if self.process.poll() is not None:
            self.close()
            raise Fail(f"setup: the server exited: {self.stderr()}")
        self.token = token.read_text().strip()

    def stderr(self):
        try:
            return self.err_path.read_text(errors="replace")
        except OSError:
            return ""

    def owner(self):
        conn = kit_conn(self.sock)
        conn.call(3, "auth", token=self.token)
        conn.call(3, "hello")
        self.conns.append(conn)
        return conn

    def pids(self):
        return process_family(self.process.pid)

    def started(self):
        return self.started_log.read_text().splitlines() if self.started_log.exists() else []

    def close(self):
        for conn in self.conns:
            conn.close()
        try:
            os.killpg(self.process.pid, 15)
            self.process.wait(timeout=5)
        except ProcessLookupError:
            pass
        except subprocess.TimeoutExpired:
            os.killpg(self.process.pid, 9)
            self.process.wait()
        self.errors.close()
        if not self.keep:
            shutil.rmtree(self.work, ignore_errors=True)

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.close()
        return False


def kit_conn(path):
    import gate_ai_help_api as api  # its argument parsing reads the same --app/--fault/--keep the gates take

    return api.Conn(path)


def process_family(pid):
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


def listeners(pids):
    """{(address, port)} these processes listen on (TCP)."""
    out = subprocess.run(["ss", "-tlnpH"], capture_output=True, text=True, check=False).stdout
    found = set()
    for line in out.splitlines():
        owners = {int(n) for n in __import__("re").findall(r"pid=(\d+)", line)}
        parts = line.split()
        if owners & set(pids) and len(parts) >= 4:
            address, _, port = parts[3].rpartition(":")
            found.add((address.strip("[]"), int(port)))
    return found


# ---------------------------------------------------------------- model entries (plan section 3)


def key_entry(provider, model, fake, **extra):
    """key/<provider>/<model>: the key route at the fake (Anthropic at the base, the others at /v1)."""
    protocol = "anthropic" if provider == "anthropic" else "openai"
    url = fake.base if provider == "anthropic" else fake.base + "/v1"
    entry = {
        "name": f"key/{provider}/{model}",
        "kind": "cloud",
        "provider": provider,
        "protocol": protocol,
        "url": url,
        "model": model,
    }
    entry.update(extra)
    return entry


def signin_entry(provider, model, **extra):
    """signin/<provider>/<model>: sent to the sign-in's API whatever url it holds."""
    protocol = {"anthropic": "anthropic", "xai": "responses", "openai": "responses"}[provider]
    url = {
        "anthropic": "https://api.anthropic.com",
        "xai": "https://api.x.ai/v1",
        "openai": "https://chatgpt.com/backend-api/codex",
    }[provider]
    auth = {"anthropic": "anthropic", "xai": "xai", "openai": "chatgpt"}[provider]
    entry = {
        "name": f"signin/{provider}/{model}",
        "kind": "cloud",
        "provider": provider,
        "protocol": protocol,
        "url": url,
        "model": model,
        "auth": auth,
    }
    entry.update(extra)
    return entry


def local_entry(model, fake, **extra):
    entry = {
        "name": f"local/{model}",
        "kind": "local",
        "server": "lmstudio",
        "protocol": "openai",
        "url": fake.base + "/v1",
        "model": model,
    }
    entry.update(extra)
    return entry


def store_key(keyring, provider, fake):
    """The provider's key, stored where the Accounts page stores it (one key per provider and address)."""
    url = fake.base if provider == "anthropic" else fake.base + "/v1"
    keyring.store(KEY, url=f"boltty-ai:{provider}@{url}", username=provider)


def models_set(owner, models, default, **settings):
    owner.call(
        4, "ai_models_set", ai_models=models, ai_default=default, ai_ask_model=None, ai_panel_model=None, **settings
    )


def pane(owner, folder=None):
    tab = owner.call(1, "open_tab", rows=24, cols=80, allow_agent=False)["tab_id"]
    home = folder or owner.call(3, "shell_defaults").get("home")
    owner.call(1, "run", tab_id=tab, argv=["/bin/bash", "-i"], cwd=str(home))
    time.sleep(0.5)
    return tab


def conversation(owner, tab):
    return owner.call(4, "ai_conversation", tab_id=tab).get("turns", [])


def ask(owner, tab, text, model=None, feature="ask", seconds=15):
    """Asks and waits until the answer's turn is no longer streaming; returns the answer turn."""
    before = len(conversation(owner, tab))
    owner.call(4, "ai_ask", tab_id=tab, feature=feature, text=text, attach=None, branch="main", model=model)
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        turns = conversation(owner, tab)
        if len(turns) >= before + 2 and turns[-1].get("role") == "assistant" and turns[-1].get("state") != "streaming":
            return turns[-1]
        time.sleep(0.1)
    raise Fail(f"the answer to {text!r} did not end within {seconds} s")


def ask_start(owner, tab, text, model=None, feature="ask"):
    owner.call(4, "ai_ask", tab_id=tab, feature=feature, text=text, attach=None, branch="main", model=model)


# ---------------------------------------------------------------- sign-in flows through the owner operations


def get(url, timeout=5):
    """One GET without following redirects: (status, Location or None)."""
    import http.client
    from urllib.parse import urlsplit

    parts = urlsplit(url)
    conn = http.client.HTTPConnection(parts.hostname, parts.port, timeout=timeout)
    try:
        conn.request("GET", parts.path + (f"?{parts.query}" if parts.query else ""))
        answer = conn.getresponse()
        answer.read()
        return answer.status, answer.getheader("Location")
    finally:
        conn.close()


def status(owner, provider):
    return owner.call(4, "ai_signin_status", provider=provider)


def sign_in_anthropic(owner, how="callback"):
    """The browser flow: start, the fake's page (the gate is the browser), then the callback or a paste. Returns the
    start result and the fake's redirect."""
    started = owner.call(4, "ai_signin_start", provider="anthropic")
    code, location = get(started["url"])
    if not location:
        raise Fail(f"the stand-in's authorize page answered {code} with no redirect for {started['url']}")
    if how == "callback":
        try:
            get(location)
        except OSError:
            pass
    else:
        from urllib.parse import parse_qs, urlsplit

        query = {k: v[0] for k, v in parse_qs(urlsplit(location).query).items()}
        paste = location if how == "address" else f"{query['code']}#{query['state']}"
        owner.call(4, "ai_signin_code", provider="anthropic", code=paste)
    if not wait_for(lambda: status(owner, "anthropic").get("state") == "signed_in", 8):
        raise Fail(f"not signed in to Anthropic: {status(owner, 'anthropic')}")
    return started, location


def sign_in_xai(owner, fake):
    fake.scenario("pending-0")
    started = owner.call(4, "ai_signin_start", provider="xai")
    if not wait_for(lambda: status(owner, "xai").get("state") == "signed_in", 10):
        raise Fail(f"not signed in to xAI: {status(owner, 'xai')}")
    fake.scenario()
    return started


def record(keyring, provider):
    """The sign-in record in the keyring, as JSON, or None."""
    text = keyring.lookup(**RECORDS[provider])
    try:
        return json.loads(text) if text else None
    except ValueError:
        return None


# ---------------------------------------------------------------- leaks


def leaks(text, secret, window=8):
    return bool(secret) and any(secret[i : i + window] in text for i in range(len(secret) - window + 1))


def scan(folder, secrets_, skip=()):
    """Files under `folder` (not under a `skip` folder) that hold 8 consecutive characters of any secret."""
    found = []
    for path in Path(folder).rglob("*"):
        if not path.is_file() or any(str(path).startswith(str(s)) for s in skip):
            continue
        try:
            data = path.read_bytes().decode("utf-8", "replace")
        except OSError:
            continue
        if any(leaks(data, s) for s in secrets_):
            found.append(str(path.relative_to(folder)))
    return found


# ---------------------------------------------------------------- the runner


class Gate:
    """Checks by id; `main` runs them (--app, --only A,B, --fault, --keep); each check gets (gate, app, fault, keep)."""

    def __init__(self, title, faults):
        self.title, self.faults, self.names, self.checks, self.results = title, faults, {}, {}, {}

    def check(self, number, name):
        def register(function):
            self.names[number], self.checks[number] = name, function
            return function

        return register

    def say(self, number, wrong):
        """`wrong`: the list of problems found; empty means PASS."""
        self.results[number] = not wrong
        if wrong:
            print(f"FAIL {number} {self.names[number]}: {'; '.join(wrong)[:1500]}", flush=True)
        else:
            print(f"PASS {number} {self.names[number]}", flush=True)

    def main(self, argv):
        def arg(name, default=None):
            return argv[argv.index(name) + 1] if name in argv else default

        app = Path(arg("--app", os.environ.get("BOLTTY_BIN", REPO / "target/release/boltty"))).resolve()
        fault, only, keep = arg("--fault"), arg("--only"), "--keep" in argv
        if arg("--probe"):
            os.environ["BOLTTY_AI_CONFIG_PROBE"] = str(Path(arg("--probe")).resolve())
        if fault is not None and fault not in self.faults:
            print(f"FAIL: unknown fault {fault!r}; the faults are {', '.join(self.faults)}")
            return 1
        chosen = only.split(",") if only else list(self.checks)
        for number in chosen:
            try:
                self.checks[number](self, app, fault, keep)
            except Exception as error:  # noqa: BLE001  (a harness error must show as the check's failure)
                if number not in self.results:
                    self.say(number, [f"{type(error).__name__}: {error}"])
                if os.environ.get("BOLTTY_GATE_TRACE"):
                    import traceback

                    traceback.print_exc()
        passed = all(self.results.get(n) for n in chosen)
        print(
            f"{self.title}: PASS"
            if passed
            else f"{self.title}: FAIL {' '.join(n for n in chosen if not self.results.get(n))}"
        )
        return 0 if passed else 1
