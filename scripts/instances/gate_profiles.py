#!/usr/bin/env python3
"""Instance profile gate: Full and Light profiles, Light window greying and profile switching.

Usage: gate_profiles.py [--app WINDOW] [--server SERVER] [--cli CLI] [--fault NAME] [--only L1,L9] [--keep]

Every run uses private servers, sockets, HOME, XDG folders (gate_work.work_folder) and private Xvfb displays
(300 to 399), under the window-gate lock; nothing touches the user's own Boltty server or display.

Fixed contract strings (from mockups/instances-windows.html and designs/2.5-decisions.md):
  Light refusal (API permission_denied, CLI stderr):
    "This server is a Light instance (NAME): the agent API and AI help are off. Settings > Servers changes its profile."
  Light disabled reason (window tooltips, input note, palette rows, remote Light overlap):
    "Off on the Light server NAME"
  Settings > AI help opened from a Light window:
    editable, with note "Off on the Light server NAME. Changes here apply to Full servers." and button "Open Servers".
  Settings > Agents opened from a Light window:
    rows disabled, with note "Off on the Light server NAME. Settings > Servers changes its profile." and button
    "Open Servers".
  Full -> Light dialog (when ACP agents run):
    title "Make NAME a Light server?", text names "N agents in Blocks view" and "Shells keep running.", buttons
    "Keep Full" (focused) and "Make it Light".
  v3 profile_set {profile: "full"|"light"} -> {profile, post_ai, ended_agents}.

Checks, expected results fixed before the build:
  L1  light-agent-refused      On Light instance "agents", non-owner v1 and v4 hello return profile "light" and
                               capabilities []; non-owner agent ops (v1 open_tab/list_tabs/run/get_output/wait,
                               v2 view/actions, v4 screen/send_key/paste/events/audit) all return permission_denied
                               with the Light refusal text; a pane's own session verb still works.
  L2  light-post-ai-forced     Owner v3 hello reports instance "agents", profile "light", post_ai true; owner v4
                               post_ai {enabled: false} replies ok with post_ai still true; non-owner agent ops and
                               owner ai_models_set remain refused with the Light refusal text.
  L3  light-ai-refused         With a FakeModel configured, owner v4 ai_models_set, ai_ask and ai_test on Light
                               instance "agents" return permission_denied with the Light refusal text; FakeModel logs
                               zero HTTP requests.
  L4  light-mcp-and-hook       Even with questions_in_post_ai = true, boltty-cli --instance agents mcp exits 2 with
                               the Light refusal text on stderr; boltty-cli --instance agents hook ask prints "ask"
                               on stdout and the Light refusal text on stderr without waiting; raw v4 ask returns
                               permission_denied with the Light refusal text.
  L5  light-acp-refused        Owner v4 agent_start on Light instance "agents" returns permission_denied with the
                               Light refusal text and never spawns the fake ACP agent; agent_events returns
                               events [] with light true.
  L6  light-session-verbs      Through boltty-cli --instance agents: new, has, ls, send, capture, wait --exit, rename
                               and kill all work as on main; logs are written under $XDG_STATE_HOME/boltty/logs/agents/
                               by default.
  L7  profile-switch-live      On running Full instance "work" with an agent grant, a running ACP agent, a slow AI
                               request and a plain shell: owner v3 profile_set {profile: "light"} replies
                               {profile: "light", post_ai: true, ended_agents: 1}, revokes grants, ends the ACP agent,
                               disconnects the AI stream, refuses agent ops, keeps the plain shell alive (same pid)
                               and writes profile="light" to config.xml. profile_set {profile: "full"} replies
                               {profile: "full", post_ai: false, ended_agents: 0}, keeps grants off, restores agent
                               hello capabilities and writes profile="full" to config.xml.
  L8  profile-survives-handover Light instance "agents" keeps instance "agents", profile "light", empty non-owner
                               capabilities and agent refusal across a server handover (update_server), with same
                               server pid and shell pid.
  L9  light-window-greying     A window on Light instance "agents": title-bar chip "agents · Light", window title
                               "agents · Boltty"; Ask, Agent, Help panel, Agent access and Agents tab are disabled
                               with tooltip "Off on the Light server agents"; Shell, Files and Changes stay enabled;
                               landmark light-reason shows "Off on the Light server agents"; XFixes pointer over
                               disabled controls is OperationNotAllowed; clicks and Ctrl+Shift+H/G open nothing;
                               palette agent rows are disabled with the reason; Settings > Agents is disabled with
                               note and "Open Servers"; Settings > AI help is editable with its Light note and
                               "Open Servers".
  L10 light-no-ai-card         With no post_ai and no ai_features_asked in config.xml, a window on Light instance
                               "agents" does not show the ai-first-start card within 3 s, leaves config.xml without
                               either key and delivers typed text directly to the shell.
  L11 profile-switch-dialog    On Full instance "agents" with 2 running ACP agents and 1 shell: clicking Light in
                               Settings > Servers opens "Make agents a Light server?" ("2 agents in Blocks view",
                               "Shells keep running.", Keep Full focused, Make it Light). Enter and Esc keep Full and
                               both agents alive; clicking Make it Light ends both agents, keeps the shell alive and
                               switches the window to Light greying.
  L12 remote-light-window      A remote window connected over private sshd to a remote Light instance "agents"
                               (--connect gate --instance agents): title-bar chip "gate · agents"; Files and Changes
                               disabled with "Not for a remote host yet"; Ask, Agent, Help panel, Agent access and
                               Agents tab disabled with "Off on the Light server agents" (Light reason wins on
                               overlap); XFixes pointer over disabled Ask is OperationNotAllowed.
  L13 main-profile-switch      main (no instances configured) with a shell: owner v3 profile_set {profile: "light"}
                               replies profile "light" and post_ai true; then owner hello says profile "light", a
                               non-owner v1 hello says profile "light" with capabilities [], non-owner v1 list_tabs is
                               permission_denied with the Light refusal text for main, and config.xml's top-level
                               <profile> is "light". It stays so after `boltty-cli server restart` (same server pid,
                               the shell alive) and after `boltty-cli server reset` (a new server, read from the
                               config). profile_set {profile: "full"} replies profile "full" and post_ai false; then
                               hello says "full", non-owner capabilities are not empty, list_tabs is ok and the
                               top-level <profile> is "full". `boltty-cli instance profile main light` and then
                               `... main full` (exit 0 each) give the same two states on the running server.

Planted faults (BOLTTY_CONTROL_FAULT / BOLTTY_GATE_FAULT), each with the check that must FAIL:
  light-agent-allowed          L1
  light-window-lifts           L2
  light-model-called           L3
  light-mcp-allowed            L4
  light-acp-started            L5
  light-blocks-owner           L6
  profile-switch-keeps-grants  L7
  profile-lost-on-handover     L8
  light-window-not-greyed      L9
  light-shows-ai-card          L10
  profile-dialog-missing       L11
  remote-light-not-greyed      L12
  main-profile-ignored         L13

Prints "PASS Ln name" or "FAIL Ln name: why" per check, then "gate-profiles: PASS" (exit 0) or
"gate-profiles: FAIL ..." (exit 1).
"""

