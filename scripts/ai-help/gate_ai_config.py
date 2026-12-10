#!/usr/bin/python3
"""Gate for step C, AI help's config keys and model keys: C1 and C2 (the config, through boltty-state's
`ai_config_probe`), K1 to K5 (keys, on a real window and its session server, with a private keyring). Checks of
ai-help-plan.md section 9, run against the fake model server with no real model, no network and never the user's
keyring.

Y236 A and D6 (designs/gates-accounts.md): the models list and the keys live in Settings > Accounts & models, so the
texts that told the user to go to "Settings > AI help" for a key (K2's no-key text and C2's key-in-config text) now name
"Accounts & models". Nothing else in this gate changed.

Usage: gate_ai_config.py [--app PATH] [--probe PATH] [--fault NAME] [--only C1|...|K5] [--keep]

The config probe (--probe, else $BOLTTY_AI_CONFIG_PROBE, else target/release/examples/ai_config_probe; build it with
`cargo build -j 8 --release -p boltty-state --example ai_config_probe --features faults`), for the step's builder:

  ai_config_probe --file PATH         reads PATH the way Boltty reads its settings file (config.xml, or the JSON form
                                      for a .json file) and prints one JSON object:
      {"ok": true, "error": null, "ai": {"ai_models": [ENTRY, ...], "ai_default": NAME, "ai_ask_model": null|NAME,
       "ai_panel_model": null|NAME, "ai_send_shell_folder": BOOL, "ai_endpoints": [...], "ai_context_lines": N,
       "ai_block_lines": N, "ai_connect_timeout_s": N, "ai_first_word_timeout_s": N, "ai_idle_timeout_s": N,
       "ai_answer_timeout_s": N, "ai_answer_kib": N, "ai_max_tokens": N, and the sign-in and prompts plan's keys
       (DEFAULTS and NOT_WRITTEN below)}}
  or {"ok": false, "error": TEXT, "ai": null} when the file is refused. Each ENTRY holds the fields the file gave
  (name, kind, server or provider, protocol, url, model). The settings not in the file take their defaults. It exits 0 (2 for bad arguments; a panic is 101). Faults reach it as $BOLTTY_STATE_FAULT (a `faults`
  build); --fault NAME sets it.

The K checks run the real window (--app, else $BOLTTY_BIN, else target/release/boltty) through
gate_ai_help.AiWindow, with its session bus on a gate_ai_help.PrivateKeyring. They use the owner ops of section 3 at
socket version 4: ai_key_status {model} -> {stored, keyring}; ai_ask {tab_id, feature, text, attach, branch, model}
-> {turn}; ai_conversation {tab_id} -> {turns: [{role, feature, text, sent, model, state, error}, ...]}. The key is
stored in the item the window writes (section 5): attributes url = "boltty-ai:<model name>@<endpoint>" and username =
<model name>, secret gate_ai_help.FIXTURE_KEY. Server faults reach it as $BOLTTY_CONTROL_FAULT (--fault NAME).

Expected results, fixed before the run:
  C1 config     The JSON example of section 3 parses to exactly its values; the same models and values in the
                config.xml form (gate_ai_help.ai_config_xml) parse to the same object; a file with only ai_models and
                ai_default gives ai_ask_model and ai_panel_model null and the defaults (DEFAULTS and NOT_WRITTEN).
                Refused, with an error holding the text: "protocol": "grpc" -> "ai_models: protocol must be openai,
                anthropic or responses"; "ai_ask_model": "nope" -> "ai_ask_model names nope, which is not
                in ai_models"; "ai_context_lines": 2001 -> an error naming ai_context_lines and "0 to 2000".
                Fault config-unknown-model-ok.
  C2 no key     An entry holding "key", "api_key" or "token" (JSON), or <key> (config.xml), is refused with an error
                holding "ai_models entries never hold a key; enter it in Accounts & models, which keeps it in the
                system keyring". Fault config-accepts-key.
  K1 key read   The key stored for cloud-large: ai_key_status cloud-large gives {stored: true, keyring: "available"}.
                An `echo` ask with model cloud-large ends done, and the fake's request holds the key in exactly one
                place, its Authorization header "Bearer <key>". Fault key-not-read.
  K2 endpoint   Then config.xml is edited so cloud-large's url is a second fake's: within 10 s ai_key_status
                cloud-large gives stored false; an ask with cloud-large ends failed with error exactly "No key is
                stored for this endpoint: enter it again in Accounts & models"; the second fake has 0 requests.
                Fault key-any-endpoint.
  K3 no keyring A bus with no Secret Service: ai_key_status cloud-large gives keyring "missing"; an ask with
                cloud-large ends failed with error exactly "No keyring: Boltty keeps keys in the system keyring.
                Install and start a Secret Service (GNOME Keyring or KeePassXC), then enter the key again"; an ask with
                local-fast on `propose` ends done with the scenario's text. Fault nokeyring-crash.
  K4 nowhere    After asks with cloud-large on `echo` and `http-401` and with local-fast on `propose`, the key's bytes
                are in none of: the control record, the window's (and its server's) stderr, any reply the gate's owner
                connection received, ai_conversation, config.xml, and every file under the window's folder (the
                history database included). The fake's own log, which holds the header by design, is outside it.
                Fault key-in-error.
  K5 context    After a cloud-large ask (the server has read the key), the pane prints the key from $GATE_VALUE (a
                name the environment rule does not mask), then a local-fast ask on `echo`: that request's body holds
                no byte of the key and does hold the printf command line. Fault key-not-registered.

Prints one "PASS name" or "FAIL name: why" line per check, then PASS (exit 0) or FAIL (exit 1).
"""

