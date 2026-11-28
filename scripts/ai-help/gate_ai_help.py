#!/usr/bin/python3
"""AI help's gates on a real window (ai-help-plan.md section 9: A, S, P and X), and the kit they are written with.

The kit, importable without side effects:

- `FakeModel`: the fake model server (fake_model_server.py, README.md) on a free port, with its log and a scenario
  that can be switched between requests.
- `free_port()`: a port with nothing listening, for "down".
- `PrivateKeyring`: a private D-Bus session with gnome-keyring-daemon (or with no Secret Service), never the user's.
- `ai_config_xml()` and `AiWindow`: a real boltty-gpui window (side_window.SideWindow) whose config names models on
  the fake, beside the agent view's fake ACP tools.

    with AiWindow(app, scenario="propose") as win:
        win.fake.set_scenario("slow")        # the next request plays slow
        win.fake.log.requests()              # what the window's server sent

    gate_ai_help.py --app /abs/path/boltty-gpui [--only A1] [--fault NAME] [--keep]

Each check prints PASS or FAIL with its number, and the run ends with PASS or FAIL. A check is proven by running
with the fault named beside it in FAULTS, which must make that check fail.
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
REPO = HERE.parent.parent
FAKE = HERE / "fake_model_server.py"
sys.path.insert(0, str(HERE.parent / "agent-view"))
sys.path.insert(0, str(HERE.parent / "side-tabs"))
sys.path.insert(0, str(HERE.parent / "window-chrome"))
from agent_kit import ACP_TOOL, TERMINAL_TOOL, FakeLog, config_writer, xml_text
from chrome_harness import Fail, until
from side_window import SideWindow

PYTHON = "/usr/bin/python3"
FIXED_PATH = "/usr/bin:/bin"
# The key a cloud model is given in the K gates (plan, section 9). No sk- or ghp_ in it, so only the registered literal
# masks it.
FIXTURE_KEY = "boltty-fixture-key-7Q2W9E4R6T8Y1U3I5O7P0A2S4D6F8G1H"
# The output secret: a value in the pane's environment under a name holding KEY, so the masker hides it when the pane
# prints it (masking.rs masks environment values whose names hold KEY, TOKEN, SECRET, PASSWORD or PASSWD).
OUTPUT_SECRET_NAME = "FIXTURE_API_KEY"
OUTPUT_SECRET = "fixture-output-value-9Tq4Lm7Xw2Rk8Hv5Np3Jc6Yd"
# What the fake lists on /models, in this order.
FAKE_MODEL_IDS = ["qwen3-coder-30b-a3b", "gpt-oss-20b", "gemma-3-12b-it"]
LOCAL, CLOUD = "local-fast", "cloud-large"
KIT_FAULT = os.environ.get("AI_KIT_FAULT") or None


def free_port():
    """A port on 127.0.0.1 with nothing listening on it (taken from the system, then let go)."""
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as probe:
        probe.bind(("127.0.0.1", 0))
        return probe.getsockname()[1]


def wait_for(test, seconds, step=0.05):
    deadline = time.monotonic() + seconds
    while True:
        value = test()
        if value or time.monotonic() >= deadline:
            return value
        time.sleep(step)


class ModelLog:
    """The fake's log (README.md, "Log"), read fresh on every call."""

    def __init__(self, path):
        self.path = Path(path)

    def lines(self):
        if not self.path.exists():
            return []
        out = []
        for line in self.path.read_text(encoding="utf-8").splitlines():
            try:
                out.append(json.loads(line))
            except ValueError:
                continue  # a line still being written
        return out

    def requests(self, path_end=None):
        """Request lines, oldest first; with `path_end`, only those whose path ends so (`/chat/completions`)."""
        return [
            line
            for line in self.lines()
            if line.get("event") == "request" and (path_end is None or line["path"].rstrip("/").endswith(path_end))
        ]

    def completions(self):
        return [r for r in self.requests() if r["method"] == "POST"]

    def ends(self):
        return [line for line in self.lines() if line.get("event") == "end"]

    def end_of(self, request_id):
        return next((line for line in self.ends() if line["id"] == request_id), None)

    def wait_end(self, request_id, seconds):
        return wait_for(lambda: self.end_of(request_id), seconds)


