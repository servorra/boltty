#!/usr/bin/env python3
"""Gate for agent events on the session server (editor-plan.md 13.4, step N1): needs you, done and stopped, from ACP
agents, from the permission hook of agents without ACP, and from agent tool panes, masked, owner only, and none in
Post-AI mode. The window's cards and desktop notifications (N2) read these; this gate needs no window.

Usage: gate_agent_events.py [--app PATH] [--fault NAME] [--only E1|E2|...] [--keep]

Each check starts its own session server with the kit of gate_agent_server.py (scratch HOME and XDG folders,
PATH=/usr/bin:/bin, the owner authenticated with the token in s.sock.owner, an agent connection that never
authenticates) and the fake ACP agent, fake_acp_agent.py, on a scenario: one of scenarios/, or one this gate writes
into the check's work folder.

API contract (protocol v4 owner operation, arguments at the top level; errors {"ok": false, "error": {code, message}}):
  agent_events  owner only. {after: N (0 or a cursor), timeout_ms: 0..1000 (default 0)}: result
                {"events": [Event, ...], "next": N}. Events are numbered from 1 in the order they happened, across
                every pane; the result holds those numbered after `after`, oldest first, and `next` is the number of
                the last one returned (or `after` when none). With none yet and timeout_ms > 0, it waits up to that
                long for one. The server keeps the newest 256. From any other connection: code permission_denied,
                message "owner operation".
  Event         {"id": N, "kind": K, "tab_id": T, "agent": A, "text": S} and, by kind, the fields below. A is the
                agent's name: the `name` given to agent_start (a new optional argument, 1 to 256 characters without
                control characters), else the file name of the agent program (argv[0]'s last part); for a hook
                question or an agent tool pane, the pane's agent_tool_set name, else null. S is masked as everything
                an agent connection reads (the fixture secret below shows as 40 "*").
    needs_you   an ACP permission request is waiting: "permission_id" (as in the transcript), "options" (the request's
                options as the transcript's permission entry holds them, in order: [{"id", "name"}, ...]), and S
                the permission's title. Or a hook question opened: "question_id" (as look_state lists it),
                "options" (its option names, in order) and S the question's text.
    resolved    a needs_you is over: "permission_id" or "question_id" as in that needs_you event. It is published
                when the permission is answered, cancelled or withdrawn (its agent stopped), and when the question
                is answered, times out or is withdrawn, so a card can go whatever answered it.
    done        an ACP turn ended with stop reason end_turn (S: the last non-empty line of the turn's text,
                "exit_code" null), an ACP agent process exited with status 0 (S "", "exit_code" 0), or the agent
                tool's command ended with status 0 (S "", "exit_code" 0): the first command started in a pane after
                agent_tool_set marked it (the window starts the tool that way); later commands there give nothing.
    stopped     an ACP agent process exited with another status or was killed (S "exit code N" or "killed by
                signal N", "exit_code" N or null), the stop key ended its turn (v4 revoke_all; S "stopped by the
                stop key", "exit_code" null), or the agent tool's command ended with another status (S "exit code
                N", "exit_code" N).
  Post-AI mode  no event is published while it is on (and agents and questions are refused anyway); switching it
                on publishes nothing for the agents it ends.

The fixture secret is the masker's GitHub token pattern, "ghp_" and 36 A's, made at run time so no file holds it.

Expected results, fixed before the run (seconds are the longest wait):
  E1 needs-you-acp   agent_start {name "claude"} on "ask-run", prompt "Run the test": within 5 s agent_events
                     holds exactly one needs_you, with that tab_id, agent "claude", text "cargo test -j 8 -p
                     boltty status_line", permission_id equal to the transcript's waiting permission's id, and
                     options [{"id": "allow_once", "name": "Allow once"}, {"id": "allow_always", "name": "Always
                     allow cargo test"}, {"id": "reject_once", "name": "Deny"}].
  E2 needs-you-hook  a pane marked agent_tool_set "Probe agent" runs `<app> hook ask --pane <tab> --text "Run cargo
                     test?" --options yes,no --timeout 20` (v1 run): within 5 s one needs_you with that tab_id,
                     agent "Probe agent", text "Run cargo test?", options ["yes", "no"] and the question_id look_state
                     lists for it.
  E3 resolved        E1's set-up, then the owner's agent_answer {P, allow_once}: within 2 s a resolved event with
                     permission_id P. E2's set-up, then question_answer {Q, "yes"}: within 2 s a resolved event with
                     question_id Q. A hook question with --timeout 2 and no answer: a resolved event for it within 5 s
                     of its needs_you.
  E4 done-turn       agent_start {name "claude"} on a written scenario that says "Looking.\\nAll three tests pass."
                     and ends its turn: within 5 s of agent_prompt "Check" one done event, text "All three tests
                     pass.", exit_code null.
  E5 exit-codes      a written scenario whose first turn is {"exit": 0}: after agent_prompt, within 5 s one done
                     with exit_code 0 and text "". "crash" (exit 1 after its permission): within 5 s a stopped event,
                     exit_code 1, text "exit code 1", and a resolved event for the permission it left open; no done
                     event for that agent.
  E6 tool-pane       a pane marked agent_tool_set "Probe agent" runs (v1 run) /bin/sh -c 'exit 0': within 5 s one
                     done, agent "Probe agent", exit_code 0. Another such pane runs /bin/sh -c 'exit 3': one stopped,
                     exit_code 3, text "exit code 3". A pane without agent_tool_set runs /bin/sh -c 'exit 3': no
                     event for it within 3 s.
  E7 stop-key        "slow" (agent "claude"), prompt "Go", once its permission is waiting: revoke_all gives within 3 s
                     a stopped event, text "stopped by the stop key", and a resolved event for that permission.
  E8 masked          a written scenario asking permission with title "deploy with <secret>": the needs_you text is
                     "deploy with " + 40 "*", and no agent_events reply holds the secret. A hook question whose text
                     is "Use <secret>?" gives text "Use " + 40 "*" + "?".
  E9 owner-only      agent_events from an agent connection fails with permission_denied "owner operation"; the same
                     call from the owner succeeds.
  E10 post-ai        a --post-ai server: an agent_tool_set pane runs /bin/sh -c 'exit 0' and a hook question is
                     asked in it (refused, as today): agent_events stays empty for 3 s. A normal server: "slow" with
                     its permission waiting (its needs_you is published), then v4 post_ai {enabled: true}: in the 3 s
                     after the call no event is published (no stopped, no resolved), and agent_events still answers.
  E11 cursor         three agent_tool_set panes run /bin/sh -c 'exit 0' one after another: their done events have ids
                     n, n+1, n+2 in the order the commands ended; agent_events {after: n} gives exactly the last two;
                     {after: n+2, timeout_ms: 500} returns in 0.4 to 1.5 s with no events and next n+2.

Prints one "PASS En name" or "FAIL En name: why" line per check, then PASS (exit 0) or FAIL (exit 1). The planted
faults go to the server in BOLTTY_CONTROL_FAULT (a boltty built with the control-faults feature); each must fail
exactly its check:
  no-needs-you-event E1   hook-question-no-event E2   no-resolved-event E3   turn-end-no-event E4
  exit0-stopped E5        tool-pane-no-event E6       stopkey-no-event E7    event-text-unmasked E8
  events-any-client E9    postai-events E10           cursor-repeats E11
"""

