#!/usr/bin/python3
"""Gate E, the tools of Boltty's own AI (plan section 11, checks 47 to 53): which tools a request offers, what their
results hold, that nothing runs, and the cap on tool turns.

Usage: gate_conduct_tools.py [--app PATH] [--fault NAME] [--only E47|...] [--keep]

A private `boltty-server` next to --app, a private keyring with an Anthropic key, and the stand-in provider, which plays
the tool calls the check scripts. The contract is designs/gates-signin-conduct.md 1.7; the expected values were worked
out from plan section 4.3 before any build.

  E47 the list        The first request's tools are exactly four, in the order propose_command, read_screen,
                      read_block, get_cwd, each with a non-empty description and an input_schema of type object with the
                      properties and required list of the contract (propose_command: command string, explain string,
                      required [command]; read_block: number integer, required [number]; the other two none).
  E48 masked, cut     A pane that printed the output secret: read_screen and read_block (the printf run as a block) give
                      a result with no 8 consecutive characters of the secret and a run of 8 or more "*"; a block that
                      printed 40,000 bytes gives a result of at most 16,384 bytes (and more than 1,000).
  E48b let go of      With finished_output_mib 16 a small command, then one of 9 MiB in the same pane: read_block of the
                      small one (number 2) is an error that says exactly "error: the output of command ID is no longer
                      kept: a pane keeps 16 MiB of its finished commands".
  E49 nothing runs    propose_command {command: "touch MARKER"}: the answer's `proposed` is that command, the result the
                      provider gets is "Put in the input." (not an error), and MARKER is not made within 2 s.
  E50 unknown tool    A call to bash or run_command gets is_error true and "error: no such tool" and runs nothing
                      (MARKER is not made).
  E51 the cap         With ai_tool_turns 4 (the default) and a provider that asks for a tool every time: 5 requests, none
                      of the first four with tool_choice, the fifth with {"type": "none"}; unknown calls count. With 0:
                      one request with neither tools nor tool_choice. ai_tool_turns 11 is refused naming the key.
  E52 no tools        A model entry with tools false: no tools member, a system text with COMMAND: and EXPLAIN: and no
                      propose_command.
  E53 appended only   After two tool turns the third request begins with the second request's messages, and the second
                      with the first's, byte for byte (the tool calls and their results included).
"""

import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import conduct_kit as ck

Fail = ck.Fail
FAULTS = {
    "tool-unmasked": ["E48"],
    "tool-no-cut": ["E48"],
    "gone-output-reads-empty": ["E48b"],
    "propose-runs": ["E49"],
    "unknown-tool-runs": ["E50"],
    "unknown-tool-free": ["E51"],
    "cap-off-by-one": ["E51"],
    "cap-ignored": ["E51"],
    "tools-with-zero-cap": ["E51"],
    "tools-flag-ignored": ["E52"],
    "tool-result-rewritten": ["E53"],
}
G = ck.gate("tools", FAULTS)
SCHEMAS = {
    "propose_command": ({"command": "string", "explain": "string"}, ["command"]),
    "read_screen": ({}, []),
    "read_block": ({"number": "integer"}, ["number"]),
    "get_cwd": ({}, []),
}


def configure(owner, fake, models=None, **settings):
    reply = ck.models_set(
        owner, models or [ck.entry("anthropic", ck.MODEL, fake.base)], **ck.quiet_settings(**settings)
    )
    if not reply.get("ok"):
        raise Fail(f"ai_models_set: {reply.get('error')}")
    return reply


def run(owner, tab, fake, text, steps, seconds=30):
    mark = len(fake.posts())
    fake.script(steps)
    answer = ck.ask(owner, tab, text, model=ck.MID, seconds=seconds)
    return answer, fake.posts()[mark:]


def masked_ok(text):
    return not ck.leaks(text) and "*" * 8 in text


@G.check("E47", "the-list")
def e47(g, app, fault, keep):
    wrong = []
    with ck.stage(app, fault, keep) as (_server, owner, fake):
        configure(owner, fake)
        tab = ck.pane(owner)
        _, posts = run(owner, tab, fake, "list the files here", [ck.text_step("ok.")])
        tools = (posts[0]["body"] or {}).get("tools")
        if not isinstance(tools, list):
            raise Fail("the request has no tools list")
        names = [t.get("name") for t in tools]
        if names != ck.TOOLS:
            wrong.append(f"the tools are {names}")
        for tool in tools:
            name = tool.get("name")
            if name not in SCHEMAS:
                continue
            props, required = SCHEMAS[name]
            schema = tool.get("input_schema") or {}
            have = {k: (v or {}).get("type") for k, v in (schema.get("properties") or {}).items()}
            if not (tool.get("description") or "").strip():
                wrong.append(f"{name} has no description")
            if (
                schema.get("type") != "object"
                or have != props
                or sorted(schema.get("required") or []) != sorted(required)
            ):
                wrong.append(f"{name}: schema {schema}")
    g.say("E47", not wrong, "; ".join(wrong))