class FakeModel:
    """The fake model server in its own folder, on a free port; stopped on exit. `url` is the OpenAI-style base
    (`http://127.0.0.1:P/v1`), `anthropic_url` the Anthropic one (`http://127.0.0.1:P`)."""

    def __init__(self, scenario="propose", folder=None, fault=None):
        self.scenario = scenario
        self.folder = Path(folder) if folder else None
        self.own_folder = folder is None
        self.fault = fault
        self.proc = None
        self.port = None

    def __enter__(self):
        if self.folder is None:
            self.folder = Path(tempfile.mkdtemp(prefix="boltty-fake-model-"))
        self.folder.mkdir(parents=True, exist_ok=True)
        self.scenario_file = self.folder / "scenario"
        self.log = ModelLog(self.folder / "model.log")
        port_file = self.folder / "port"
        port_file.unlink(missing_ok=True)
        env = {"PATH": FIXED_PATH}
        if self.fault:
            env["FAKE_MODEL_FAULT"] = self.fault
        self.proc = subprocess.Popen(
            [
                PYTHON,
                str(FAKE),
                "--port",
                "0",
                "--scenario",
                self.scenario,
                "--scenario-file",
                str(self.scenario_file),
                "--log",
                str(self.log.path),
                "--port-file",
                str(port_file),
            ],
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
        )
        text = wait_for(lambda: port_file.exists() and port_file.read_text().strip(), 10)
        if not text:
            self.__exit__()
            raise Fail("setup: the fake model server did not start within 10 s")
        self.port = int(text) + (1 if KIT_FAULT == "kit-port-wrong" else 0)
        return self

    @property
    def url(self):
        return f"http://127.0.0.1:{self.port}/v1"

    @property
    def anthropic_url(self):
        return f"http://127.0.0.1:{self.port}"

    def set_scenario(self, name):
        """The scenario for every request from now on."""
        self.scenario_file.write_text(name + "\n", encoding="utf-8")

    def __exit__(self, *exc):
        if self.proc is not None and self.proc.poll() is None:
            self.proc.terminate()
            try:
                self.proc.wait(5)
            except subprocess.TimeoutExpired:
                self.proc.kill()
                self.proc.wait()
        if self.own_folder and self.folder is not None:
            shutil.rmtree(self.folder, ignore_errors=True)
        return False