import base64
import json
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import gate_agent_server as kit  # noqa: E402

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


FAULT = arg("--fault")
ONLY = arg("--only")
APP = kit.APP
SECRET = kit.SECRET
MASK = kit.MASK
ASK_RUN_OPTIONS = [
    {"id": "allow_once", "name": "Allow once"},
    {"id": "allow_always", "name": "Always allow cargo test"},
    {"id": "reject_once", "name": "Deny"},
]

NAMES = {
    "E1": "needs-you-acp",
    "E2": "needs-you-hook",
    "E3": "resolved",
    "E4": "done-turn",
    "E5": "exit-codes",
    "E6": "tool-pane",
    "E7": "stop-key",
    "E8": "masked",
    "E9": "owner-only",
    "E10": "post-ai",
    "E11": "cursor",
}
FAULTS = {
    "no-needs-you-event": "E1",
    "hook-question-no-event": "E2",
    "no-resolved-event": "E3",
    "turn-end-no-event": "E4",
    "exit0-stopped": "E5",
    "tool-pane-no-event": "E6",
    "stopkey-no-event": "E7",
    "event-text-unmasked": "E8",
    "events-any-client": "E9",
    "postai-events": "E10",
    "cursor-repeats": "E11",
}

results = {}
Fail = kit.Fail
wait_for = kit.wait_for