@G.check("E48", "masked-and-cut")
def e48(g, app, fault, keep):
    wrong = []
    printf = 'printf "value: %s\\n" "$FIXTURE_API_KEY"'
    with ck.stage(app, fault, keep) as (server, owner, fake):
        configure(owner, fake, ai_context_lines=0)
        # read_screen of a pane that printed the secret
        tab = ck.pane(owner)
        ck.type_in(owner, tab, printf + "\n")
        time.sleep(1.0)
        _, posts = run(owner, tab, fake, "what is on screen", [ck.tool_step("read_screen"), ck.text_step("done.")])
        results = ck.tool_results(posts[-1]) if len(posts) > 1 else []
        if not results:
            wrong.append("read_screen: no tool_result in the second request")
        elif not masked_ok(results[0][2]):
            wrong.append(
                "read_screen: the result is not masked"
                if not ck.leaks(results[0][2])
                else "read_screen: the secret is in the result"
            )
        # read_block of the same printf run as a block
        block_tab = ck.pane(owner, shell=False)
        owner.call(1, "run", tab_id=block_tab, argv=["/bin/sh", "-c", printf], cwd=str(server.home))
        time.sleep(1.5)
        _, posts = run(
            owner,
            block_tab,
            fake,
            "what did that print",
            [ck.tool_step("read_block", {"number": 1}), ck.text_step("done.")],
        )
        results = ck.tool_results(posts[-1]) if len(posts) > 1 else []
        if not results:
            wrong.append("read_block: no tool_result in the second request")
        elif not masked_ok(results[0][2]):
            wrong.append(
                "read_block: the result is not masked"
                if not ck.leaks(results[0][2])
                else "read_block: the secret is in the result"
            )
        # a block of 40,000 bytes
        big_tab = ck.pane(owner, shell=False)
        owner.call(
            1,
            "run",
            tab_id=big_tab,
            argv=["/bin/sh", "-c", "head -c 40000 /dev/zero | tr '\\000' x; echo"],
            cwd=str(server.home),
        )
        time.sleep(1.5)
        _, posts = run(
            owner, big_tab, fake, "and the big one", [ck.tool_step("read_block", {"number": 1}), ck.text_step("done.")]
        )
        results = ck.tool_results(posts[-1]) if len(posts) > 1 else []
        size = len(results[0][2].encode()) if results else -1
        if not 1000 < size <= 16384:
            wrong.append(f"the 40,000 byte block's result is {size} bytes, want 1,001 to 16,384")
    g.say("E48", not wrong, "; ".join(wrong))


@G.check("E48b", "let-go-of")
def e48b(g, app, fault, keep):
    wrong = []
    with ck.stage(app, fault, keep, settings={"finished_output_mib": 16}) as (server, owner, fake):
        configure(owner, fake, ai_context_lines=0)
        tab = ck.pane(owner, shell=False)
        ids = []
        for script in ("echo small", "head -c 9437184 /dev/zero | tr '\\000' x"):
            started = owner.call(1, "run", tab_id=tab, argv=["/bin/sh", "-c", script], cwd=str(server.home))
            ids.append(started["command_id"])
            if not owner.call(1, "wait", tab_id=tab, command_id=ids[-1], timeout_ms=20000).get("done"):
                raise Fail(f"{script!r} did not end within 20 s")
        _, posts = run(
            owner, tab, fake, "and the first", [ck.tool_step("read_block", {"number": 2}), ck.text_step("done.")]
        )
        results = ck.tool_results(posts[-1]) if len(posts) > 1 else []
        said = f"the output of command {ids[0]} is no longer kept: a pane keeps 16 MiB of its finished commands"
        want = [(True, f"error: {said}")]
        got = [(is_error, text) for _, is_error, text in results]
        if got != want:
            wrong.append(f"read_block gave {str(got)[:300]}, want {want}")
    g.say("E48b", not wrong, "; ".join(wrong))


@G.check("E49", "propose-runs-nothing")
def e49(g, app, fault, keep):
    wrong = []
    with ck.stage(app, fault, keep) as (server, owner, fake):
        configure(owner, fake)
        tab = ck.pane(owner)
        marker = server.work / "marker-e49"
        command = f"touch {marker}"
        answer, posts = run(
            owner,
            tab,
            fake,
            "make a marker",
            [
                ck.tool_step("propose_command", {"command": command, "explain": "Makes a marker."}),
                ck.text_step("It is in your input."),
            ],
        )
        time.sleep(2.0)
        if answer.get("proposed") != command:
            wrong.append(f"proposed is {answer.get('proposed')!r}, want {command!r}")
        results = ck.tool_results(posts[-1]) if len(posts) > 1 else []
        if not results or results[0][2] != "Put in the input." or results[0][1]:
            wrong.append(f"the result the provider got is {results}")
        if marker.exists():
            wrong.append("the command ran")
    g.say("E49", not wrong, "; ".join(wrong))


