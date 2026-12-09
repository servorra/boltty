"""What the conduct gates share (designs/gates-signin-conduct.md): the stand-in provider, a private session server that can
be stopped and started again on the same folders, the keyring with a provider key, raw JSON spans (a prefix is compared
byte for byte), the request readers, the conversation helpers and the check runner.

The conduct gates are about what Boltty's own AI sends and keeps: caching, the context window, retries, tools, compaction
and saved conversations (plan section 11, checks 32 to 73). They drive a private `boltty-server` through the owner
socket's ops and read what the stand-in provider received. No window, no real provider, no network, the user's own server
and keyring never touched.
"""

import base64
import copy
import hashlib
import json
import os
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(REPO / "scripts/ai-help"))
sys.path.insert(0, str(REPO / "scripts/accounts"))
import accounts_kit as ak
import gate_ai_help as kit

Fail = kit.Fail
PYTHON = "/usr/bin/python3"
FAKE = HERE / "conduct_fake.py"
SECRET = kit.OUTPUT_SECRET
SECRET_NAME = kit.OUTPUT_SECRET_NAME
API_KEY = "conduct-fixture-key-Hc3Vb7Nm1Qw5Er9Ty2Ui6Op0As4Df8Gh"
XAI_KEY = "conduct-fixture-xai-Jk4Lz8Xc2Vb6Nm0Qw3Er7Ty1Ui5Op9As"
MODEL = "mid-x"
MID = f"key/anthropic/{MODEL}"
BIG = "key/anthropic/big-x"
SMALL = "key/anthropic/small-x"
GROK = "key/xai/grok-4"
LOCAL_MODEL = "local/qwen3-coder-30b-a3b"
TOOLS = ["propose_command", "read_screen", "read_block", "get_cwd"]
SUMMARY_START = "Do not continue the conversation and do not answer its questions."
SUMMARY_SECTIONS = [
    "## Goal",
    "## Constraints and preferences",
    "## Done",
    "## In progress",
    "## Open question or pending proposal",
    "## Decisions",
    "## Next steps",
    "## Critical context",
]
SUMMARY_INSTRUCTION = (
    "Do not continue the conversation and do not answer its questions. Write a structured checkpoint that you will use to "
    "continue the work, in exactly this form, each section short, keeping exact commands, paths and error messages.\n\n"
    + "\n".join(SUMMARY_SECTIONS)
)
UPDATE_START = "Update the checkpoint with what is new; keep what still matters"
SUMMARY_TEXT = (
    "## Goal\nFind the biggest folders.\n## Constraints and preferences\n(none)\n## Done\n- listed the home folder\n"
    "## In progress\n- sizes\n## Open question or pending proposal\n(none)\n## Decisions\n(none)\n## Next steps\n1. du\n"
    "## Critical context\n(none)"
)