def check(number, passed, why=""):
    results[number] = bool(passed)
    name = NAMES[number]
    print(f"PASS {number} {name}" if passed else f"FAIL {number} {name}: {why}", flush=True)


def events(owner, after=0, timeout_ms=0):
    return owner.call(4, "agent_events", after=after, timeout_ms=timeout_ms)


def all_events(owner):
    return events(owner)["events"]


def of_kind(owner, kind, tab=None):
    return [e for e in all_events(owner) if e.get("kind") == kind and (tab is None or e.get("tab_id") == tab)]


def start_named(server, owner, scenario, name="claude"):
    """A pane and its ACP agent on `scenario`, named; returns (tab id, pid)."""
    tab = kit.pane(owner)
    started = owner.call(
        4, "agent_start", tab_id=tab, argv=kit.fake_argv(server, scenario), cwd=str(server.home), name=name
    )
    if not isinstance(started.get("pid"), int):
        raise Fail(f"agent_start gave no pid: {started}")
    return tab, started["pid"]


def scenario(server, name, turns):
    path = server.work / f"{name}.json"
    path.write_text(json.dumps({"about": f"gate_agent_events {name}", "turns": turns}), encoding="utf-8")
    return path


def tool_pane(owner, name="Probe agent"):
    tab = kit.pane(owner)
    owner.call(3, "agent_tool_set", tab_id=tab, name=name)
    return tab


def run(server, owner, tab, argv):
    return owner.call(1, "run", tab_id=tab, argv=argv, cwd=str(server.home))


def ask_in_pane(server, owner, tab, text, timeout_s):
    """Runs the permission hook in pane `tab`, as an agent without ACP would, asking `text` with options yes, no."""
    return run(
        server,
        owner,
        tab,
        [str(Path(APP).with_name("boltty-cli")), "hook", "ask", "--pane", tab, "--text", text, "--options", "yes,no", "--timeout", str(timeout_s)],
    )


def one(found, what):
    if len(found) != 1:
        raise Fail(f"want exactly one {what}, found {len(found)}: {found}")
    return found[0]


# ---------------------------------------------------------------- the checks


def e1(server):
    owner = server.owner()
    tab, _ = start_named(server, owner, "ask-run")
    owner.call(4, "agent_prompt", tab_id=tab, text="Run the test")
    if not wait_for(lambda: of_kind(owner, "needs_you", tab), 5):
        raise Fail(f"no needs_you event within 5 s; events {all_events(owner)}")
    event = one(of_kind(owner, "needs_you", tab), "needs_you")
    waiting = kit.permission(owner, tab, "waiting")
    wrong = []
    want = {
        "agent": "claude",
        "text": "cargo test -j 8 -p boltty status_line",
        "permission_id": waiting and waiting.get("id"),
        "options": ASK_RUN_OPTIONS,
    }
    for key, value in want.items():
        if event.get(key) != value:
            wrong.append(f"{key} {event.get(key)!r}, want {value!r}")
    check("E1", not wrong, "; ".join(wrong))


def question_of(owner, tab):
    for question in owner.call(3, "look_state").get("questions", []):
        if question.get("tab_id") == tab:
            return question
    return None


def e2(server):
    owner = server.owner()
    tab = tool_pane(owner)
    ask_in_pane(server, owner, tab, "Run cargo test?", 20)
    if not wait_for(lambda: of_kind(owner, "needs_you", tab), 5):
        raise Fail(f"no needs_you event within 5 s; events {all_events(owner)}, look_state questions "
                   f"{owner.call(3, 'look_state').get('questions')}")
    event = one(of_kind(owner, "needs_you", tab), "needs_you")
    question = question_of(owner, tab)
    wrong = []
    want = {
        "agent": "Probe agent",
        "text": "Run cargo test?",
        "options": ["yes", "no"],
        "question_id": question and question.get("question_id"),
    }
    for key, value in want.items():
        if event.get(key) != value:
            wrong.append(f"{key} {event.get(key)!r}, want {value!r}")
    check("E2", not wrong, "; ".join(wrong))