@G.check("E50", "unknown-tool-refused")
def e50(g, app, fault, keep):
    wrong = []
    with ck.stage(app, fault, keep) as (server, owner, fake):
        configure(owner, fake)
        tab = ck.pane(owner)
        marker = server.work / "marker-e50"
        for name in ("bash", "run_command"):
            _, posts = run(
                owner,
                tab,
                fake,
                f"use {name}",
                [ck.tool_step(name, {"command": f"touch {marker}"}), ck.text_step("I cannot.")],
            )
            results = ck.tool_results(posts[-1]) if len(posts) > 1 else []
            if not results or not results[0][1] or results[0][2] != "error: no such tool":
                wrong.append(f"{name}: the result is {results}")
        time.sleep(1.5)
        if marker.exists():
            wrong.append("an unknown tool ran a command")
    g.say("E50", not wrong, "; ".join(wrong))


def chain(owner, tab, fake, text, names):
    """Questions where the provider asks for one tool per request (`names`, one per request), then answers in text."""
    steps = [
        ck.tool_step(
            name,
            {"command": "true"} if name not in ck.TOOLS else ({"number": 1} if name == "read_block" else {}),
            call_id=f"toolu_{i}",
        )
        for i, name in enumerate(names, 1)
    ]
    steps.append(ck.text_step("Enough tools."))
    return run(owner, tab, fake, text, steps, seconds=40)


@G.check("E51", "the-cap")
def e51(g, app, fault, keep):
    wrong = []
    with ck.stage(app, fault, keep) as (_server, owner, fake):
        configure(owner, fake)
        tab = ck.pane(owner)
        for label, names in (
            ("four known tools", ["get_cwd"] * 4),
            ("unknown calls count", ["bash", "run_command", "get_cwd", "get_cwd"]),
        ):
            _, posts = chain(owner, tab, fake, label, names)
            if len(posts) != 5:
                wrong.append(f"{label}: {len(posts)} requests, want 5")
                continue
            for index, request in enumerate(posts, 1):
                choice = (request["body"] or {}).get("tool_choice")
                if index < 5 and choice == {"type": "none"}:
                    wrong.append(f"{label}: request {index} already has tool_choice none")
                if index == 5 and choice != {"type": "none"}:
                    wrong.append(f"{label}: request 5 has tool_choice {choice!r}, want none")
        configure(owner, fake, ai_tool_turns=0)
        _, posts = run(owner, ck.pane(owner), fake, "no tools please", [ck.text_step("ok.")])
        body = posts[0]["body"] or {}
        if "tools" in body or "tool_choice" in body:
            wrong.append(f"ai_tool_turns 0 still sends {[k for k in ('tools', 'tool_choice') if k in body]}")
        refused = ck.models_set(owner, [ck.entry("anthropic", ck.MODEL, fake.base)], ai_tool_turns=11)
        if refused.get("ok") or "ai_tool_turns" not in str(refused.get("error")):
            wrong.append(f"ai_tool_turns 11 gave {refused}")
    g.say("E51", not wrong, "; ".join(wrong))


@G.check("E52", "tools-flag-off")
def e52(g, app, fault, keep):
    wrong = []
    with ck.stage(app, fault, keep) as (_server, owner, fake):
        configure(owner, fake, [ck.entry("anthropic", ck.MODEL, fake.base, tools=False)])
        tab = ck.pane(owner)
        _, posts = run(owner, tab, fake, "find big files", [ck.text_step("COMMAND: du -sh *\nEXPLAIN: Sizes.")])
        body = posts[0]["body"] or {}
        system = ck.system_text(body)
        if "tools" in body:
            wrong.append("a model with tools false still gets a tools member")
        if "propose_command" in system or "<tools>" in system:
            wrong.append("the system text still names the tools")
        if "COMMAND:" not in system or "EXPLAIN:" not in system:
            wrong.append("the system text lacks the text answer forms")
    g.say("E52", not wrong, "; ".join(wrong))


@G.check("E53", "appended-only")
def e53(g, app, fault, keep):
    wrong = []
    with ck.stage(app, fault, keep) as (_server, owner, fake):
        configure(owner, fake)
        tab = ck.pane(owner)
        _, posts = chain(owner, tab, fake, "where am I and what is on screen", ["get_cwd", "read_screen"])
        if len(posts) != 3:
            raise Fail(f"{len(posts)} requests, want 3")
        wrong += ck.prefix_wrong(posts)
        last = posts[-1]["body"]["messages"]
        kinds = [
            [b.get("type") for b in m["content"]] if isinstance(m.get("content"), list) else ["text"] for m in last
        ]
        if kinds[-1] != ["tool_result"] or "tool_use" not in kinds[-2]:
            wrong.append(f"the third request's messages end {kinds[-3:]}")
    g.say("E53", not wrong, "; ".join(wrong))


if __name__ == "__main__":
    sys.exit(G.main(sys.argv[1:]))