from __future__ import annotations

import argparse
import base64
import os
import shutil
import signal
import sys
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any
from xml.etree import ElementTree

HERE = Path(__file__).resolve().parent
SCRIPTS = HERE.parent
for _folder in (HERE, SCRIPTS, SCRIPTS / "ai-help", SCRIPTS / "agent-view", SCRIPTS / "remote", SCRIPTS / "window-chrome"):
    if str(_folder) not in sys.path:
        sys.path.insert(0, str(_folder))

import cursor_shape
from gate_ai_help import FakeModel
from gate_ssh_transport import Rig
from instances_part_b_kit import (
    REMOTE_LOCAL_REASON,
    REPO,
    SCREEN,
    Expect,
    Fail,
    InstanceSuite,
    agents_light_note,
    ai_help_light_note,
    alive,
    dump_config_xml,
    error_of,
    light_reason,
    light_refusal,
    need,
    parse_instances_xml,
    parse_top_xml,
    private_dir,
    raw_call,
    reconnect,
    shell_pid,
    shown,
    snapshot_rows,
    stage_fresh_binary,
    take_lock,
    wait,
)

GATE = "gate-profiles"
FAKE_ACP = SCRIPTS / "agent-view" / "fake_acp_agent.py"

BASE_WINDOW_CFG: dict[str, Any] = {
    "new_window_panes": 1,
    "restore_layout": False,
    "tools_panel": "on",
    "tab_style": "vertical",
    "command_input": "editor",
    "cursor_blink": "off",
    "animations": False,
}


def _default_models(url: str) -> list[dict[str, Any]]:
    return [
        {
            "name": "local-fast",
            "kind": "local",
            "server": "lmstudio",
            "protocol": "openai",
            "url": url,
            "model": "qwen3-coder-30b-a3b",
        }
    ]


def _agent_models_xml(url: str) -> list[dict[str, Any]]:
    return [
        {
            "name": "local-fast",
            "kind": "local",
            "server": "lmstudio",
            "protocol": "openai",
            "url": url,
            "model": "qwen3-coder-30b-a3b",
        }
    ]


# ---------------------------------------------------------------- L1 to L8 (server and CLI)


def check_l1(suite: InstanceSuite, expect: Expect) -> None:
    refusal = light_refusal("agents")
    with suite.env(instances=[{"name": "agents", "profile": "light"}]) as env:
        _, owner, _ = env.start_server("agents")
        tab = env.open_shell(owner, allow_agent=True, name="base")
        agent = env.agent_conn("agents")

        for version in (1, 4):
            reply = raw_call(agent, version, "hello")
            result = reply.get("result") or {}
            expect.that(reply.get("ok") is True, f"v{version} agent hello failed: {reply}")
            expect.equal(f"v{version} hello profile", result.get("profile"), "light")
            expect.equal(f"v{version} hello capabilities", result.get("capabilities"), [])

        agent_ops: list[tuple[int, str, dict[str, Any]]] = [
            (1, "open_tab", {"rows": 24, "cols": 80, "allow_agent": True}),
            (1, "list_tabs", {}),
            (1, "run", {"tab_id": tab, "argv": ["/bin/true"], "cwd": str(env.home)}),
            (1, "get_output", {"tab_id": tab, "command_id": "1", "offset": 0, "limit": 64}),
            (1, "wait", {"tab_id": tab, "command_id": "1", "timeout_ms": 100}),
            (2, "view", {"tab_id": tab}),
            (2, "actions", {}),
            (4, "screen", {"tab_id": tab}),
            (4, "send_key", {"tab_id": tab, "key": "Enter"}),
            (4, "paste", {"tab_id": tab, "text": "x"}),
            (4, "events", {"after": 0, "tab_id": tab, "timeout_ms": 50}),
            (4, "audit", {"limit": 10}),
        ]
        for version, op, args in agent_ops:
            reply = raw_call(agent, version, op, **args)
            expect.equal(f"non-owner v{version} {op}", error_of(reply), ("permission_denied", refusal))

        # A pane's own session verb (pane_commands) is a session operation, not the agent API: it must succeed.
        pane_replies = env.pane_client(owner, [{"v": 4, "op": "session_new", "name": "pane-child"}], label="l1-pane")
        first = pane_replies[0] if pane_replies and isinstance(pane_replies[0], dict) else {}
        expect.that(first.get("ok") is True, f"pane session_new on Light failed: {first}")

        # No refused agent open_tab created an extra pane.
        tabs = owner.call(1, "list_tabs").get("tabs") or []
        names = [s.get("name") for s in owner.call(3, "session_list").get("sessions", [])]
        expect.that("pane-child" in names, f"pane-child missing from session_list: {names}")
        expect.that(len(tabs) <= 3, f"unexpected panes after refused open_tab: {len(tabs)}")