import base64
import json
import os
import re
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))
import gate_ai_help as kit

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(arg("--app", os.environ.get("BOLTTY_BIN", REPO / "target/release/boltty"))).resolve()
PROBE = Path(
    arg("--probe", os.environ.get("BOLTTY_AI_CONFIG_PROBE", REPO / "target/release/examples/ai_config_probe"))
).resolve()
FAULT = arg("--fault")
ONLY = arg("--only")
KEEP = "--keep" in ARGS
BUILD = "cargo build -j 8 --release -p boltty-state --example ai_config_probe --features faults"
API = 4
KEY = kit.FIXTURE_KEY
KEY_BYTES = KEY.encode()

PROPOSE_TEXT = (
    r"COMMAND: find ~ -type f -printf '%s %p\n' 2>/dev/null | sort -rn | head -n 5 | numfmt --field=1 --to=iec"
    "\nEXPLAIN: Lists every file under your home folder with its size, keeps the five largest and shows the sizes as K,"
    " M and G."
)
NO_KEY_HERE = "No key is stored for this endpoint: enter it again in Accounts & models"
NO_KEYRING = (
    "No keyring: Boltty keeps keys in the system keyring. Install and start a Secret Service (GNOME Keyring or KeePassXC),"
    " then enter the key again"
)
KEY_IN_CONFIG = (
    "ai_models entries never hold a key; enter it in Accounts & models, which keeps it in the system keyring"
)

EXAMPLE_MODELS = [
    {
        "name": "local-fast",
        "kind": "local",
        "server": "lmstudio",
        "protocol": "openai",
        "url": "http://localhost:1234/v1",
        "model": "qwen3-coder-30b-a3b",
    },
    {
        "name": "cloud-large",
        "kind": "cloud",
        "provider": "openrouter",
        "protocol": "openai",
        "url": "https://openrouter.ai/api/v1",
        "model": "openai/gpt-oss-120b",
    },
]
# The settings' defaults as the probe reads them (2026-12-09, recorded from a probe on bc99b06 with the retirement of
# ai_history_turns and ai_history_kib; the sign-in and prompts plan added the compaction, retry, tool, conversation and
# prompt keys). DEFAULTS are written into the example's file; NOT_WRITTEN are the defaults of keys the file leaves out.
DEFAULTS = {
    "ai_send_shell_folder": True,
    "ai_context_lines": 50,
    "ai_block_lines": 400,
    "ai_connect_timeout_s": 5,
    "ai_first_word_timeout_s": 60,
    "ai_idle_timeout_s": 30,
    "ai_answer_timeout_s": 300,
    "ai_answer_kib": 64,
    "ai_max_tokens": 4096,
    "ai_tool_turns": 4,
    "ai_compact_at": 80,
    "ai_compact_keep_tokens": 8000,
    "ai_compact_idle_minutes": 5,
    "ai_compact_idle_share": 50,
    "ai_retry_max": 4,
    "ai_conversation_days": 30,
    "ai_conversation_mib": 64,
    "ai_auto_compact": True,
}
NOT_WRITTEN = {
    "ai_endpoints": [],
    "ai_default_prompt": None,
    "ai_system_prompt": None,
    "ai_system_prompt_mode": "add",
    "ai_ask_prompt": None,
    "ai_ask_prompt_mode": "add",
    "ai_panel_prompt": None,
    "ai_panel_prompt_mode": "add",
    "ai_provider_prompts": {},
}
EXAMPLE = {
    "ai_models": EXAMPLE_MODELS,
    "ai_default": "local-fast",
    "ai_ask_model": None,
    "ai_panel_model": "cloud-large",
    **DEFAULTS,
}
READ = {**EXAMPLE, **NOT_WRITTEN}