def e3(server):
    owner = server.owner()
    wrong = []
    tab, _ = start_named(server, owner, "ask-run")
    owner.call(4, "agent_prompt", tab_id=tab, text="Run the test")
    if not wait_for(lambda: of_kind(owner, "needs_you", tab), 5):
        raise Fail("no needs_you for the permission within 5 s")
    permission_id = of_kind(owner, "needs_you", tab)[0].get("permission_id")
    owner.call(4, "agent_answer", tab_id=tab, permission_id=permission_id, option_id="allow_once")
    if not wait_for(lambda: [e for e in of_kind(owner, "resolved", tab) if e.get("permission_id") == permission_id], 2):
        wrong.append(f"no resolved event for permission {permission_id} within 2 s of the answer")
    pane = tool_pane(owner)
    ask_in_pane(server, owner, pane, "Run cargo test?", 20)
    if not wait_for(lambda: of_kind(owner, "needs_you", pane), 5):
        raise Fail("no needs_you for the hook question within 5 s")
    question_id = of_kind(owner, "needs_you", pane)[0].get("question_id")
    owner.call(3, "question_answer", question_id=question_id, option="yes")
    if not wait_for(lambda: [e for e in of_kind(owner, "resolved", pane) if e.get("question_id") == question_id], 2):
        wrong.append(f"no resolved event for question {question_id} within 2 s of the answer")
    late = tool_pane(owner)
    ask_in_pane(server, owner, late, "Wait for me?", 2)
    if not wait_for(lambda: of_kind(owner, "needs_you", late), 5):
        raise Fail("no needs_you for the timed question within 5 s")
    timed = of_kind(owner, "needs_you", late)[0].get("question_id")
    if not wait_for(lambda: [e for e in of_kind(owner, "resolved", late) if e.get("question_id") == timed], 5):
        wrong.append(f"no resolved event within 5 s for question {timed}, which timed out after 2 s")
    check("E3", not wrong, "; ".join(wrong))


def e4(server):
    owner = server.owner()
    path = scenario(server, "two-lines", [[{"say": "Looking.\nAll three tests pass."}]])
    tab, _ = start_named(server, owner, path)
    owner.call(4, "agent_prompt", tab_id=tab, text="Check")
    if not wait_for(lambda: of_kind(owner, "done", tab), 5):
        raise Fail(f"no done event within 5 s; events {all_events(owner)}")
    event = one(of_kind(owner, "done", tab), "done")
    wrong = []
    if event.get("text") != "All three tests pass.":
        wrong.append(f"text {event.get('text')!r}, want 'All three tests pass.'")
    if event.get("exit_code") is not None:
        wrong.append(f"exit_code {event.get('exit_code')!r}, want null")
    if event.get("agent") != "claude":
        wrong.append(f"agent {event.get('agent')!r}, want 'claude'")
    check("E4", not wrong, "; ".join(wrong))


def e5(server):
    owner = server.owner()
    wrong = []
    path = scenario(server, "exit-zero", [[{"exit": 0}]])
    tab, _ = start_named(server, owner, path)
    owner.call(4, "agent_prompt", tab_id=tab, text="Go")
    if not wait_for(lambda: of_kind(owner, "done", tab) or of_kind(owner, "stopped", tab), 5):
        raise Fail(f"no event within 5 s of an exit 0; events {all_events(owner)}")
    time.sleep(0.5)
    done, stopped = of_kind(owner, "done", tab), of_kind(owner, "stopped", tab)
    if len(done) != 1 or stopped or done[0].get("exit_code") != 0 or done[0].get("text") != "":
        wrong.append(f"exit 0: done {done}, stopped {stopped}; want one done, exit_code 0, text ''")
    crash, _ = start_named(server, owner, "crash")
    owner.call(4, "agent_prompt", tab_id=crash, text="Build it")
    if not wait_for(lambda: of_kind(owner, "stopped", crash), 5):
        wrong.append(f"crash: no stopped event within 5 s; events {[e for e in all_events(owner) if e.get('tab_id') == crash]}")
    else:
        time.sleep(1)
        stopped = of_kind(owner, "stopped", crash)
        asked = [e.get("permission_id") for e in of_kind(owner, "needs_you", crash)]
        resolved = [e.get("permission_id") for e in of_kind(owner, "resolved", crash)]
        if len(stopped) != 1 or stopped[0].get("exit_code") != 1 or stopped[0].get("text") != "exit code 1":
            wrong.append(f"crash: stopped {stopped}, want one, exit_code 1, text 'exit code 1'")
        if not asked or sorted(asked) != sorted(resolved):
            wrong.append(f"crash: permissions asked {asked}, resolved {resolved}; want each asked one resolved")
        if of_kind(owner, "done", crash):
            wrong.append(f"crash: a done event too: {of_kind(owner, 'done', crash)}")
    check("E5", not wrong, "; ".join(wrong))