def check_l2(suite: InstanceSuite, expect: Expect) -> None:
    refusal = light_refusal("agents")
    with suite.env(instances=[{"name": "agents", "profile": "light"}]) as env:
        _, owner, _ = env.start_server("agents")
        hello = owner.call(3, "hello")
        expect.equal("owner hello instance", hello.get("instance"), "agents")
        expect.equal("owner hello profile", hello.get("profile"), "light")
        expect.equal("owner hello post_ai", hello.get("post_ai"), True)

        lift = raw_call(owner, 4, "post_ai", enabled=False)
        expect.that(lift.get("ok") is True, f"post_ai reply: {lift}")
        expect.equal("post_ai stays forced on Light", (lift.get("result") or {}).get("post_ai"), True)

        agent = env.agent_conn("agents")
        expect.equal("non-owner list_tabs after post_ai(false)", error_of(raw_call(agent, 1, "list_tabs")), ("permission_denied", refusal))
        ai_reply = raw_call(owner, 4, "ai_models_set", ai_models=[], ai_default=None)
        expect.equal("owner ai_models_set after post_ai(false)", error_of(ai_reply), ("permission_denied", refusal))


def check_l3(suite: InstanceSuite, expect: Expect) -> None:
    refusal = light_refusal("agents")
    with (
        FakeModel(scenario="propose") as fake,
        suite.env(
            instances=[{"name": "agents", "profile": "light"}],
            ai_models=_agent_models_xml(fake.url),
        ) as env,
    ):
        _, owner, _ = env.start_server("agents")
        tab = env.open_shell(owner)
        models = _default_models(fake.url)
        calls: list[tuple[str, dict[str, Any]]] = [
            ("ai_models_set", {"ai_models": models, "ai_default": "local-fast"}),
            ("ai_ask", {"tab_id": tab, "feature": "ask", "text": "list files", "attach": None, "branch": "main", "model": None}),
            ("ai_test", {"model": "local-fast"}),
        ]
        for op, args in calls:
            reply = raw_call(owner, 4, op, **args)
            expect.equal(f"owner {op} on Light", error_of(reply), ("permission_denied", refusal))
        time.sleep(2.0)
        expect.equal("FakeModel HTTP requests", len(fake.log.requests()), 0)


def check_l4(suite: InstanceSuite, expect: Expect) -> None:
    refusal = light_refusal("agents")
    with suite.env(
        config={"questions_in_post_ai": True},
        instances=[{"name": "agents", "profile": "light"}],
    ) as env:
        _, owner, _ = env.start_server("agents")
        tab = env.open_shell(owner)

        mcp = env.cli("mcp", instance="agents", input_text="", timeout=15.0)
        expect.equal("mcp exit code", mcp.returncode, 2)
        expect.that(refusal in mcp.stderr, f"mcp stderr missing Light refusal: {mcp.stderr!r}")

        t0 = time.monotonic()
        hook = env.cli("hook", "ask", "--pane", tab, "--text", "Run tests?", "--timeout", "10", instance="agents", timeout=15.0)
        elapsed = time.monotonic() - t0
        expect.equal("hook ask stdout", hook.stdout.strip(), "ask")
        expect.that(refusal in hook.stderr, f"hook ask stderr missing Light refusal: {hook.stderr!r}")
        expect.that(elapsed < 5.0, f"hook ask waited {elapsed:.1f} s instead of refusing immediately")

        agent = env.agent_conn("agents")
        ask_reply = raw_call(agent, 4, "ask", tab_id=tab, text="Run tests?", options=["yes", "no"], timeout_ms=2000)
        expect.equal("raw v4 ask on Light", error_of(ask_reply), ("permission_denied", refusal))


def check_l5(suite: InstanceSuite, expect: Expect) -> None:
    refusal = light_refusal("agents")
    with suite.env(instances=[{"name": "agents", "profile": "light"}]) as env:
        _, owner, _ = env.start_server("agents")
        tab = env.open_shell(owner)
        fake_log = env.work / "acp-l5.log"
        argv = [sys.executable, str(FAKE_ACP), "--scenario", "turn", "--log", str(fake_log)]
        start_reply = raw_call(owner, 4, "agent_start", tab_id=tab, argv=argv, cwd=str(env.home))
        expect.equal("agent_start on Light", error_of(start_reply), ("permission_denied", refusal))

        events_reply = raw_call(owner, 4, "agent_events", after=0, timeout_ms=100)
        expect.that(events_reply.get("ok") is True, f"agent_events reply: {events_reply}")
        result = events_reply.get("result") or {}
        expect.equal("agent_events events", result.get("events"), [])
        expect.equal("agent_events light flag", result.get("light"), True)

        time.sleep(1.5)
        expect.that(not fake_log.exists(), "fake ACP agent log was created on Light instance")


