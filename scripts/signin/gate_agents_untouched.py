#!/usr/bin/python3
"""Gate: coding agents are not touched by sign-ins, prompts, windows, compaction or saved conversations
(designs/signin-prompts-plan.md section 8, checks 74 to 76, and 46).

Usage: gate_agents_untouched.py [--app PATH] [--fault NAME] [--only 74,75,76] [--keep]

74 and 75 run real windows (scripts/side-tabs/side_window.py: a private Xvfb, HOME, XDG folders and keyring, the
control record) with a config.json the gate writes, holding two agent tools:
  "Alpha recorder"  command and acp_command <work>/alpha.sh, which runs record_agent.py --record <work>/alpha.jsonl --exec 6
                    /usr/bin/python3 fake_acp_agent.py --scenario echo-prompt --log <work>/fake.log "$@" (an ACP
                    agent in Blocks)
  "Beta recorder"   command <work>/beta.sh, which runs record_agent.py --record <work>/beta.jsonl --exec 2 /bin/sleep 600 "$@"
                    (an agent on its own screen)
Wrapper scripts keep each command under the 256 bytes an agent command may hold and pass on every argument; the
recorder writes down anything a window added and starts the agent without it, so an added option shows as a changed
command line rather than as an agent that would not start.
Each is started with Ctrl+Shift+G, its name and Enter. record_agent.py writes the command line, the environment's names
and the folder it was started with; the fake ACP agent logs the initialize and session/new requests it receives.

The "plain" window has nothing of this plan set. The "full" window has every setting of the plan set to a value that is
not its default (the default prompt edited, every prompt level with mode replace, model entries over key and sign-in
routes with prompt, tools and context_window, every compaction, retry, tool and conversation key) and holds both
sign-in records in its keyring. PATH starts with stand-ins for `claude` and `grok` that record any start, then the
pin's folder. The scratch folder's path is replaced by <WORK> before comparing.

Expected values, fixed before the build (2026-12-09):
  74 untouched   in both windows both agents start (a record each within 10 s; session/new in the fake's log); the
                 full window's records equal the plain window's: Alpha's and Beta's argv, the names of their
                 environment and their folder, and the params of initialize and of session/new, byte for byte. This
                 also covers check 46 for agents: nothing of the plan reaches what an agent is sent. Fault
                 agent-gets-prompt (a system prompt option added to an agent's command).
  75 agents-page with the full config plus system_prompt, system_prompt_mode and prompt_flag inside Alpha's entry: the
                 window starts; Settings > Agents, turned through from top to bottom, draws exactly the settings rows main
                 (e99d4dc) draws with the plain config of this check: AGENTS_ROWS (the row without a key, then
                 agent_pane_access, the two tools' acp_command, resume_command and
                 resume_conversation_command rows and the five notify_* rows;
                 recorded 2026-12-09, replacing a first list taken with another config and without turning the page) and no control
                 whose label holds "prompt", "Prompt", "Sign in" or "sign-in"; within 5 s the window's notice names
                 system_prompt, system_prompt_mode and prompt_flag; Alpha still starts with the plain argv. Fault
                 agents-prompt-key-ok (the agents entry takes system_prompt).
  76 no-reach    `boltty-cli mcp` beside --app, with the full config, answers tools/list with exactly today's 13 tools
                 (MCP_TOOLS); on a server holding both sign-ins, a connection that has not authenticated as the owner
                 gets permission_denied "owner operation" for ai_signin_status, ai_signin_start, ai_signout,
                 ai_conversation and ai_models_set; the `claude` and `grok` stand-ins recorded no start in 74, 75 or
                 76. Fault mcp-signin-status (an MCP tool that reads the sign-in state).
"""

import json
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "side-tabs"))
sys.path.insert(0, str(HERE.parent / "window-chrome"))
sys.path.insert(0, str(HERE.parent / "agent-view"))
import signin_kit as sk
from side_window import SideWindow

FAULTS = {
    "agent-gets-prompt": ["74"],
    "agents-prompt-key-ok": ["75"],
    "mcp-signin-status": ["76"],
}
G = sk.Gate("gate-agents-untouched", FAULTS)
FAKE_AGENT = HERE.parent / "agent-view/fake_acp_agent.py"
RECORDER = HERE / "record_agent.py"
MCP_TOOLS = [
    "close_tab",
    "events",
    "get_output",
    "input_state",
    "list_blocks",
    "list_tabs",
    "open_tab",
    "paste",
    "run",
    "screen",
    "send_key",
    "wait",
    "wait_input",
]
AGENTS_ROWS = [
    "",
    "agent_pane_access",
    "agents.0.acp_command",
    "agents.0.resume_command",
    "agents.0.resume_conversation_command",
    "agents.1.acp_command",
    "agents.1.resume_command",
    "agents.1.resume_conversation_command",
    "notify_card_seconds",
    "notify_corner",
    "notify_done",
    "notify_needs_you",
    "notify_stopped",
]
OWNER_ONLY = ("permission_denied", "owner operation")