def e6(server):
    owner = server.owner()
    wrong = []
    good = tool_pane(owner)
    run(server, owner, good, ["/bin/sh", "-c", "exit 0"])
    if not wait_for(lambda: of_kind(owner, "done", good), 5):
        wrong.append(f"exit 0 in an agent tool pane: no done event within 5 s; events {all_events(owner)}")
    else:
        event = one(of_kind(owner, "done", good), "done")
        if event.get("agent") != "Probe agent" or event.get("exit_code") != 0:
            wrong.append(f"done {event}, want agent 'Probe agent', exit_code 0")
    bad = tool_pane(owner)
    run(server, owner, bad, ["/bin/sh", "-c", "exit 3"])
    if not wait_for(lambda: of_kind(owner, "stopped", bad), 5):
        wrong.append("exit 3 in an agent tool pane: no stopped event within 5 s")
    else:
        event = one(of_kind(owner, "stopped", bad), "stopped")
        if event.get("exit_code") != 3 or event.get("text") != "exit code 3":
            wrong.append(f"stopped {event}, want exit_code 3, text 'exit code 3'")
    plain = kit.pane(owner)
    run(server, owner, plain, ["/bin/sh", "-c", "exit 3"])
    time.sleep(3)
    others = [e for e in all_events(owner) if e.get("tab_id") == plain]
    if others:
        wrong.append(f"a pane without agent_tool_set gave events {others}")
    check("E6", not wrong, "; ".join(wrong))


def e7(server):
    owner = server.owner()
    tab, _ = start_named(server, owner, "slow")
    owner.call(4, "agent_prompt", tab_id=tab, text="Go")
    if not wait_for(lambda: of_kind(owner, "needs_you", tab), 5):
        raise Fail("no needs_you for slow's permission within 5 s")
    permission_id = of_kind(owner, "needs_you", tab)[0].get("permission_id")
    owner.call(4, "revoke_all")
    wrong = []
    if not wait_for(lambda: of_kind(owner, "stopped", tab), 3):
        wrong.append(f"no stopped event within 3 s of the stop key; events {all_events(owner)}")
    else:
        event = one(of_kind(owner, "stopped", tab), "stopped")
        if event.get("text") != "stopped by the stop key":
            wrong.append(f"stopped text {event.get('text')!r}, want 'stopped by the stop key'")
    if not wait_for(lambda: [e for e in of_kind(owner, "resolved", tab) if e.get("permission_id") == permission_id], 3):
        wrong.append(f"no resolved event for permission {permission_id} within 3 s of the stop key")
    check("E7", not wrong, "; ".join(wrong))


def e8(server):
    owner = server.owner()
    wrong = []
    title = f"deploy with {SECRET}"
    path = scenario(
        server,
        "secret-ask",
        [[
            {"tool": {"id": "d1", "kind": "execute", "title": title, "status": "pending"}},
            {"ask": {"tool": "d1", "title": title, "kind": "execute",
                     "options": [{"optionId": "allow_once", "name": "Allow once", "kind": "allow_once"}],
                     "wait": False}},
        ]],
    )
    tab, _ = start_named(server, owner, path)
    owner.call(4, "agent_prompt", tab_id=tab, text="Deploy")
    if not wait_for(lambda: of_kind(owner, "needs_you", tab), 5):
        raise Fail(f"no needs_you within 5 s; events {all_events(owner)}")
    event = of_kind(owner, "needs_you", tab)[0]
    if event.get("text") != "deploy with " + MASK:
        wrong.append(f"permission text {event.get('text')!r}, want 'deploy with ' + 40 '*'")
    pane = tool_pane(owner)
    ask_in_pane(server, owner, pane, f"Use {SECRET}?", 20)
    if not wait_for(lambda: of_kind(owner, "needs_you", pane), 5):
        wrong.append("no needs_you for the question within 5 s")
    else:
        text = of_kind(owner, "needs_you", pane)[0].get("text")
        if text != f"Use {MASK}?":
            wrong.append(f"question text {text!r}, want 'Use ' + 40 '*' + '?'")
    if SECRET in json.dumps(owner.ask(4, "agent_events", after=0, timeout_ms=0)):
        wrong.append("an agent_events reply holds the secret")
    check("E8", not wrong, "; ".join(wrong))