def tokens(text):
    """The estimate the gates and the product share for text that was not counted by the provider (design 1.4)."""
    return -(-len(text.encode("utf-8")) // 4)


# ---------------------------------------------------------------- the stand-in provider


class Fake:
    """conduct_fake.py on a free port, with its log and control requests."""

    def __init__(self, folder):
        self.folder = Path(folder)
        self.proc = self.port = None

    def __enter__(self):
        self.folder.mkdir(parents=True, exist_ok=True)
        self.log_path = self.folder / "provider.log"
        port_file = self.folder / "port"
        port_file.unlink(missing_ok=True)
        self.proc = subprocess.Popen(
            [PYTHON, str(FAKE), "--log", str(self.log_path), "--port-file", str(port_file)],
            env={
                "PATH": kit.FIXED_PATH,
                **(
                    {"CONDUCT_FAKE_FAULT": os.environ["CONDUCT_FAKE_FAULT"]}
                    if os.environ.get("CONDUCT_FAKE_FAULT")
                    else {}
                ),
            },
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        text = kit.wait_for(lambda: port_file.exists() and port_file.read_text().strip(), 10)
        if not text:
            self.__exit__()
            raise Fail("setup: conduct_fake.py did not start within 10 s")
        self.port = int(text)
        return self

    def __exit__(self, *exc):
        if self.proc is not None and self.proc.poll() is None:
            self.proc.terminate()
            try:
                self.proc.wait(5)
            except subprocess.TimeoutExpired:
                self.proc.kill()
                self.proc.wait()
        return False

    @property
    def base(self):
        return f"http://127.0.0.1:{self.port}"

    def control(self, path, payload):
        request = urllib.request.Request(self.base + path, data=json.dumps(payload).encode(), method="POST")
        urllib.request.urlopen(request, timeout=5).read()

    def script(self, steps):
        self.control("/_script", steps)

    def models(self, data):
        self.control("/_models", data)

    def reset(self):
        self.control("/_reset", None)

    def lines(self):
        if not self.log_path.exists():
            return []
        out = []
        for line in self.log_path.read_text(encoding="utf-8").splitlines():
            try:
                out.append(json.loads(line))
            except ValueError:
                continue
        return out

    def requests(self):
        return [line for line in self.lines() if line.get("event") == "request"]

    def posts(self):
        """The completion requests, oldest first."""
        return [r for r in self.requests() if r["method"] == "POST"]

    def gets(self):
        return [r for r in self.requests() if r["method"] == "GET"]

    def ends(self):
        return [line for line in self.lines() if line.get("event") == "end"]

    def wait_posts(self, count, seconds=20):
        return kit.wait_for(lambda: len(self.posts()) >= count, seconds)


# ---------------------------------------------------------------- raw JSON spans


def _skip(raw, i):
    while i < len(raw) and raw[i] in " \t\r\n":
        i += 1
    return i


def object_spans(raw):
    """The top-level members of the JSON object `raw`, as {key: the value's exact text}, in order. The text is kept
    byte for byte: this is how a prefix is compared."""
    decoder = json.JSONDecoder()
    i = _skip(raw, 0)
    if raw[i] != "{":
        raise Fail("the body is not a JSON object")
    i += 1
    out = {}
    while True:
        i = _skip(raw, i)
        if raw[i] == "}":
            return out
        if raw[i] == ",":
            i = _skip(raw, i + 1)
        key, i = decoder.raw_decode(raw, i)
        i = _skip(raw, i)
        i = _skip(raw, i + 1)  # the colon
        start = i
        _, i = decoder.raw_decode(raw, i)
        out[key] = raw[start:i]


def array_spans(text):
    """The elements of the JSON array `text`, each as its exact text."""
    decoder = json.JSONDecoder()
    i = _skip(text, 0)
    if text[i] != "[":
        raise Fail("not a JSON array")
    i += 1
    out = []
    while True:
        i = _skip(text, i)
        if text[i] == "]":
            return out
        if text[i] == ",":
            i = _skip(text, i + 1)
        start = i
        _, i = decoder.raw_decode(text, i)
        out.append(text[start:i])


def request_parts(request):
    """{tools, system, messages: [spans]} of a logged completion request; absent members are None / []."""
    members = object_spans(request["raw"])
    return {
        "tools": members.get("tools"),
        "system": members.get("system"),
        "messages": array_spans(members["messages"]) if "messages" in members else [],
        "members": list(members),
    }


def prefix_wrong(requests):
    """What differs in the byte-for-byte prefix across consecutive requests."""
    wrong = []
    parts = [request_parts(r) for r in requests]
    for i in range(1, len(parts)):
        a, b = parts[i - 1], parts[i]
        if a["tools"] != b["tools"]:
            wrong.append(f"tools differ in request {i + 1}")
        if a["system"] != b["system"]:
            wrong.append(f"system differs in request {i + 1}")
        if a["members"] != b["members"]:
            wrong.append(f"the member order differs in request {i + 1}")
        if b["messages"][: len(a["messages"])] != a["messages"]:
            first = next(
                (k for k, (x, y) in enumerate(zip(a["messages"], b["messages"])) if x != y), len(b["messages"])
            )
            wrong.append(f"message {first + 1} of request {i + 1} is not as it was")
    return wrong


def system_text(body):
    """The system text of an Anthropic request, its blocks joined with a blank line."""
    system = body.get("system")
    if isinstance(system, str):
        return system
    return "\n\n".join(block.get("text", "") for block in system or [])


def message_text(message):
    """All the text of one message: a string, or its text blocks and tool results."""
    content = message.get("content")
    if isinstance(content, str):
        return content
    out = []
    for block in content or []:
        if block.get("type") == "text":
            out.append(block.get("text", ""))
        elif block.get("type") == "tool_result":
            inner = block.get("content")
            out.append(inner if isinstance(inner, str) else "".join(b.get("text", "") for b in inner or []))
    return "\n".join(out)


def is_summary_request(request):
    body = request.get("body") or {}
    messages = body.get("messages") or []
    return bool(messages) and message_text(messages[-1]).startswith((SUMMARY_START, UPDATE_START))


def tool_results(request):
    """[(tool_use_id, is_error, text)] of the tool_result blocks in the last user message of a request."""
    out = []
    messages = (request.get("body") or {}).get("messages") or []
    if not messages or not isinstance(messages[-1].get("content"), list):
        return out
    for block in messages[-1]["content"]:
        if block.get("type") == "tool_result":
            inner = block.get("content")
            text = inner if isinstance(inner, str) else "".join(b.get("text", "") for b in inner or [])
            out.append((block.get("tool_use_id"), bool(block.get("is_error")), text))
    return out


def cache_control_count(value):
    """How many `cache_control` members a parsed body holds, at any depth."""
    if isinstance(value, dict):
        return sum((1 if k == "cache_control" else 0) + cache_control_count(v) for k, v in value.items())
    if isinstance(value, list):
        return sum(cache_control_count(v) for v in value)
    return 0


def leaks(text, secret=SECRET, window=8):
    return ak.leaks(text, secret, window)


# ---------------------------------------------------------------- the server


class Conn:
    """One socket connection to the server; replies are kept."""

    def __init__(self, path):
        self.stream = socket.socket(socket.AF_UNIX)
        self.stream.settimeout(30)
        self.stream.connect(str(path))
        self.reader = self.stream.makefile("rb")
        self.seq = 0
        self.replies = []

    def ask(self, version, op, **arguments):
        self.seq += 1
        message = dict(v=version, id=str(self.seq), op=op, **arguments)
        self.stream.sendall((json.dumps(message) + "\n").encode())
        line = self.reader.readline(64 << 20)
        if not line:
            raise Fail(f"{op}: the server closed the connection")
        self.replies.append(line.decode("utf-8", "replace"))
        return json.loads(line)

    def call(self, version, op, **arguments):
        reply = self.ask(version, op, **arguments)
        if reply.get("ok") is not True:
            raise Fail(f"{op}: {reply.get('error')}")
        return reply["result"]

    def close(self):
        try:
            self.reader.close()
            self.stream.close()
        except OSError:
            pass


class Server:
    """A private session server in its own scratch folder, stoppable and startable again on the same folders (as after
    a restart: the same socket path, HOME and XDG folders), with a stand-in provider beside it and, with `keyring`, a
    provider key in a private keyring. `umask` is the server's umask; `post_ai` turns AI features off in its settings."""

    def __init__(
        self, app, fault=None, umask=None, post_ai=False, keyring=None, extra_env=None, work=None, settings=None
    ):
        self.app, self.fault, self.umask, self.keyring = Path(app), fault, umask, keyring
        self.extra_env = dict(extra_env or {})
        self.work = Path(work) if work else Path(tempfile.mkdtemp(prefix="boltty-conduct-"))
        self.sock = self.work / "s.sock"
        self.home = self.work / "home"
        self.home.mkdir(exist_ok=True)
        self.runtime = self.work / "runtime"
        self.runtime.mkdir(mode=0o700, exist_ok=True)
        self.clock = self.work / "ai-clock"
        self.clock.write_text("0\n")
        self.post_ai, self.settings = post_ai, dict(settings or {})
        self.write_config()
        self.fake = Fake(self.work / "fake").__enter__()
        self.process = None
        self.conns = []
        self.errors = None

    def write_config(self, **changes):
        """(Re)writes config.xml with the settings given at the start, updated by `changes`; a running server reads
        it again when its bytes change."""
        self.settings.update(changes)
        folder = self.work / "config/boltty"
        folder.mkdir(parents=True, exist_ok=True)
        (folder / "config.xml").write_text(
            '<?xml version="1.0"?>\n<boltty version="1">\n'
            f"  <post_ai>{'true' if self.post_ai else 'false'}</post_ai>\n  <restore_layout>true</restore_layout>\n"
            + "".join(
                f"  <{k}>{str(v).lower() if isinstance(v, bool) else v}</{k}>\n" for k, v in self.settings.items()
            )
            + "</boltty>\n",
            encoding="utf-8",
        )

    @property
    def state_ai(self):
        """The folder saved conversations live in (design 3.1)."""
        return self.work / "state/boltty/ai"

    def env(self):
        env = {
            "HOME": str(self.home),
            "PATH": "/usr/bin:/bin",
            "SHELL": "/bin/bash",
            "LANG": "C.UTF-8",
            "TZ": "UTC",
            "XDG_RUNTIME_DIR": str(self.runtime),
            "XDG_CONFIG_HOME": str(self.work / "config"),
            "XDG_DATA_HOME": str(self.work / "data"),
            "XDG_STATE_HOME": str(self.work / "state"),
            "XDG_CACHE_HOME": str(self.work / "cache"),
            SECRET_NAME: SECRET,
            "BOLTTY_GATE_AI_CLOCK_FILE": str(self.clock),
            **(self.keyring.env() if self.keyring else {}),
            **self.extra_env,
        }
        if self.fault:
            env["BOLTTY_CONTROL_FAULT"] = self.fault
        return env

    def start(self):
        for stale in (self.sock, Path(str(self.sock) + ".owner")):
            stale.unlink(missing_ok=True)
        self.errors = (self.work / "server.err").open("ab")

        command = [str(self.app.with_name("boltty-server")), "--server", "--socket", str(self.sock)]
        if self.umask is not None:
            # The shell sets the umask and then replaces itself with the server, so the pid stays the server's.
            command = ["/bin/sh", "-c", f'umask {self.umask:04o}; exec "$@"', "sh", *command]
        self.process = subprocess.Popen(
            command,
            env=self.env(),
            cwd=self.home,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=self.errors,
            start_new_session=True,
        )
        token = Path(str(self.sock) + ".owner")
        if not kit.wait_for(lambda: self.process.poll() is not None or (self.sock.exists() and token.exists()), 20):
            self.stop(kill=True)
            raise Fail("the server made no socket within 20 s")
        if self.process.poll() is not None:
            err = self.stderr()
            raise Fail(f"the server exited: {err}")
        self.token = token.read_text().strip()
        return self

    def stderr(self):
        try:
            return (self.work / "server.err").read_text(errors="replace").strip()[-400:]
        except OSError:
            return ""

    def owner(self):
        conn = Conn(self.sock)
        conn.call(3, "auth", token=self.token)
        conn.call(3, "hello")
        self.conns.append(conn)
        return conn

    def stop(self, kill=False):
        """A clean stop (SIGTERM, as at logout), or with `kill` a SIGKILL of the server and its panes' process group."""
        for conn in self.conns:
            conn.close()
        self.conns = []
        if self.process is not None and self.process.poll() is None:
            try:
                os.killpg(self.process.pid, signal.SIGKILL if kill else signal.SIGTERM)
                self.process.wait(timeout=10)
            except ProcessLookupError:
                pass
            except subprocess.TimeoutExpired:
                os.killpg(self.process.pid, signal.SIGKILL)
                self.process.wait()
        if kill:
            try:
                os.killpg(self.process.pid, signal.SIGKILL)
            except (ProcessLookupError, AttributeError, PermissionError):
                pass
        if self.errors:
            self.errors.close()
            self.errors = None

    def restart(self, kill=False):
        self.stop(kill=kill)
        self.start()
        return self

    def advance_clock(self, seconds):
        """The AI clock's offset (design 1.5): added to the server's notion of now for the idle rule."""
        self.clock.write_text(f"{int(seconds)}\n")

    def close(self, keep=False):
        self.stop(kill=True)
        self.fake.__exit__()
        if not keep:
            shutil.rmtree(self.work, ignore_errors=True)

    def __enter__(self):
        return self.start()

    def __exit__(self, *exc):
        self.close()
        return False


# ---------------------------------------------------------------- models and the keyring


def entry(provider, model, base, auth="", **extra):
    """One `ai_models` entry (design 1.1): a key route unless `auth` is chatgpt, anthropic or xai (a sign-in)."""
    route = "signin" if auth else "key"
    if provider == "local":
        out = {
            "name": f"local/{model}",
            "kind": "local",
            "server": "lmstudio",
            "protocol": "openai",
            "url": base + "/v1",
            "model": model,
        }
    elif provider == "anthropic":
        out = {
            "name": f"{route}/anthropic/{model}",
            "kind": "cloud",
            "provider": "anthropic",
            "protocol": "anthropic",
            "url": base,
            "model": model,
        }
    else:
        out = {
            "name": f"{route}/{provider}/{model}",
            "kind": "cloud",
            "provider": provider,
            "protocol": "openai",
            "url": base + "/v1",
            "model": model,
        }
    if auth:
        out["auth"] = auth
    out.update(extra)
    return out


def store_keys(keyring, base):
    """Both provider keys, under the items the accounts gates use."""
    keyring.store(API_KEY, url=ak.item_url("anthropic", base), username="anthropic")
    keyring.store(XAI_KEY, url=ak.item_url("xai", base + "/v1"), username="xai")


def models_set(owner, models, default=None, **settings):
    """The window's ai_models_set: every setting by its config key (design 1.1)."""
    return owner.ask(
        4,
        "ai_models_set",
        ai_models=models,
        ai_default=default or (models[0]["name"] if models else None),
        ai_ask_model=None,
        ai_panel_model=None,
        **settings,
    )


def quiet_settings(**more):
    """Settings that keep a question's own text small and fixed: no pane output, no shell and folder."""
    return {"ai_context_lines": 0, "ai_send_shell_folder": False, **more}


# ---------------------------------------------------------------- panes and conversations


def pane(owner, shell=True):
    tab = owner.call(1, "open_tab", rows=24, cols=80, allow_agent=False)["tab_id"]
    if shell:
        home = owner.call(3, "shell_defaults").get("home")
        owner.call(1, "run", tab_id=tab, argv=["/bin/bash", "-i"], cwd=home)
        time.sleep(0.5)
    return tab


MARKED_SHELL = (
    "PS0=$'\\e]133;C\\a'; PS1=$'\\[\\e]133;A\\a\\]$ \\[\\e]133;B\\a\\]'; "
    'PROMPT_COMMAND=\'printf "\\033]133;D;%s\\007" "$?"\'\n'
)


def marked_shell(owner, tab):
    """Makes the pane's bash write the prompt marks (OSC 133) the window's shell integration writes, so its commands
    become command blocks with their text."""
    type_in(owner, tab, MARKED_SHELL)
    time.sleep(1.0)


def type_in(owner, tab, text):
    owner.call(3, "input", tab_id=tab, data=base64.b64encode(text.encode()).decode())


def conversation(owner, tab):
    return owner.call(4, "ai_conversation", tab_id=tab)


def notices(owner):
    """The texts of the notices in Recent activity (the engine's notice(), what look_state lists)."""
    recent = owner.call(3, "look_state").get("recent") or []
    return [str(item.get("message")) for item in recent if item.get("kind") == "notice"]


def turns(owner, tab, role=None, kind=None):
    out = conversation(owner, tab).get("turns", [])
    if role:
        out = [t for t in out if t.get("role") == role]
    return [t for t in out if (t.get("kind") or "message") == (kind or "message")]


FINAL = ("done", "failed", "cancelled", "cut")


def ask(owner, tab, text, feature="ask", model=None, seconds=30, states=FINAL):
    """Asks and waits until the last assistant turn is in one of `states`; returns that turn (or None when the server
    refused the question: then `ask.last_error` holds the reply's error)."""
    reply = owner.ask(4, "ai_ask", tab_id=tab, feature=feature, text=text, attach=None, branch="main", model=model)
    ask.last_error = None if reply.get("ok") else reply.get("error")
    if not reply.get("ok"):
        return None
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        found = turns(owner, tab, "assistant")
        if found and found[-1].get("state") in states:
            return found[-1]
        time.sleep(0.15)
    raise Fail(f"no answer in {seconds} s (last turn: {turns(owner, tab, 'assistant')[-1:]})")


ask.last_error = None


def compactions(owner, tab):
    return owner.call(4, "ai_compactions", tab_id=tab)


def new_tab_after_restart(owner, before=()):
    """The restored pane: the first tab of the new server that is not one of `before` (restored panes get new ids,
    the gate matches them by order)."""
    tabs = [t["tab_id"] for t in owner.call(1, "list_tabs")["tabs"]]
    found = [t for t in tabs if t not in before]
    return found[0] if found else None


# ---------------------------------------------------------------- the saved folder


def socket_id(path):
    """FNV-1a 64 of the socket path's bytes: the restore folder's name (as gate_restore.py computes it)."""
    value = 0xCBF29CE484222325
    for byte in str(path).encode():
        value = ((value ^ byte) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return f"{value:016x}"


def restore_folder(server):
    return server.work / "state/boltty/restore" / socket_id(server.sock)


def restore_text(server):
    path = restore_folder(server) / "state.json"
    return path.read_text(errors="replace") if path.is_file() else ""


def tabs_in_order(owner):
    """The tab ids of the server in the order it lists them (a restored pane's id is new, so gates match by order)."""
    return [t["tab_id"] for t in owner.call(1, "list_tabs")["tabs"]]


def wait_saved(server, count=1, seconds=20):
    """Waits until `count` conversation files exist, none is waiting for its rename, and the restore state names each
    file's pane; returns the files."""

    def ready():
        files = saved_files(server)
        if len(files) < count or list(server.state_ai.glob("*.tmp")):
            return None
        state = restore_text(server)
        panes = [read_saved(f).get("pane") for f in files]
        return files if all(p and p in state for p in panes) else None

    found = kit.wait_for(ready, seconds)
    if not found:
        raise Fail(
            f"saved conversations not ready: {[f.name for f in saved_files(server)]}, state {restore_text(server)[:120]!r}"
        )
    return found


def plant(server, base, new_id, pane, pad=0, age=0, format_number=None, cut=False):
    """A saved conversation made from a real one: a new id and pane, `pad` bytes more text in its first turn, `age`
    seconds old by its modification time, optionally another format number or cut in the middle."""
    data = copy.deepcopy(base) if isinstance(base, dict) else json.loads(Path(base).read_text(encoding="utf-8"))
    data["id"], data["pane"] = new_id, pane
    if not server.state_ai.is_dir():
        server.state_ai.mkdir(parents=True, mode=0o700)
    if pad:
        block = data["turns"][0]["content"][0]
        block["text"] = block["text"] + "x" * pad
    text = json.dumps(data, separators=(",", ":"), ensure_ascii=False)
    prefix = f'{{"format":1,"id":"{new_id}","pane":"{pane}",'
    if not text.startswith(prefix):
        raise Fail(f"the planted file does not start as the format says: {text[:90]!r}")
    if format_number is not None:
        text = f'{{"format":{format_number},' + text[len('{"format":1,') :]
    if cut:
        text = text[: len(text) // 2]
    path = server.state_ai / f"conversation-{new_id}.json"
    path.write_text(text, encoding="utf-8")
    path.chmod(0o600)
    when = time.time() - age
    os.utime(path, (when, when))
    return path


def hex32(seed):
    return hashlib.sha256(seed.encode()).hexdigest()[:32]


def saved_files(server):
    folder = server.state_ai
    return sorted(folder.glob("conversation-*.json")) if folder.is_dir() else []


def read_saved(path):
    return json.loads(Path(path).read_text(encoding="utf-8"))


def tree_text(folder):
    out = []
    for path in sorted(Path(folder).rglob("*")):
        if path.is_file():
            out.append(path.read_bytes().decode("utf-8", "replace"))
    return "\n".join(out)


def sha(text):
    return hashlib.sha256(text.encode()).hexdigest()


# ---------------------------------------------------------------- the runner


def gate(title, faults):
    return ak.Gate(title, faults)


def stage(app, fault, keep, scenario_models=None, keyring=True, prepare=None, **server_args):
    """A context manager value: (server, owner, fake) with the provider keys stored. Use as
    with stage(app, fault, keep) as (server, owner, fake): ...
    """

    class Stage:
        def __enter__(self_inner):
            self_inner.keyring = kit.PrivateKeyring().__enter__() if keyring else None
            self_inner.server = Server(app, fault=fault, keyring=self_inner.keyring, **server_args)
            if self_inner.keyring:
                store_keys(self_inner.keyring, self_inner.server.fake.base)
            if prepare:
                prepare(self_inner.server)
            self_inner.server.start()
            self_inner.owner = self_inner.server.owner()
            return self_inner.server, self_inner.owner, self_inner.server.fake

        def __exit__(self_inner, *exc):
            self_inner.server.close(keep)
            if self_inner.keyring:
                self_inner.keyring.__exit__()
            return False

    return Stage()


def text_step(text, **more):
    return {"status": 200, "text": text, **more}


def usage_step(total, text="ok.", output=None, **more):
    """A 200 answer whose usage makes the conversation `total` tokens (input + output) as the provider counts them."""
    output = output if output is not None else max(1, tokens(text))
    return {
        "status": 200,
        "text": text,
        "usage": {"input_tokens": total - output, "output_tokens": output, "cache_read_input_tokens": 0},
        **more,
    }


def tool_step(name, input_=None, call_id="toolu_1", text="", **more):
    return {"status": 200, "text": text, "tool_calls": [{"id": call_id, "name": name, "input": input_ or {}}], **more}


def throttle(retry_after=None, status=429, body=None):
    headers = {} if retry_after is None else {"retry-after": str(retry_after)}
    return {
        "status": status,
        "headers": headers,
        "body": body or {"type": "error", "error": {"type": "rate_limit_error", "message": "slow down"}},
    }


def main_with_proof(gate_object, argv):
    return gate_object.main(argv)