def agents(folder, extra_alpha=None):
    """The two tools. Each command is a short wrapper script in the window's folder (an agent command holds at most 256
    bytes), which passes on every argument it is given, so anything a window adds to the command line is recorded."""
    scripts = {
        "alpha": f"/usr/bin/python3 {FAKE_AGENT} --scenario echo-prompt --log {folder / 'fake.log'}",
        "beta": "/bin/sleep 600",
    }
    for name, program in scripts.items():
        script = folder / f"{name}.sh"
        script.write_text(
            f"#!/bin/sh\nexec /usr/bin/python3 {RECORDER} --record {folder / (name + '.jsonl')} "
            f'--exec {len(program.split())} {program} "$@"\n',
            encoding="utf-8",
        )
        script.chmod(0o755)
    alpha, beta = str(folder / "alpha.sh"), str(folder / "beta.sh")
    first = {"name": "Alpha recorder", "command": alpha, "acp_command": alpha, **(extra_alpha or {})}
    return [first, {"name": "Beta recorder", "command": beta}]


def full_settings():
    """Every setting of the plan, each away from its default."""
    models = [
        {
            "name": "key/anthropic/mid-model",
            "kind": "cloud",
            "provider": "anthropic",
            "protocol": "anthropic",
            "url": "https://api.anthropic.com",
            "model": "mid-model",
            "prompt": "Model prompt K.",
            "prompt_mode": "replace",
            "tools": False,
            "context_window": 150000,
        },
        {
            "name": "signin/anthropic/mid-model",
            "kind": "cloud",
            "provider": "anthropic",
            "protocol": "anthropic",
            "url": "https://api.anthropic.com",
            "model": "mid-model",
            "auth": "anthropic",
            "prompt": "Model prompt S.",
            "prompt_mode": "replace",
            "context_window": 120000,
        },
        {
            "name": "signin/xai/x-model",
            "kind": "cloud",
            "provider": "xai",
            "protocol": "responses",
            "url": "https://api.x.ai/v1",
            "model": "x-model",
            "auth": "xai",
        },
    ]
    return {
        "ai_models": models,
        "ai_default": models[1]["name"],
        "ai_ask_model": models[2]["name"],
        "ai_panel_model": models[0]["name"],
        "ai_default_prompt": "Edited default prompt.",
        "ai_system_prompt": "Global prompt for every agent there is.",
        "ai_system_prompt_mode": "replace",
        "ai_ask_prompt": "Ask prompt.",
        "ai_ask_prompt_mode": "replace",
        "ai_panel_prompt": "Panel prompt.",
        "ai_panel_prompt_mode": "replace",
        "ai_provider_prompts": {"anthropic": {"prompt": "Provider prompt.", "mode": "replace"}},
        "ai_tool_turns": 2,
        "ai_auto_compact": False,
        "ai_compact_at": 60,
        "ai_compact_keep_tokens": 2000,
        "ai_compact_idle_minutes": 30,
        "ai_compact_idle_share": 20,
        "ai_retry_max": 1,
        "ai_conversation_days": 3,
        "ai_conversation_mib": 16,
    }


def plant_signins(keyring):
    far = int(time.time()) + 86400
    for provider, item in sk.RECORDS.items():
        record = {
            "access_token": f"{provider}-GATEACCESS-untouched",
            "refresh_token": f"{provider}-GATEREFRESH-untouched",
            "expires_at": far,
            "email": "sam@example.com",
        }
        keyring.store(json.dumps(record), **item)