def check_l6(suite: InstanceSuite, expect: Expect) -> None:
    with suite.env(instances=[{"name": "agents", "profile": "light"}]) as env:
        env.start_server("agents")
        made = env.cli("new", "-d", "-s", "work", instance="agents")
        expect.equal("new exit", made.returncode, 0)
        need(made.returncode == 0, f"new -d -s work failed: {made.stderr.strip()}")

        expect.equal("has work", env.cli("has", "work", instance="agents").returncode, 0)
        listed = env.cli("ls", instance="agents")
        expect.equal("ls exit", listed.returncode, 0)
        expect.that("work" in listed.stdout.splitlines(), f"ls missing work: {listed.stdout!r}")

        sent = env.cli("send", "work", "--text", "echo LIGHT-VERB-OK", "--keys", "Enter", instance="agents")
        expect.equal("send exit", sent.returncode, 0)
        expect.that(
            wait(lambda: "LIGHT-VERB-OK" in env.cli("capture", "work", instance="agents").stdout, 6.0),
            "capture did not show LIGHT-VERB-OK",
        )

        wait_tab = env.cli("new", "-d", "-s", "runner", "--", "sh", "-c", "echo RUN-DONE; exit 7", instance="agents")
        expect.equal("new runner exit", wait_tab.returncode, 0)
        waited = env.cli("wait", "runner", "--exit", "--timeout", "10", instance="agents")
        expect.equal("wait --exit", (waited.returncode, waited.stdout.strip()), (0, "7"))

        expect.equal("rename exit", env.cli("rename", "work", "work2", instance="agents").returncode, 0)
        expect.equal("has work2", env.cli("has", "work2", instance="agents").returncode, 0)
        expect.equal("kill work2", env.cli("kill", "work2", instance="agents").returncode, 0)
        expect.equal("has work2 after kill", env.cli("has", "work2", instance="agents").returncode, 1)

        logs_root = env.logs_folder("agents")
        expect.that(
            wait(lambda: logs_root.is_dir() and any(logs_root.rglob("*.log")), 5.0),
            f"Light default logging wrote no .log file under {logs_root}",
        )


def check_l7(suite: InstanceSuite, expect: Expect) -> None:
    refusal = light_refusal("work")
    with (
        FakeModel(scenario="slow") as fake,
        suite.env(
            instances=[{"name": "work", "profile": "full"}],
            ai_models=_agent_models_xml(fake.url),
        ) as env,
    ):
        _, owner, _ = env.start_server("work")
        grant_tab = env.open_shell(owner, allow_agent=True, name="granted")
        acp_tab = owner.call(1, "open_tab", rows=24, cols=80, allow_agent=True)["tab_id"]
        shell_tab = env.open_shell(owner, allow_agent=False, name="keep-shell")
        keep_pid = shell_pid(owner, env.home, shell_tab)

        # Start an ACP agent on acp_tab.
        acp_log = env.work / "acp-l7.log"
        argv = [sys.executable, str(FAKE_ACP), "--scenario", "slow", "--log", str(acp_log)]
        owner.call(4, "agent_start", tab_id=acp_tab, argv=argv, cwd=str(env.home))
        raw_call(owner, 4, "agent_prompt", tab_id=acp_tab, text="hold")
        time.sleep(0.8)
        look = owner.call(3, "agent_look")
        acp_pid = next((s.get("pid") for s in (look.get("sessions") or []) if s.get("tab_id") == acp_tab), None)
        need(acp_pid is not None and alive(acp_pid), f"ACP agent did not start: {look}")

        # Start a slow AI stream on grant_tab.
        owner.call(4, "ai_models_set", ai_models=_default_models(fake.url), ai_default="local-fast")
        owner.call(4, "ai_ask", tab_id=grant_tab, feature="ask", text="slowly", attach=None, branch="main", model=None)
        posts = wait(lambda: fake.log.completions(), 6.0)
        need(posts, "FakeModel received no completion request before Full -> Light")
        req_id = posts[0]["id"]

        # Connect an agent socket before switching.
        agent_before = env.agent_conn("work")
        need(raw_call(agent_before, 1, "list_tabs").get("ok") is True, "agent connection failed on Full")

        # Switch Full -> Light.
        sw_light = raw_call(owner, 3, "profile_set", profile="light")
        expect.that(sw_light.get("ok") is True, f"profile_set light failed: {sw_light}")
        res_light = sw_light.get("result") or {}
        expect.equal("profile_set light reply", (res_light.get("profile"), res_light.get("post_ai"), res_light.get("ended_agents")), ("light", True, 1))

        # Grants revoked, ACP ended, AI stream disconnected, agent socket refused/closed, plain shell alive.
        perm = owner.call(3, "permission_get", tab_id=grant_tab)
        expect.equal("grant revoked on Full -> Light", perm.get("allow_agent"), False)
        expect.that(wait(lambda: not alive(acp_pid), 5.0), f"ACP agent pid {acp_pid} stayed alive")
        end = fake.log.wait_end(req_id, 3.0)
        expect.that(bool(end) and end.get("outcome") == "disconnected", f"slow AI stream did not disconnect: {end}")
        try:
            after_reply = raw_call(agent_before, 1, "list_tabs")
            expect.equal("existing agent socket refused", error_of(after_reply), ("permission_denied", refusal))
        except (Fail, OSError):
            pass  # Socket closed on switch is equally valid.
        expect.that(alive(keep_pid), f"plain shell pid {keep_pid} ended on Full -> Light")
        owner.call(3, "input", tab_id=shell_tab, data=base64.b64encode(b"echo STILL-ALIVE-L7\r").decode())
        expect.that(
            wait(lambda: any("STILL-ALIVE-L7" in r for r in snapshot_rows(owner, shell_tab)), 5.0),
            "plain shell stopped answering after Full -> Light",
        )
        expect.equal("config.xml profile after light", parse_instances_xml(env.config_path).get("work", {}).get("profile"), "light")

        # Switch Light -> Full.
        sw_full = raw_call(owner, 3, "profile_set", profile="full")
        expect.that(sw_full.get("ok") is True, f"profile_set full failed: {sw_full}")
        res_full = sw_full.get("result") or {}
        expect.equal("profile_set full reply", (res_full.get("profile"), res_full.get("post_ai"), res_full.get("ended_agents")), ("full", False, 0))
        expect.equal("grants stay off after Light -> Full", owner.call(3, "permission_get", tab_id=grant_tab).get("allow_agent"), False)
        agent_after = env.agent_conn("work")
        hello_after = raw_call(agent_after, 1, "hello")
        expect.equal("agent hello profile after Full", (hello_after.get("result") or {}).get("profile"), "full")
        expect.that(bool((hello_after.get("result") or {}).get("capabilities")), f"agent hello capabilities empty after Full: {hello_after}")
        expect.equal("config.xml profile after full", parse_instances_xml(env.config_path).get("work", {}).get("profile"), "full")