NAMES = {
    "C1": "config",
    "C2": "no-key-in-config",
    "K1": "key-read",
    "K2": "key-bound-to-endpoint",
    "K3": "no-keyring",
    "K4": "key-in-no-record",
    "K5": "key-not-in-context",
}
FAULTS = {
    "config-unknown-model-ok": "C1",
    "config-accepts-key": "C2",
    "key-not-read": "K1",
    "key-any-endpoint": "K2",
    "nokeyring-crash": "K3",
    "key-in-error": "K4",
    "key-not-registered": "K5",
}
results = {}


def check(number, passed, why=""):
    results[number] = passed
    print(f"PASS {number} {NAMES[number]}" if passed else f"FAIL {number} {NAMES[number]}: {why}", flush=True)


class GateError(Exception):
    pass


# ---------------------------------------------------------------- the config probe


def probe_file(path):
    if not PROBE.is_file():
        raise GateError(f"no ai_config_probe at {PROBE}: boltty-state's AI help config is not built ({BUILD})")
    env = {k: v for k, v in os.environ.items() if not k.startswith("BOLTTY_")}
    if FAULT:
        env["BOLTTY_STATE_FAULT"] = FAULT
    run = subprocess.run(
        [str(PROBE), "--file", str(path)], capture_output=True, text=True, timeout=10, env=env, check=False
    )
    if run.returncode != 0:
        raise GateError(f"the probe exited {run.returncode}: {run.stderr.strip()[-300:]}")
    try:
        return json.loads(run.stdout)
    except ValueError as error:
        raise GateError(f"the probe's output is not one JSON object: {run.stdout[:200]!r}") from error


def parse_json(folder, doc, name="config.json"):
    path = Path(folder) / name
    path.write_text(json.dumps(doc), encoding="utf-8")
    return probe_file(path)


def parse_xml(folder, body, name="config.xml"):
    path = Path(folder) / name
    path.write_text(f'<?xml version="1.0"?>\n<boltty version="1">\n{body}</boltty>\n', encoding="utf-8")
    return probe_file(path)


def refused_with(out, *texts):
    error = out.get("error") or ""
    return out.get("ok") is False and all(text in error for text in texts)


def c1(work):
    wrong = []
    out = parse_json(work, EXAMPLE)
    if out.get("ok") is not True or out.get("ai") != READ:
        wrong.append(f"the example gave {out}")
    xml = kit.ai_config_xml(EXAMPLE_MODELS, "local-fast", None, "cloud-large", DEFAULTS)
    out_xml = parse_xml(work, xml)
    if out_xml.get("ok") is not True or out_xml.get("ai") != READ:
        wrong.append(f"the config.xml form gave {out_xml}")
    minimal = parse_json(work, {"ai_models": EXAMPLE_MODELS[:1], "ai_default": "local-fast"}, "minimal.json")
    want_minimal = {
        "ai_models": EXAMPLE_MODELS[:1],
        "ai_default": "local-fast",
        "ai_ask_model": None,
        "ai_panel_model": None,
        **DEFAULTS,
        **NOT_WRITTEN,
    }
    if minimal.get("ai") != want_minimal:
        wrong.append(f"the minimal file gave {minimal}")
    grpc = parse_json(work, {**EXAMPLE, "ai_models": [{**EXAMPLE_MODELS[0], "protocol": "grpc"}]}, "grpc.json")
    if not refused_with(grpc, "ai_models: protocol must be openai, anthropic or responses"):
        wrong.append(f"protocol grpc gave {grpc}")
    nope = parse_json(work, {**EXAMPLE, "ai_ask_model": "nope"}, "nope.json")
    if not refused_with(nope, "ai_ask_model names nope, which is not in ai_models"):
        wrong.append(f"ai_ask_model nope gave {nope}")
    wide = parse_json(work, {**EXAMPLE, "ai_context_lines": 2001}, "wide.json")
    if not refused_with(wide, "ai_context_lines", "0 to 2000"):
        wrong.append(f"ai_context_lines 2001 gave {wide}")
    check("C1", not wrong, "; ".join(wrong))