class Window:
    """A side window with the gate's config.json, a private keyring and the stand-ins first on PATH."""

    def __init__(self, app, fault, keep, settings, extra_alpha=None, signins=False):
        self.app, self.fault, self.keep = Path(app), fault, keep
        self.settings, self.extra_alpha, self.signins = settings, extra_alpha, signins

    def __enter__(self):
        self.root = sk.scratch("boltty-untouched-")
        self.keyring = sk.kit.PrivateKeyring().__enter__()
        if self.signins:
            plant_signins(self.keyring)
        bin_dir, self.started_log = sk.stand_ins(self.root / "stand-ins")

        def config_file(work):
            config = {
                "post_ai": False,
                "new_window_panes": 1,
                "restore_layout": False,
                "agents": agents(work, self.extra_alpha),
                **self.settings,
            }
            path = work / "config.json"
            path.write_text(json.dumps(config), encoding="utf-8")
            return path

        env = {**self.keyring.env(), "PATH": f"{bin_dir}:{self.app.parent}:/usr/bin:/bin"}
        self.win = SideWindow(
            self.root / "w", self.app, {}, fault=self.fault, keep=self.keep, config_file=config_file, extra_env=env
        )
        sk.wait_for(lambda: self.win.screen("main-window"), 20)
        time.sleep(1)
        return self

    def start_agent(self, name):
        before = len(self.win.panes())
        self.win.key("ctrl+shift+g")
        if not sk.wait_for(lambda: (self.win.screen("agent-picker") or {}).get("controls"), 3):
            raise sk.Fail("Ctrl+Shift+G opened no picker")
        self.win.type(name.split()[0])
        time.sleep(0.3)
        self.win.key("Return")
        sk.wait_for(lambda: len(self.win.panes()) == before + 1, 5)

    def records(self, which):
        path = self.win.work / f"{which}.jsonl"
        if not path.exists():
            return []
        return [json.loads(line) for line in path.read_text().splitlines() if line.strip()]

    def acp(self):
        path = self.win.work / "fake.log"
        if not path.exists():
            return {}
        found = {}
        for line in path.read_text().splitlines():
            try:
                entry = json.loads(line)
            except ValueError:
                continue
            msg = entry.get("msg") or {}
            if entry.get("dir") == "in" and msg.get("method") in ("initialize", "session/new"):
                found.setdefault(msg["method"], msg.get("params"))
        return found

    def normal(self, value):
        return json.loads(json.dumps(value).replace(str(self.win.work), "<WORK>").replace(str(self.root), "<ROOT>"))

    def started(self):
        return self.started_log.read_text().splitlines() if self.started_log.exists() else []

    def __exit__(self, *exc):
        try:
            self.win.close()
        finally:
            self.keyring.__exit__(None, None, None)
            if not self.keep:
                shutil.rmtree(self.root, ignore_errors=True)
        return False


def run_agents(w):
    """Starts both agents; returns the normalised (alpha, beta, acp) or raises."""
    w.start_agent("Alpha recorder")
    if not sk.wait_for(lambda: w.records("alpha") and w.acp().get("session/new") is not None, 10):
        raise sk.Fail(f"Alpha did not start in Blocks (records {len(w.records('alpha'))}, acp {sorted(w.acp())})")
    w.start_agent("Beta recorder")
    if not sk.wait_for(lambda: w.records("beta"), 10):
        raise sk.Fail("Beta did not start")
    return w.normal(w.records("alpha")[0]), w.normal(w.records("beta")[0]), w.normal(w.acp())


@G.check("74", "untouched")
def c74(g, app, fault, keep):
    wrong, seen = [], {}
    for label, settings, signins in (("plain", {}, False), ("full", full_settings(), True)):
        with Window(app, fault, keep, settings, signins=signins) as w:
            seen[label] = run_agents(w)
            if w.started():
                wrong.append(f"{label}: a stand-in was started: {w.started()}")
    for index, part in enumerate(("Alpha's start", "Beta's start", "the ACP requests")):
        if seen["plain"][index] != seen["full"][index]:
            wrong.append(
                f"{part} differs: plain {json.dumps(seen['plain'][index])[:300]} full {json.dumps(seen['full'][index])[:300]}"
            )
    g.say("74", wrong)


def notice_text(win):
    lines = {}
    for line in win.records():
        if line.get("record") == "landmark" and line.get("name") == "notice":
            lines[line.get("index", 0)] = line
    return " ".join(str(l.get("text") or "") for l in lines.values() if any((l.get("box") or [0, 0, 0, 0])[2:]))


def agents_page_rows(win, gas):
    """Every settings-row key Settings > Agents draws, collected while the page is turned from top to bottom with the
    wheel (a row's landmark is written while it is in view)."""
    seen = set()
    box = win.landmark_box("settings-panel") or [0, 0, 800, 600]
    x, y = box[0] + box[2] * 2 // 3, box[1] + box[3] // 2
    for down in (False, True):
        for _ in range(30):
            seen |= {
                str(line.get("key"))
                for line in gas.landmark_lines(win, "settings-row").values()
                if gas.shown(line.get("box"))
            }
            win.wheel(x, y, 2, down=down)
            time.sleep(0.1)
    seen |= {
        str(line.get("key")) for line in gas.landmark_lines(win, "settings-row").values() if gas.shown(line.get("box"))
    }
    return sorted(seen)