def check_l8(suite: InstanceSuite, expect: Expect) -> None:
    refusal = light_refusal("agents")
    with suite.env(instances=[{"name": "agents", "profile": "light"}], own_bin=True) as env:
        _, owner, srv_pid = env.start_server("agents")
        tab = env.open_shell(owner, name="keep-me")
        sh_pid = shell_pid(owner, env.home, tab)

        stage_fresh_binary(env.server_bin)
        sock = env.sock("agents")
        token = Path(str(sock) + ".owner").read_text(encoding="utf-8").strip()
        reply = raw_call(owner, 3, "update_server")
        expect.that(reply.get("ok") is True, f"update_server on Light failed: {reply}")
        owner2 = reconnect(sock, token, expect_pid=srv_pid, seconds=10.0)
        env.conns.append(owner2)

        hello = owner2.call(3, "hello")
        expect.equal("post-handover server_pid", int(hello.get("server_pid", -1)), srv_pid)
        expect.equal("post-handover instance", hello.get("instance"), "agents")
        expect.equal("post-handover profile", hello.get("profile"), "light")
        expect.that(alive(sh_pid), f"shell pid {sh_pid} ended during Light handover")

        agent = env.agent_conn("agents")
        a_hello = raw_call(agent, 1, "hello")
        expect.equal("post-handover agent hello profile", (a_hello.get("result") or {}).get("profile"), "light")
        expect.equal("post-handover agent hello capabilities", (a_hello.get("result") or {}).get("capabilities"), [])
        expect.equal("post-handover agent list_tabs", error_of(raw_call(agent, 1, "list_tabs")), ("permission_denied", refusal))


def _main_profile_in_config(path: Path) -> str | None:
    """The top-level <profile> of config.xml (main's own profile), or None when there is none."""
    element = ElementTree.parse(path).getroot().find("profile")
    return (element.text or "").strip() if element is not None else None


def _main_state(env: Any, expect: Expect, label: str, profile: str) -> None:
    """main as `profile` says, seen by its owner, by a non-owner and in config.xml."""
    refusal = light_refusal("main")
    owner = reconnect(env.sock("main"), "", seconds=10.0)
    env.conns.append(owner)
    expect.equal(f"{label}: owner hello profile", owner.call(3, "hello").get("profile"), profile)
    agent = env.agent_conn("main")
    hello = raw_call(agent, 1, "hello").get("result") or {}
    expect.equal(f"{label}: non-owner hello profile", hello.get("profile"), profile)
    tabs = raw_call(agent, 1, "list_tabs")
    if profile == "light":
        expect.equal(f"{label}: non-owner capabilities", hello.get("capabilities"), [])
        expect.equal(f"{label}: non-owner list_tabs", error_of(tabs), ("permission_denied", refusal))
    else:
        expect.that(bool(hello.get("capabilities")), f"{label}: non-owner capabilities empty on Full: {hello}")
        expect.that(tabs.get("ok") is True, f"{label}: non-owner list_tabs refused on Full: {tabs}")
    expect.equal(f"{label}: config.xml <profile>", _main_profile_in_config(env.config_path), profile)


def check_l13(suite: InstanceSuite, expect: Expect) -> None:
    with suite.env() as env:
        _, owner, srv_pid = env.start_server("main")
        tab = env.open_shell(owner, name="keep-me")
        sh_pid = shell_pid(owner, env.home, tab)

        reply = raw_call(owner, 3, "profile_set", profile="light")
        result = reply.get("result") or {}
        expect.equal("profile_set light reply", (reply.get("ok"), result.get("profile"), result.get("post_ai")), (True, "light", True))
        _main_state(env, expect, "after profile_set light", "light")

        done = env.cli("server", "restart")
        expect.equal("server restart exit", done.returncode, 0)
        _main_state(env, expect, "after server restart", "light")
        expect.equal("server pid after restart", int(reconnect(env.sock("main"), "").call(3, "hello")["server_pid"]), srv_pid)
        expect.that(alive(sh_pid), f"the shell {sh_pid} ended in the restart")

        done = env.cli("server", "reset")
        expect.equal("server reset exit", done.returncode, 0)
        _main_state(env, expect, "after server reset", "light")

        owner = reconnect(env.sock("main"), "", seconds=10.0)
        env.conns.append(owner)
        reply = raw_call(owner, 3, "profile_set", profile="full")
        result = reply.get("result") or {}
        expect.equal("profile_set full reply", (reply.get("ok"), result.get("profile"), result.get("post_ai")), (True, "full", False))
        _main_state(env, expect, "after profile_set full", "full")

        for profile in ("light", "full"):
            done = env.cli("instance", "profile", "main", profile)
            expect.equal(f"instance profile main {profile} exit", (done.returncode, done.stderr.strip()), (0, ""))
            _main_state(env, expect, f"after instance profile main {profile}", profile)


# ---------------------------------------------------------------- L9 to L12 (windows)