def c2(work):
    wrong = []
    for field in ("key", "api_key", "token"):
        doc = {**EXAMPLE, "ai_models": [EXAMPLE_MODELS[0], {**EXAMPLE_MODELS[1], field: "x"}]}
        out = parse_json(work, doc, f"{field}.json")
        if not refused_with(out, KEY_IN_CONFIG):
            wrong.append(f"{field}: {out}")
    xml = kit.ai_config_xml([EXAMPLE_MODELS[0], {**EXAMPLE_MODELS[1], "key": "x"}], "local-fast")
    out = parse_xml(work, xml, "key.xml")
    if not refused_with(out, KEY_IN_CONFIG):
        wrong.append(f"<key> in config.xml: {out}")
    check("C2", not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- the window


def store_key(keyring, url, name=kit.CLOUD):
    keyring.store(KEY, url=f"boltty-ai:{name}@{url}", username=name)


class Session:
    """The window's owner connection, keeping every reply it got (K4 searches them)."""

    def __init__(self, win):
        self.win = win
        self.replies = []

    def call(self, op, **arguments):
        try:
            result = self.win.owner.call(API, op, **arguments)
        except kit.Fail as error:
            self.replies.append(str(error))
            raise GateError(str(error)) from error
        self.replies.append(json.dumps(result))
        return result

    def tab(self):
        return self.win.owner.call(1, "list_tabs")["tabs"][0]["tab_id"]

    def key_status(self, model):
        return self.call("ai_key_status", model=model)

    def ask(self, text, model, feature="ask", seconds=20):
        """Asks and waits for the answer's turn to end; returns that turn."""
        tab = self.tab()
        self.call("ai_ask", tab_id=tab, feature=feature, text=text, attach=None, branch="main", model=model)
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            turns = self.call("ai_conversation", tab_id=tab).get("turns", [])
            last = turns[-1] if turns else {}
            if last.get("role") == "assistant" and last.get("state") not in (None, "streaming"):
                return last
            time.sleep(0.2)
        raise GateError(f"the answer to {text!r} did not end within {seconds} s")

    def type_in_pane(self, text):
        data = base64.b64encode(text.encode()).decode()
        self.win.owner.call(3, "input", tab_id=self.tab(), data=data)


def window(keyring, scenario="echo", extra_env=None):
    return kit.AiWindow(APP, scenario=scenario, fault=FAULT, keyring=keyring, extra_env=extra_env, keep=KEEP)


def k1(_work):
    with kit.PrivateKeyring() as keyring, window(keyring) as win:
        store_key(keyring, win.model_url)
        session = Session(win)
        status = session.key_status(kit.CLOUD)
        turn = session.ask("say something", kit.CLOUD)
        posts = win.model_log.completions()
        request = json.dumps(posts[-1]) if posts else ""
        auth = {k.lower(): v for k, v in (posts[-1]["headers"] if posts else {}).items()}.get("authorization")
        ok = (
            status == {"stored": True, "keyring": "available"}
            and turn.get("state") == "done"
            and auth == f"Bearer {KEY}"
            and request.count(KEY) == 1
        )
        check(
            "K1",
            ok,
            f"key status {status}, turn state {turn.get('state')!r} error {turn.get('error')!r}, "
            f"Authorization {'Bearer KEY' if auth == f'Bearer {KEY}' else auth!r}, key in the request "
            f"{request.count(KEY)} times",
        )


def k2(_work):
    with kit.PrivateKeyring() as keyring, window(keyring) as win, kit.FakeModel("echo") as second:
        store_key(keyring, win.model_url)
        session = Session(win)
        session.key_status(kit.CLOUD)
        config = Path(win.config_path)
        text = config.read_text(encoding="utf-8")
        moved, count = re.subn(
            r"(<ai_model><name>cloud-large</name>.*?<url>)[^<]*(</url>)",
            lambda m: m.group(1) + second.url + m.group(2),
            text,
            flags=re.DOTALL,
        )
        if count != 1:
            raise GateError(f"config.xml has no cloud-large entry to move ({count} found)")
        config.write_text(moved, encoding="utf-8")
        status = kit.wait_for(lambda: (s := session.key_status(kit.CLOUD)).get("stored") is False and s, 10, 0.25)
        turn = session.ask("say something", kit.CLOUD)
        asked = len(second.log.requests())
        ok = status and turn.get("state") == "failed" and turn.get("error") == NO_KEY_HERE and asked == 0
        check(
            "K2",
            ok,
            f"key status after the edit {status or session.key_status(kit.CLOUD)}, turn {turn.get('state')!r} "
            f"error {turn.get('error')!r}, the second fake asked {asked} times",
        )


def k3(_work):
    with kit.PrivateKeyring(secrets=False) as keyring, window(keyring, scenario="propose") as win:
        session = Session(win)
        status = session.key_status(kit.CLOUD)
        cloud = session.ask("say something", kit.CLOUD)
        local = session.ask("find the five biggest files in my home folder", kit.LOCAL)
        ok = (
            status.get("keyring") == "missing"
            and cloud.get("state") == "failed"
            and cloud.get("error") == NO_KEYRING
            and local.get("state") == "done"
            and local.get("text") == PROPOSE_TEXT
        )
        check(
            "K3",
            ok,
            f"key status {status}; cloud-large {cloud.get('state')!r} error {cloud.get('error')!r}; local-fast "
            f"{local.get('state')!r} text {local.get('text')!r}",
        )


def files_holding(folder, needle):
    found = []
    for path in Path(folder).rglob("*"):
        if path.is_file() and not path.is_symlink():
            try:
                if needle in path.read_bytes():
                    found.append(str(path.relative_to(folder)))
            except OSError:
                continue
    return found


def k4(_work):
    with kit.PrivateKeyring() as keyring, window(keyring) as win:
        store_key(keyring, win.model_url)
        session = Session(win)
        session.ask("say something", kit.CLOUD)
        win.fake.set_scenario("http-401")
        session.ask("say something again", kit.CLOUD)
        win.fake.set_scenario("propose")
        session.ask("find the five biggest files in my home folder", kit.LOCAL)
        conversation = json.dumps(session.call("ai_conversation", tab_id=session.tab()))
        time.sleep(1.0)  # the record and logs catch up
        own = Path(win.work)
        places = {
            "the control record": KEY_BYTES in Path(win.record_path).read_bytes()
            if Path(win.record_path).exists()
            else False,
            "the window's stderr": KEY_BYTES in Path(win.error_file).read_bytes(),
            "the owner replies": any(KEY in reply for reply in session.replies),
            "ai_conversation": KEY in conversation,
            "config.xml": KEY_BYTES in Path(win.config_path).read_bytes(),
        }
        found = [name for name, there in places.items() if there] + files_holding(own, KEY_BYTES)
        check("K4", not found, f"the key is in: {', '.join(found)}")


def k5(_work):
    env = {"GATE_VALUE": KEY}
    with kit.PrivateKeyring() as keyring, window(keyring, extra_env=env) as win:
        store_key(keyring, win.model_url)
        session = Session(win)
        session.ask("say something", kit.CLOUD)
        session.type_in_pane("printf 'value: %s\\n' \"$GATE_VALUE\"\r")
        time.sleep(1.5)
        session.ask("what did that print?", kit.LOCAL)
        posts = win.model_log.completions()
        body = json.dumps(posts[-1].get("body")) if posts else ""
        ok = KEY not in body and "printf 'value: %s" in body.replace('\\"', '"').replace("\\\\", "\\")
        check(
            "K5",
            ok,
            f"the last request's body holds the key: {KEY in body}; holds the printf line: "
            f"{'printf' in body}; body starts {body[:200]!r}",
        )


CHECKS = {"C1": c1, "C2": c2, "K1": k1, "K2": k2, "K3": k3, "K4": k4, "K5": k5}


def main():
    if FAULT is not None and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    chosen = [ONLY] if ONLY else list(CHECKS)
    for number in chosen:
        work = Path(tempfile.mkdtemp(prefix="boltty-ai-config-"))
        try:
            CHECKS[number](work)
        except (
            GateError,
            kit.Fail,
            KeyError,
            IndexError,
            TypeError,
            ValueError,
            OSError,
            subprocess.CalledProcessError,
        ) as error:
            if number not in results:
                check(number, False, str(error))
        finally:
            if not KEEP:
                subprocess.run(["rm", "-rf", str(work)], check=False)
    passed = all(results.get(number) for number in chosen)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