@G.check("75", "agents-page")
def c75(g, app, fault, keep):
    wrong = []
    extra = {"system_prompt": "Be a pirate.", "system_prompt_mode": "replace", "prompt_flag": "--system-prompt"}
    with Window(app, fault, keep, {}, signins=False) as plain:
        alpha_plain = plain.normal(run_agents(plain)[0])
    with Window(app, fault, keep, full_settings(), extra_alpha=extra, signins=True) as w:
        named = sk.wait_for(lambda: all(k in notice_text(w.win) or k in w.win.errors() for k in extra), 5)
        if not named:
            wrong.append(f"the notice does not name all of {list(extra)}: {notice_text(w.win)!r}")
        sys.path.insert(0, str(HERE.parent / "agent-view"))
        import gate_agent_settings as gas

        gas.open_page(w.win, "Agents")
        time.sleep(1.5)
        rows = agents_page_rows(w.win, gas)
        if rows != AGENTS_ROWS:
            wrong.append(f"Settings > Agents rows {rows}, want {AGENTS_ROWS}")
        labels = [str(c.get("label")) for c in (w.win.screen("settings") or {}).get("controls", [])]
        bad = [lab for lab in labels if any(word in lab for word in ("prompt", "Prompt", "Sign in", "sign-in"))]
        if bad:
            wrong.append(f"controls on the Agents page: {bad}")
        gas.close_settings(w.win)
        alpha = w.normal(run_agents(w)[0])
        if alpha["argv"] != alpha_plain["argv"]:
            wrong.append(f"Alpha's command changed: {alpha['argv']} vs {alpha_plain['argv']}")
        if w.started():
            wrong.append(f"a stand-in was started: {w.started()}")
    g.say("75", wrong)


def mcp_tools(app, work):
    (work / "config/boltty").mkdir(parents=True, exist_ok=True)
    (work / "config/boltty/config.json").write_text(json.dumps({"post_ai": False, **full_settings()}), encoding="utf-8")
    (work / "run").mkdir(mode=0o700, exist_ok=True)
    bin_dir, log = sk.stand_ins(work / "stand-ins")
    lines = [
        {
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": {"name": "gate", "version": "1"},
            },
        },
        {"jsonrpc": "2.0", "method": "notifications/initialized"},
        {"jsonrpc": "2.0", "id": 2, "method": "tools/list"},
    ]
    env = {
        "HOME": str(work),
        "XDG_RUNTIME_DIR": str(work / "run"),
        "XDG_CONFIG_HOME": str(work / "config"),
        "PATH": f"{bin_dir}:/usr/bin:/bin",
        "LANG": "C.UTF-8",
    }
    if os.environ.get("BOLTTY_CONTROL_FAULT"):
        env["BOLTTY_CONTROL_FAULT"] = os.environ["BOLTTY_CONTROL_FAULT"]
    done = subprocess.run(
        [str(Path(app).with_name("boltty-cli")), "mcp"],
        input="".join(json.dumps(m) + "\n" for m in lines),
        env=env,
        capture_output=True,
        text=True,
        timeout=20,
        check=False,
    )
    for line in done.stdout.splitlines():
        try:
            message = json.loads(line)
        except ValueError:
            continue
        if message.get("id") == 2:
            return sorted(t["name"] for t in (message.get("result") or {}).get("tools", [])), log
    raise sk.Fail(f"boltty-cli mcp gave no tools/list answer: {done.stdout[:200]!r} {done.stderr[:200]!r}")


@G.check("76", "no-reach")
def c76(g, app, fault, keep):
    wrong, work = [], sk.scratch("boltty-untouched-76-")
    if fault:
        os.environ["BOLTTY_CONTROL_FAULT"] = fault
    try:
        tools, log = mcp_tools(app, work)
        if tools != MCP_TOOLS:
            wrong.append(f"boltty mcp's tools {tools}, want {MCP_TOOLS}")
        if log.exists() and log.read_text().strip():
            wrong.append(f"boltty mcp started a stand-in: {log.read_text().strip()}")
        with sk.kit.PrivateKeyring() as keyring, sk.Fake(work / "fake") as fake:
            plant_signins(keyring)
            with sk.Server(app, fake, keyring, fault, keep) as server:
                stranger = sk.kit_conn(server.sock)
                server.conns.append(stranger)
                for op, args in (
                    ("ai_signin_status", {"provider": "anthropic"}),
                    ("ai_signin_start", {"provider": "xai"}),
                    ("ai_signout", {"provider": "anthropic"}),
                    ("ai_conversation", {"tab_id": "t1"}),
                    ("ai_models_set", {"ai_models": [], "ai_default": None}),
                ):
                    reply = stranger.ask(4, op, **args)
                    got = ((reply.get("error") or {}).get("code"), (reply.get("error") or {}).get("message"))
                    if reply.get("ok") or got != OWNER_ONLY:
                        wrong.append(f"{op} from a stranger: {reply.get('error') or 'answered'}")
                if server.started():
                    wrong.append(f"a stand-in was started: {server.started()}")
                if fake.requests():
                    wrong.append(f"the stand-in provider was contacted: {[r['path'] for r in fake.requests()]}")
    finally:
        sk.remove_folder(work, keep)
    g.say("76", wrong)


if __name__ == "__main__":
    sys.exit(G.main(sys.argv[1:]))