class PrivateKeyring:
    """A D-Bus session bus of its own with gnome-keyring-daemon on a login keyring with no password, in a private data
    folder (plan Y63 A), or with no Secret Service at all (`secrets=False`). Programs reach it through `env()`; the
    user's own bus and keyring are never touched."""

    SERVICE = "org.freedesktop.secrets"

    def __init__(self, secrets=True):
        self.secrets = secrets
        self.root = None
        self.bus_pid = None
        self.daemon = None
        self.address = None

    def __enter__(self):
        for tool in ("dbus-daemon", "dbus-send", "secret-tool") + (("gnome-keyring-daemon",) if self.secrets else ()):
            if shutil.which(tool) is None:
                raise Fail(f"setup {tool} missing")
        # Under /tmp: socket paths must stay short.
        self.root = Path(tempfile.mkdtemp(prefix="boltty-kr-"))
        for name in ("run", "data", "home"):
            (self.root / name).mkdir(mode=0o700)
        if self.secrets:
            # The login keyring with no password (gnome-keyring's unencrypted form), as the default collection:
            # gnome-keyring-daemon --unlock creates none from an empty password.
            keyrings = self.root / "data" / "keyrings"
            keyrings.mkdir(mode=0o700)
            (keyrings / "default").write_text("login", encoding="utf-8")
            (keyrings / "login.keyring").write_text(
                "[keyring]\ndisplay-name=login\nctime=0\nmtime=0\nlock-on-idle=false\nlock-after=false\n",
                encoding="utf-8",
            )
        self.base_env = {
            "PATH": FIXED_PATH,
            "HOME": str(self.root / "home"),
            "XDG_RUNTIME_DIR": str(self.root / "run"),
            "XDG_DATA_HOME": str(self.root / "data"),
        }
        out = subprocess.run(
            [
                "dbus-daemon",
                "--session",
                "--fork",
                "--print-address=1",
                "--print-pid=1",
                f"--address=unix:path={self.root / 'run' / 'bus'}",
            ],
            env=self.base_env,
            capture_output=True,
            text=True,
            timeout=10,
            check=True,
        ).stdout.split()
        self.address, self.bus_pid = out[0], int(out[1])
        if self.secrets:
            self.daemon = subprocess.Popen(
                ["gnome-keyring-daemon", "--foreground", "--unlock", "--components=secrets"],
                env={**self.base_env, "DBUS_SESSION_BUS_ADDRESS": self.address},
                stdin=subprocess.PIPE,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
            self.daemon.stdin.close()  # the empty password
            if not wait_for(self.has_secret_service, 10, 0.1):
                self.__exit__()
                raise Fail("setup: gnome-keyring-daemon did not take org.freedesktop.secrets within 10 s")
        return self

    def env(self):
        """What a program needs to use this bus (and so this keyring) instead of the user's."""
        return {"DBUS_SESSION_BUS_ADDRESS": self.address}

    def has_secret_service(self):
        reply = subprocess.run(
            [
                "dbus-send",
                "--session",
                "--print-reply",
                "--dest=org.freedesktop.DBus",
                "/org/freedesktop/DBus",
                "org.freedesktop.DBus.NameHasOwner",
                f"string:{self.SERVICE}",
            ],
            env={**self.base_env, "DBUS_SESSION_BUS_ADDRESS": self.address},
            capture_output=True,
            text=True,
            timeout=10,
            check=False,
        )
        return reply.returncode == 0 and "boolean true" in reply.stdout

    def secret_tool(self, *args, data=None):
        return subprocess.run(
            ["secret-tool", *args],
            input=data,
            env={**self.base_env, "DBUS_SESSION_BUS_ADDRESS": self.address},
            capture_output=True,
            text=True,
            timeout=10,
            check=False,
        )

    def store(self, secret, **attributes):
        pairs = [part for key, value in attributes.items() for part in (key, value)]
        done = self.secret_tool("store", "--label=boltty gate", *pairs, data=secret)
        if done.returncode != 0:
            raise Fail(f"setup: secret-tool store failed: {done.stderr.strip()}")

    def lookup(self, **attributes):
        """The secret stored under these attributes, or None."""
        pairs = [part for key, value in attributes.items() for part in (key, value)]
        found = self.secret_tool("lookup", *pairs)
        return found.stdout if found.returncode == 0 else None

    def __exit__(self, *exc):
        if self.daemon is not None and self.daemon.poll() is None:
            self.daemon.terminate()
            try:
                self.daemon.wait(5)
            except subprocess.TimeoutExpired:
                self.daemon.kill()
        if self.bus_pid:
            try:
                os.kill(self.bus_pid, 15)
            except ProcessLookupError:
                pass
        if self.root is not None:
            shutil.rmtree(self.root, ignore_errors=True)
        return False


def model_entry(name, kind, protocol, url, model, server=None, provider=None):
    """One `ai_models` entry as the config holds it (plan section 3). Never a key."""
    entry = {"name": name, "kind": kind}
    if server:
        entry["server"] = server
    if provider:
        entry["provider"] = provider
    entry.update({"protocol": protocol, "url": url, "model": model})
    return entry


def default_models(fake_url):
    """The mockup's two models, both pointing at the fake: local-fast (LM Studio) and cloud-large (OpenRouter)."""
    return [
        model_entry(LOCAL, "local", "openai", fake_url, FAKE_MODEL_IDS[0], server="lmstudio"),
        model_entry(CLOUD, "cloud", "openai", fake_url, "openai/gpt-oss-120b", provider="openrouter"),
    ]


def ai_config_xml(models, default=LOCAL, ask=None, panel=None, settings=None):
    """The AI help keys in config.xml's form: `<ai_models>` holds one `<ai_model>` per entry, with one element per
    field (as `<agents>` holds `<agent>`); a model choice of None (Same as default) is left out; `settings` adds the
    section 3 keys by name (`{"ai_context_lines": 50}`)."""
    out = ["  <ai_models>\n"]
    for entry in models:
        fields = "".join(f"<{key}>{xml_text(str(value))}</{key}>" for key, value in entry.items())
        out.append(f"    <ai_model>{fields}</ai_model>\n")
    out.append("  </ai_models>\n")
    for key, value in (("ai_default", default), ("ai_ask_model", ask), ("ai_panel_model", panel)):
        if value is not None:
            out.append(f"  <{key}>{xml_text(value)}</{key}>\n")
    for key, value in (settings or {}).items():
        text = ("true" if value else "false") if isinstance(value, bool) else str(value)
        out.append(f"  <{key}>{xml_text(text)}</{key}>\n")
    return "".join(out)


class AiWindow:
    """A SideWindow whose config names models on a FakeModel (or on a port with nothing listening, `down=True`),
    with the agent view's two fake ACP tools, the output secret in the panes' environment, and `keyring` (a
    PrivateKeyring) as its session bus when given. Closed and removed on exit.

    The window object gets: `fake` (the FakeModel, or None when down), `model_url`, `model_log` (a ModelLog, or None),
    `acp_log` (the fake ACP agent's FakeLog) and `ai_work` (the scratch folder holding the window's own folder and
    the fake's)."""

    def __init__(
        self,
        app,
        scenario="propose",
        fault=None,
        post_ai=False,
        models=None,
        default=LOCAL,
        ask=None,
        panel=None,
        settings=None,
        keyring=None,
        down=False,
        extra_config="",
        extra_env=None,
        keep=False,
    ):
        self.app = Path(app).resolve()
        self.scenario, self.fault, self.post_ai = scenario, fault, post_ai
        self.models, self.default, self.ask, self.panel, self.settings = models, default, ask, panel, settings
        self.keyring, self.down = keyring, down
        self.extra_config, self.extra_env, self.keep = extra_config, extra_env or {}, keep
        self.work = self.fake = self.win = None

    def __enter__(self):
        self.work = Path(tempfile.mkdtemp(prefix="boltty-ai-help-"))
        if self.down:
            url = f"http://127.0.0.1:{free_port()}/v1"
        else:
            self.fake = FakeModel(self.scenario, folder=self.work / "fake").__enter__()
            url = self.fake.url
        models = self.models if self.models is not None else default_models(url)
        xml = ai_config_xml(models, self.default, self.ask, self.panel, self.settings)
        acp_log = self.work / "acp.log"
        env = {
            "SHELL": "/bin/bash",
            "PATH": FIXED_PATH,
            "FAKE_ACP_LOG": str(acp_log),
            OUTPUT_SECRET_NAME: OUTPUT_SECRET,
            **(self.keyring.env() if self.keyring else {}),
            **self.extra_env,
        }
        try:
            self.win = SideWindow(
                self.work,
                self.app,
                {},
                fault=self.fault,
                extra_env=env,
                keep=self.keep,
                config_file=config_writer("turn", self.post_ai, xml + self.extra_config),
            )
        except BaseException:
            self.__exit__()
            raise
        self.win.fake = self.fake
        self.win.model_url = url
        self.win.model_log = self.fake.log if self.fake else None
        self.win.acp_log = FakeLog(acp_log)
        self.win.ai_work = self.work
        until(lambda: self.win.screen("main-window"), "the window draws", 20)
        time.sleep(1.0)
        return self.win

    def __exit__(self, *exc):
        try:
            if self.win is not None:
                self.win.close()
        finally:
            if self.fake is not None:
                self.fake.__exit__()
            if not self.keep and self.work is not None:
                shutil.rmtree(self.work, ignore_errors=True)
        return False


# The checks. Each step's gate writer adds theirs here: the number and name in NAMES, its planted fault in FAULTS
# (control_record.rs's Faults, as for the agent view), and the function in CHECKS.
NAMES = {}
FAULTS = {}
CHECKS = {}
results = {}


def check(number, passed, why=""):
    results[number] = passed
    name = NAMES[number]
    print(f"PASS {number} {name}" if passed else f"FAIL {number} {name}: {why}", flush=True)


def main(argv):
    def arg(name, default=None):
        return argv[argv.index(name) + 1] if name in argv else default

    global APP, FAULT, KEEP
    APP = Path(arg("--app", os.environ.get("BOLTTY_GPUI_BIN", REPO / "target/release/boltty-gpui"))).resolve()
    FAULT = arg("--fault")
    KEEP = "--keep" in argv
    only = arg("--only")
    if not CHECKS:
        print("FAIL: no checks yet (the kit is G0; A, S, P and X add theirs)")
        return 1
    if FAULT is not None and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    chosen = [only] if only else list(CHECKS)
    for number in chosen:
        try:
            CHECKS[number]()
        except (Fail, OSError, ValueError, KeyError, TypeError, IndexError) as error:
            if number not in results:
                check(number, False, str(error))
    passed = all(results.get(number) for number in chosen)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


__all__ = [
    "ACP_TOOL",
    "CLOUD",
    "FAKE_MODEL_IDS",
    "FIXTURE_KEY",
    "LOCAL",
    "OUTPUT_SECRET",
    "OUTPUT_SECRET_NAME",
    "TERMINAL_TOOL",
    "AiWindow",
    "Fail",
    "FakeModel",
    "ModelLog",
    "PrivateKeyring",
    "ai_config_xml",
    "default_models",
    "free_port",
    "model_entry",
    "wait_for",
]

if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