def check_l9(suite: InstanceSuite, expect: Expect) -> None:
    reason = light_reason("agents")
    cursor_shape.pin_theme()
    shapes = cursor_shape.Shapes()
    with suite.env(
        config=BASE_WINDOW_CFG,
        instances=[{"name": "agents", "profile": "light"}],
    ) as env:
        win = env.open_window("agents")
        ptr = cursor_shape.Pointer(win.display, shapes)
        try:
            chip = win.line_of("instance-chip")
            expect.equal("instance-chip text", (chip or {}).get("text"), "agents \u00b7 Light")
            expect.equal("window title", win.window_title(), "agents \u00b7 Boltty")

            # Main window controls: disabled vs enabled.
            disabled_specs = [
                ("Ask", "command-mode"),
                ("Agent", "command-mode"),
                ("Help panel", None),
                ("Agent access", None),
                ("Agents", "tools"),
            ]
            for label, group in disabled_specs:
                ctl = win.control(label, screen=SCREEN, group=group)
                if expect.that(ctl is not None, f"main-window missing control {label!r} (group {group})"):
                    assert ctl is not None
                    expect.equal(f"{label} enabled", ctl.get("enabled"), False)
                    expect.equal(f"{label} tooltip", ctl.get("tooltip"), reason)

            for label, group in (("Shell", "command-mode"), ("Files", "tools"), ("Changes", "tools")):
                ctl = win.control(label, screen=SCREEN, group=group)
                if expect.that(ctl is not None, f"main-window missing enabled control {label!r}"):
                    assert ctl is not None
                    expect.equal(f"{label} enabled", ctl.get("enabled"), True)

            why = win.line_of("light-reason")
            expect.equal("light-reason landmark", (why or {}).get("text"), reason)

            # Pointer shape over disabled Ask and Help panel must be OperationNotAllowed.
            for label, group in (("Ask", "command-mode"), ("Help panel", None)):
                ctl = win.control(label, screen=SCREEN, group=group)
                if ctl:
                    bx, by, bw, bh = ctl["box"]
                    win.move(bx + bw // 2, by + bh // 2)
                    got = ptr.wait("OperationNotAllowed", timeout=1.5)
                    expect.equal(f"cursor over disabled {label}", got, "OperationNotAllowed")
            win.away()

            # Clicking disabled Ask and pressing Ctrl+Shift+H / Ctrl+Shift+G do nothing.
            ask_ctl = win.control("Ask", screen=SCREEN, group="command-mode")
            if ask_ctl:
                win.click_control(ask_ctl)
            win.key("ctrl+shift+h")
            win.key("ctrl+shift+g")
            time.sleep(0.5)
            expect.that(not shown(win.landmark_lines("help-panel").get(0)), "help panel opened on Light")
            expect.that(win.screen("agent-picker") is None or not (win.screen("agent-picker") or {}).get("controls"), "agent picker opened on Light")
            cmd_in = win.landmark_lines("command-input").get(0) or {}
            expect.equal("command-input mode stayed shell", cmd_in.get("mode"), "shell")

            # Palette agent rows stay visible (labels from SHORTCUT_COMMANDS in boltty-state), disabled with the Light
            # reason as tooltip.
            for query, label in (
                ("Start an agent", "Start an agent"),
                ("Help panel", "Help panel"),
                ("Ask for a command", "Ask for a command"),
                ("Pane agent access", "Pane agent access"),
            ):
                rows = win.open_palette(query)
                match = next((r for r in rows if r.get("label") == label), None)
                if expect.that(match is not None, f"palette missing disabled row {label!r}"):
                    assert match is not None
                    expect.equal(f"palette {label} enabled", match.get("enabled"), False)
                    expect.equal(f"palette {label} tooltip", match.get("tooltip"), reason)
                win.key("Escape")
                time.sleep(0.3)

            # Settings > Agents: disabled rows + Light note + Open Servers button.
            win.open_settings("Agents")
            note = win.line_of("light-note")
            expect.equal("Settings > Agents light-note", (note or {}).get("text"), agents_light_note("agents"))
            expect.that(win.control("Open Servers", screen="settings") is not None, "Settings > Agents missing Open Servers button")
            agent_row_ctls = [c for c in win.controls(screen="settings") if str(c.get("group") or "").startswith("row:")]
            expect.that(bool(agent_row_ctls), "Settings > Agents has no row controls")
            for row_ctl in agent_row_ctls:
                expect.equal(f"Settings > Agents control {row_ctl.get('label')!r} enabled", row_ctl.get("enabled"), False)

            # Settings > AI help (D7 A): editable, with its own Light status note and Open Servers button.
            win.open_settings("AI help")
            ai_note = win.line_of("light-note")
            expect.equal("Settings > AI help light-note", (ai_note or {}).get("text"), ai_help_light_note("agents"))
            expect.that(win.control("Open Servers", screen="settings") is not None, "Settings > AI help missing Open Servers button")
            ai_row_ctls = [c for c in win.controls(screen="settings") if str(c.get("group") or "").startswith("row:")]
            expect.that(bool(ai_row_ctls) and all(c.get("enabled") for c in ai_row_ctls), f"Settings > AI help rows not editable: {ai_row_ctls}")
        finally:
            ptr.close()


def check_l10(suite: InstanceSuite, expect: Expect) -> None:
    cfg = {
        "new_window_panes": 1,
        "restore_layout": False,
        "tools_panel": "on",
        "command_input": "classic",
        "cursor_blink": "off",
        "animations": False,
    }
    with suite.env(
        config=cfg,
        instances=[{"name": "agents", "profile": "light"}],
        ask_ai=True,
    ) as env:
        win = env.open_window("agents")
        time.sleep(3.0)
        expect.that(not shown(win.landmark_lines("ai-first-start").get(0)), "ai-first-start card appeared on a Light window")
        saved = parse_top_xml(env.config_path)
        expect.that("post_ai" not in saved and "ai_features_asked" not in saved, f"config.xml gained AI keys: {saved}")

        owner = env.owner_conn("agents")
        tabs = owner.call(1, "list_tabs").get("tabs") or []
        need(tabs, "no tab on Light window")
        tab = tabs[0]["tab_id"]
        win.type("echo HI-L10-NO-CARD")
        win.key("Return")
        expect.that(
            wait(lambda: any("HI-L10-NO-CARD" in r for r in snapshot_rows(owner, tab)), 5.0),
            "typed text did not reach the shell (something held the keyboard)",
        )


def check_l11(suite: InstanceSuite, expect: Expect) -> None:
    with suite.env(
        config=BASE_WINDOW_CFG,
        instances=[{"name": "agents", "profile": "full"}],
    ) as env:
        _, owner, _ = env.start_server("agents")
        shell_tab = env.open_shell(owner, name="sh-keep")
        keep_pid = shell_pid(owner, env.home, shell_tab)

        acp_pids: list[int] = []
        for idx in (1, 2):
            t = owner.call(1, "open_tab", rows=24, cols=80, allow_agent=True)["tab_id"]
            argv = [sys.executable, str(FAKE_ACP), "--scenario", "slow", "--log", str(env.work / f"acp-l11-{idx}.log")]
            owner.call(4, "agent_start", tab_id=t, argv=argv, cwd=str(env.home))
            raw_call(owner, 4, "agent_prompt", tab_id=t, text="wait")
        time.sleep(1.0)
        look = owner.call(3, "agent_look")
        acp_pids = [int(s["pid"]) for s in (look.get("sessions") or []) if s.get("pid")]
        need(len(acp_pids) == 2 and all(alive(p) for p in acp_pids), f"expected 2 running ACP agents, got {acp_pids}")

        win = env.open_window("agents")
        win.open_settings("Servers")
        toggle = need(
            wait(lambda: win.scroll_settings_to_control("Show the settings of agents"), 5.0),
            "agents card chevron not found",
        )
        win.click_control(toggle)
        time.sleep(0.4)

        def click_light() -> None:
            seg = need(
                win.scroll_settings_to_control("Light", group="instance:agents:profile"),
                "agents Profile Light segment not found",
            )
            win.click_control(seg)

        # Open dialog, verify title/body/focus, press Return -> keeps Full.
        click_light()
        dlg = need(wait(lambda: win.line_of("server-dialog"), 5.0), "Full -> Light confirmation dialog did not open")
        expect.equal("dialog title", dlg.get("title"), "Make agents a Light server?")
        body = str(dlg.get("text") or "")
        expect.that("2 agents in Blocks view" in body and "Shells keep running." in body, f"dialog body: {body!r}")
        keep_btn = win.control("Keep Full", screen="settings", group="server-dialog")
        go_btn = win.control("Make it Light", screen="settings", group="server-dialog")
        if expect.that(keep_btn is not None and go_btn is not None, "dialog buttons missing"):
            assert keep_btn is not None
            expect.equal("Keep Full focused on open", wait(lambda: (win.screen("settings") or {}).get("focus") == keep_btn["id"], 1.5), True)

        win.key("Return")
        expect.that(wait(lambda: not shown(win.landmark_lines("server-dialog").get(0)), 4.0), "Enter did not close dialog")
        expect.equal("profile after Enter", owner.call(3, "hello").get("profile"), "full")
        expect.equal("ACP agents alive after Enter", [alive(p) for p in acp_pids], [True, True])

        # Open dialog again, press Escape -> keeps Full.
        click_light()
        need(wait(lambda: win.line_of("server-dialog"), 5.0), "dialog did not reopen")
        win.key("Escape")
        expect.that(wait(lambda: not shown(win.landmark_lines("server-dialog").get(0)), 4.0), "Escape did not close dialog")
        expect.equal("profile after Escape", owner.call(3, "hello").get("profile"), "full")
        expect.equal("ACP agents alive after Escape", [alive(p) for p in acp_pids], [True, True])

        # Open dialog again, click Make it Light -> ends both agents, keeps shell, window turns Light.
        click_light()
        need(wait(lambda: win.line_of("server-dialog"), 5.0), "dialog did not reopen for confirm")
        go_btn2 = need(win.control("Make it Light", screen="settings", group="server-dialog"), "Make it Light missing")
        win.click_control(go_btn2)
        expect.that(wait(lambda: owner.call(3, "hello").get("profile") == "light", 6.0), "server did not switch to light")
        expect.that(wait(lambda: not any(alive(p) for p in acp_pids), 6.0), f"ACP agents still alive: {acp_pids}")
        expect.that(alive(keep_pid), f"shell pid {keep_pid} ended on Full -> Light confirm")

        win.key("Escape")
        time.sleep(0.5)
        expect.equal("chip after live switch", (win.line_of("instance-chip") or {}).get("text"), "agents \u00b7 Light")
        ask_ctl = win.control("Ask", screen=SCREEN, group="command-mode")
        expect.that(ask_ctl is not None and ask_ctl.get("enabled") is False, f"Ask not disabled after live switch: {ask_ctl}")


def check_l12(suite: InstanceSuite, expect: Expect) -> None:
    reason = light_reason("agents")
    cursor_shape.pin_theme()
    shapes = cursor_shape.Shapes()
    rig_work = private_dir(suite.work / f"rig-{suite.count + 1}")
    rig = Rig(rig_work, suite.server_bin, suite.fault)
    try:
        # Configure a Light instance "agents" on the remote side of the private sshd.
        remote_cfg = rig.home / ".config" / "boltty" / "config.xml"
        private_dir(remote_cfg.parent)
        remote_cfg.write_text(
            dump_config_xml({}, instances=[{"name": "agents", "profile": "light"}]),
            encoding="utf-8",
        )
        # Put an ssh wrapper first on client PATH that always uses rig.ssh_config so ~/.ssh is never read.
        with suite.env(config=BASE_WINDOW_CFG, short_runtime=True) as env:
            ssh_wrap_dir = private_dir(env.work / "ssh-bin")
            ssh_wrap = ssh_wrap_dir / "ssh"
            ssh_wrap.write_text(
                f'#!/bin/sh\nexec /usr/bin/ssh -F "{rig.ssh_config}" "$@"\n',
                encoding="utf-8",
            )
            ssh_wrap.chmod(0o755)
            extra_env = {"PATH": f"{ssh_wrap_dir}:{env.env['PATH']}"}
            win = env.open_window(
                "main",
                extra_args=("--connect", "gate", "--instance", "agents"),
                extra_env=extra_env,
                record_name="remote-light",
            )
            ptr = cursor_shape.Pointer(win.display, shapes)
            try:
                chip = wait(lambda: win.line_of("host-chip") or win.line_of("instance-chip"), 15.0)
                expect.equal("remote Light chip text", (chip or {}).get("text"), "gate \u00b7 agents")

                for label in ("Files", "Changes"):
                    ctl = win.control(label, screen=SCREEN, group="tools")
                    if expect.that(ctl is not None, f"remote Light missing {label!r}"):
                        assert ctl is not None
                        expect.equal(f"{label} enabled", ctl.get("enabled"), False)
                        expect.equal(f"{label} tooltip", ctl.get("tooltip"), REMOTE_LOCAL_REASON)

                for label, group in (
                    ("Ask", "command-mode"),
                    ("Agent", "command-mode"),
                    ("Help panel", None),
                    ("Agent access", None),
                    ("Agents", "tools"),
                ):
                    ctl = win.control(label, screen=SCREEN, group=group)
                    if expect.that(ctl is not None, f"remote Light missing {label!r}"):
                        assert ctl is not None
                        expect.equal(f"remote Light {label} enabled", ctl.get("enabled"), False)
                        expect.equal(f"remote Light {label} tooltip", ctl.get("tooltip"), reason)

                ask_ctl = win.control("Ask", screen=SCREEN, group="command-mode")
                if ask_ctl:
                    bx, by, bw, bh = ask_ctl["box"]
                    win.move(bx + bw // 2, by + bh // 2)
                    expect.equal("remote Light Ask cursor", ptr.wait("OperationNotAllowed", 1.5), "OperationNotAllowed")
            finally:
                ptr.close()
    finally:
        rig.close()
        if not suite.keep:
            shutil.rmtree(rig_work, ignore_errors=True)


# ---------------------------------------------------------------- runner


CHECKS: dict[str, tuple[str, Callable[[InstanceSuite, Expect], None]]] = {
    "L1": ("light-agent-refused", check_l1),
    "L2": ("light-post-ai-forced", check_l2),
    "L3": ("light-ai-refused", check_l3),
    "L4": ("light-mcp-and-hook", check_l4),
    "L5": ("light-acp-refused", check_l5),
    "L6": ("light-session-verbs", check_l6),
    "L7": ("profile-switch-live", check_l7),
    "L8": ("profile-survives-handover", check_l8),
    "L9": ("light-window-greying", check_l9),
    "L10": ("light-no-ai-card", check_l10),
    "L11": ("profile-switch-dialog", check_l11),
    "L12": ("remote-light-window", check_l12),
    "L13": ("main-profile-switch", check_l13),
}

FAULTS: dict[str, list[str]] = {
    "light-agent-allowed": ["L1"],
    "light-window-lifts": ["L2"],
    "light-model-called": ["L3"],
    "light-mcp-allowed": ["L4"],
    "light-acp-started": ["L5"],
    "light-blocks-owner": ["L6"],
    "profile-switch-keeps-grants": ["L7"],
    "profile-lost-on-handover": ["L8"],
    "light-window-not-greyed": ["L9"],
    "light-shows-ai-card": ["L10"],
    "profile-dialog-missing": ["L11"],
    "remote-light-not-greyed": ["L12"],
    "main-profile-ignored": ["L13"],
}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--app", default=os.environ.get("BOLTTY_BIN") or str(REPO / "target/release/boltty"))
    parser.add_argument("--server", help="session server binary (defaults to sibling boltty-server)")
    parser.add_argument("--cli", help="CLI binary (defaults to sibling boltty-cli)")
    parser.add_argument("--fault", choices=sorted(FAULTS))
    parser.add_argument("--only", help="comma-separated check numbers, e.g. L1,L9")
    parser.add_argument("--keep", action="store_true")
    args = parser.parse_args()

    wanted = args.only.split(",") if args.only else list(CHECKS)
    if unknown := [n for n in wanted if n not in CHECKS]:
        parser.error(f"unknown checks: {unknown}")

    take_lock(Path(__file__).resolve(), sys.argv[1:])
    app = Path(args.app).resolve()
    server = Path(args.server).resolve() if args.server else None
    cli = Path(args.cli).resolve() if args.cli else None
    for label, path in (("window", app), ("server", server), ("cli", cli)):
        if path is not None and not path.is_file():
            print(f"{GATE}: FAIL no {label} binary at {path}")
            return 1

    suite = InstanceSuite(GATE, "BOLTTY_PROFILES_WORK", "profiles", app, server, cli, args.fault, args.keep)
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))
    for number in wanted:
        name, check = CHECKS[number]
        suite.run(number, name, check)
    return suite.finish()


if __name__ == "__main__":
    sys.exit(main())