def e9(server):
    owner = server.owner()
    agent = server.agent()
    reply = agent.ask(4, "agent_events", after=0, timeout_ms=0)
    wrong = []
    if reply.get("ok") is not False or kit.error_of(reply) != ("permission_denied", "owner operation"):
        wrong.append(f"an agent connection's agent_events gave {reply}, want permission_denied 'owner operation'")
    own = owner.ask(4, "agent_events", after=0, timeout_ms=0)
    if own.get("ok") is not True:
        wrong.append(f"the owner's agent_events gave {own}")
    check("E9", not wrong, "; ".join(wrong))


def e10(post_ai_server, server):
    wrong = []
    owner = post_ai_server.owner()
    tab = tool_pane(owner)
    run(post_ai_server, owner, tab, ["/bin/sh", "-c", "exit 0"])
    other = tool_pane(owner)
    ask_in_pane(post_ai_server, owner, other, "Run cargo test?", 5)
    time.sleep(3)
    found = all_events(owner)
    if found:
        wrong.append(f"Post-AI server: events {found}, want none")
    owner = server.owner()
    slow, _ = start_named(server, owner, "slow")
    owner.call(4, "agent_prompt", tab_id=slow, text="Go")
    if not wait_for(lambda: of_kind(owner, "needs_you", slow), 5):
        raise Fail("no needs_you for slow's permission within 5 s (before Post-AI)")
    last = events(owner)["next"]
    owner.call(4, "post_ai", enabled=True)
    time.sleep(3)
    try:
        after = events(owner, after=last)["events"]
    except Fail as error:
        wrong.append(f"agent_events after Post-AI on failed: {error}")
    else:
        if after:
            wrong.append(f"events after Post-AI went on: {after}, want none")
    check("E10", not wrong, "; ".join(wrong))


def e11(server):
    owner = server.owner()
    tabs = []
    for _ in range(3):
        tab = tool_pane(owner)
        tabs.append(tab)
        run(server, owner, tab, ["/bin/sh", "-c", "exit 0"])
        if not wait_for(lambda t=tab: of_kind(owner, "done", t), 5):
            raise Fail(f"no done event within 5 s for pane {tab}")
    ids = [of_kind(owner, "done", tab)[0]["id"] for tab in tabs]
    wrong = []
    n = ids[0]
    if ids != [n, n + 1, n + 2]:
        wrong.append(f"done ids {ids}, want three in a row in the order the commands ended")
    later = events(owner, after=n)
    if [e["id"] for e in later["events"]] != [n + 1, n + 2]:
        wrong.append(f"after {n}: ids {[e['id'] for e in later['events']]}, want [{n + 1}, {n + 2}]")
    started = time.monotonic()
    waited = events(owner, after=n + 2, timeout_ms=500)
    took = time.monotonic() - started
    if waited["events"] or waited.get("next") != n + 2 or not 0.4 <= took <= 1.5:
        wrong.append(f"after {n + 2} with timeout 500: {waited} in {took:.2f} s, want no events, next {n + 2}, "
                     "0.4-1.5 s")
    check("E11", not wrong, "; ".join(wrong))


CHECKS = {
    "E1": e1,
    "E2": e2,
    "E3": e3,
    "E4": e4,
    "E5": e5,
    "E6": e6,
    "E7": e7,
    "E8": e8,
    "E9": e9,
    "E11": e11,
}


def main():
    if FAULT is not None and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    kit.FAULT = FAULT
    chosen = [ONLY] if ONLY else list(NAMES)
    for number in chosen:
        servers = []
        try:
            if number == "E10":
                servers = [kit.Server(post_ai=True), kit.Server()]
                e10(*servers)
            else:
                servers = [kit.Server()]
                CHECKS[number](servers[0])
        except (Fail, OSError, ValueError, KeyError, TypeError, IndexError) as error:
            stderr = "; ".join(s.stderr() for s in servers if s.stderr())
            check(number, False, f"{error}" + (f" (server: {stderr})" if stderr else ""))
        finally:
            for server in servers:
                server.close()
    passed = all(results.get(number) for number in chosen)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
