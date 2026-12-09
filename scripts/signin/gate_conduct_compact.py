#!/usr/bin/python3
"""Gate F, compaction of Boltty's own AI conversations (plan section 11, checks 54 to 65).

Usage: gate_conduct_compact.py [--app PATH] [--fault NAME] [--only F54|...] [--keep]

A private `boltty-server` next to --app, a private keyring with an Anthropic key and the stand-in provider, which reports
the token counts the check scripts (conduct_fake.py). Every window is 10,000 tokens (the model entry's context_window), the
default trigger 80 percent, so a conversation compacts at 8,000 tokens in use. "In use" is the contract's: the provider's
count after the last answer plus ceil(bytes / 4) of the new user turn (designs/gates-signin-conduct.md 1.4); each check
learns that estimate from a throwaway pane first, so the edge is exact. The expected values were worked out from plan 6.3
before any build.

  F54 the share       Last answer's count plus the new question = 7,999: no summary request, one request (the question);
                      = 8,000: a summary request first, then the question, which carries the summary.
  F55 the user's size The same count compacts with the user's window of 10,000 although the provider reported 200,000;
                      without the user's value (200,000 detected) it does not.
  F56 the summary     The summary request has the same tools and system as the conversation, the conversation's messages
                      byte for byte, then one user turn that is exactly the plan's instruction, and tool_choice none. A
                      reply that calls a tool makes no record, sends no question and says why.
  F57 after it        The next request has the same tools and system, then the summary turn, the kept turns byte for
                      byte (as the summary request held them) and the question; the turn after that only appends.
  F58 what is kept    With a tool call in the history and a budget that ends inside a call and its result: the kept
                      turns are a suffix of the conversation, within the budget, never starting with a tool result and
                      never holding a call without its result.
  F59 the record      The record holds every field of 6.3 with the values the check worked out.
  F60 run             last_proposed.run is yes when a block with the proposed text followed it, no when none did, and
                      unknown when the pane's blocks cannot be read (BOLTTY_GATE_AI_BLOCKS=off).
  F61 second          A second compaction sends the first summary inside <previous-summary> tags and an instruction
                      that starts "Update the checkpoint with what is new; keep what still matters".
  F62 the transcript  The pre-compaction transcript is kept whole (every turn, in order) and masked: no 8 consecutive
                      characters of the planted secret in it.
  F63 auto-compact off Nothing is compacted at 8,500 of 10,000; a question that would pass the window is not sent and the
                      notice is exactly the plan's with Compact now; Compact now compacts and the question then goes.
  F64 idle            Five minutes of silence above the idle share (50 percent) compacts at the next question with trigger
                      idle; not below the share, not after 4 minutes, not with the minutes at 0, not with auto-compact off,
                      not without a wait.
  F65 the line        One line per compaction in the conversation, exactly "Earlier messages were summarised to make room
                      (the conversation reached 80% of 10,000 tokens). View them.", on the feature that asked.
"""

import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import conduct_kit as ck

Fail = ck.Fail
FAULTS = {
    "compact-at-wrong-share": ["F54"],
    "compact-estimator-off": ["F54"],
    "compaction-uses-detected": ["F55"],
    "summary-different-system": ["F56"],
    "summary-allows-tools": ["F56"],
    "failed-compaction-changes-state": ["F56"],
    "kept-splits-tool-pair": ["F58"],
    "kept-over-budget": ["F58"],
    "record-missing-field": ["F59"],
    "run-always-yes": ["F60"],
    "no-previous-summary": ["F61"],
    "transcript-unmasked": ["F62"],
    "auto-off-compacts": ["F63"],
    "auto-off-trims": ["F63"],
    "notice-text-wrong": ["F63"],
    "idle-ignores-share": ["F64"],
    "idle-when-off": ["F64"],
    "idle-no-wait": ["F64"],
    "line-percent-wrong": ["F65"],
}
G = ck.gate("compact", FAULTS)
WINDOW = 10000
QUESTION = "edge question about the disk usage here"
DEFAULT_TEXT = "DEFAULT-FOR-GATE: you help at a terminal."
RECORD_KEYS = {
    "format",
    "id",
    "time",
    "trigger",
    "pane",
    "cwd",
    "route",
    "window",
    "window_source",
    "levels",
    "last_proposed",
    "tokens_before",
    "tokens_after",
    "summary",
    "kept",
    "usage",
}


def configure(owner, fake, models=None, window=WINDOW, **settings):
    models = models or [ck.entry("anthropic", ck.MODEL, fake.base, context_window=window)]
    base = {"ai_compact_at": 80, "ai_compact_keep_tokens": 1000, "ai_auto_compact": True}
    base.update(settings)
    reply = ck.models_set(owner, models, **ck.quiet_settings(**base))
    if not reply.get("ok"):
        raise Fail(f"ai_models_set: {reply.get('error')}")


def estimate(owner, fake, question=QUESTION):
    """The new-turn estimate of `question`: from the one request a throwaway pane's first question makes."""
    tab = ck.pane(owner)
    mark = len(fake.posts())
    fake.script([ck.text_step("ok.")])
    ck.ask(owner, tab, question, model=ck.MID)
    last = fake.posts()[mark]["body"]["messages"][-1]
    return ck.tokens(ck.message_text(last))


def warm(owner, tab, fake, total, text="warm-up question"):
    """A question whose answer makes the conversation `total` tokens by the provider's count."""
    fake.script([ck.usage_step(total)])
    return ck.ask(owner, tab, text, model=ck.MID)


def ask_edge(owner, tab, fake, steps, question=QUESTION, feature="ask"):
    """The edge question with `steps` scripted; returns (answer, the requests it made)."""
    mark = len(fake.posts())
    fake.script(steps)
    answer = ck.ask(owner, tab, question, model=ck.MID, feature=feature)
    return answer, fake.posts()[mark:]


def summarised(requests):
    return [r for r in requests if ck.is_summary_request(r)]


# ---------------------------------------------------------------- F54, F55


@G.check("F54", "the-share")
def f54(g, app, fault, keep):
    wrong = []
    with ck.stage(app, fault, keep) as (_server, owner, fake):
        configure(owner, fake)
        est = estimate(owner, fake)
        for total, expect in ((7999, False), (8000, True)):
            tab = ck.pane(owner)
            warm(owner, tab, fake, total - est)
            _answer, made = ask_edge(
                owner,
                tab,
                fake,
                [ck.text_step(ck.SUMMARY_TEXT), ck.text_step("Use du.")] if expect else [ck.text_step("Use du.")],
            )
            found = summarised(made)
            if expect:
                if len(made) != 2 or len(found) != 1 or made[0] is not found[0]:
                    wrong.append(
                        f"{total} in use: {len(made)} requests, {len(found)} summary (want the summary first, then the question)"
                    )
                elif ck.SUMMARY_TEXT.split("\n")[0] not in ck.message_text(made[1]["body"]["messages"][0]):
                    wrong.append(f"{total} in use: the question does not carry the summary")
            elif len(made) != 1 or found:
                wrong.append(f"{total} in use: {len(made)} requests with {len(found)} summary, want 1 and none")
    g.say("F54", not wrong, "; ".join(wrong))


@G.check("F55", "the-users-window")
def f55(g, app, fault, keep):
    wrong = []
    with ck.stage(app, fault, keep) as (_server, owner, fake):
        fake.models([{"id": ck.MODEL, "type": "model", "max_input_tokens": 200000}])
        for label, user_window, expect in (("the user's 10,000", WINDOW, True), ("the detected 200,000", None, False)):
            models = [
                ck.entry("anthropic", ck.MODEL, fake.base, **({"context_window": user_window} if user_window else {}))
            ]
            configure(owner, fake, models)
            owner.ask(4, "ai_test", model=ck.MID)
            est = estimate(owner, fake)
            tab = ck.pane(owner)
            warm(owner, tab, fake, 8000 - est)
            _, made = ask_edge(
                owner,
                tab,
                fake,
                [ck.text_step(ck.SUMMARY_TEXT), ck.text_step("Use du.")] if expect else [ck.text_step("Use du.")],
            )
            if bool(summarised(made)) != expect:
                wrong.append(f"with {label}: {'no summary' if expect else 'a summary'} at 8,000 tokens")
    g.say("F55", not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- F56, F57


def forced(owner, fake, tab, est, total=8000):
    """A conversation at `total` in use with the edge question next; returns the requests of the warm-up question."""
    mark = len(fake.posts())
    warm(owner, tab, fake, total - est)
    return fake.posts()[mark:]


@G.check("F56", "the-summary-request")
def f56(g, app, fault, keep):
    wrong = []
    with ck.stage(app, fault, keep) as (_server, owner, fake):
        configure(owner, fake)
        est = estimate(owner, fake)
        tab = ck.pane(owner)
        before = forced(owner, fake, tab, est)
        _, made = ask_edge(
            owner,
            tab,
            fake,
            [
                ck.text_step(
                    ck.SUMMARY_TEXT, usage={"input_tokens": 8100, "output_tokens": 140, "cache_read_input_tokens": 0}
                ),
                ck.text_step("Use du."),
            ],
        )
        found = summarised(made)
        if len(found) != 1:
            raise Fail(f"{len(found)} summary requests")
        summary, prior = found[0], before[-1]
        a, b = ck.request_parts(prior), ck.request_parts(summary)
        if a["tools"] != b["tools"]:
            wrong.append("the summary request's tools differ from the conversation's")
        if a["system"] != b["system"]:
            wrong.append("the summary request's system differs from the conversation's")
        if b["messages"][: len(a["messages"])] != a["messages"]:
            wrong.append("the summary request does not begin with the conversation's messages byte for byte")
        last = ck.message_text(summary["body"]["messages"][-1])
        if last.strip() != ck.SUMMARY_INSTRUCTION:
            wrong.append(f"the instruction is {last[:80]!r}...")
        if summary["body"].get("tool_choice") != {"type": "none"}:
            wrong.append(f"tool_choice is {summary['body'].get('tool_choice')!r}, want none")
        # a summary that calls a tool fails and changes nothing
        tab2 = ck.pane(owner)
        forced(owner, fake, tab2, est)
        before_turns = len(ck.conversation(owner, tab2)["turns"])
        answer, made = ask_edge(owner, tab2, fake, [ck.tool_step("get_cwd"), ck.text_step("Use du.")])
        records = ck.compactions(owner, tab2)["compactions"]
        if records:
            wrong.append("a summary that called a tool still made a record")
        if len(made) != 1 or not ck.is_summary_request(made[0]):
            wrong.append(f"after the failed summary {len(made)} requests were made (want only the summary request)")
        if (answer or {}).get("state") != "failed" or "compact" not in ((answer or {}).get("error") or "").lower():
            wrong.append(
                f"the answer is {(answer or {}).get('state')!r} {(answer or {}).get('error')!r}, want failed and a text that says compaction"
            )
        turns = ck.conversation(owner, tab2)["turns"]
        if [t for t in turns if (t.get("kind") or "message") == "compaction"]:
            wrong.append("a failed compaction left a compaction line")
        if len(turns) < before_turns:
            wrong.append("a failed compaction removed turns")
    g.say("F56", not wrong, "; ".join(wrong))


def block_text(request, index):
    return ck.message_text(request["body"]["messages"][index])


@G.check("F57", "after-the-summary")
def f57(g, app, fault, keep):
    wrong = []
    with ck.stage(app, fault, keep) as (_server, owner, fake):
        configure(owner, fake)
        est = estimate(owner, fake)
        tab = ck.pane(owner)
        for number in range(1, 5):
            fake.script([ck.text_step("a" * 600)])
            ck.ask(owner, tab, "q" + str(number) * 1 + "b" * 600, model=ck.MID)
        warm(owner, tab, fake, 8000 - est, "w" * 600)
        _, made = ask_edge(owner, tab, fake, [ck.text_step(ck.SUMMARY_TEXT), ck.text_step("Use du.")])
        found = summarised(made)
        if len(found) != 1 or len(made) != 2:
            raise Fail(f"{len(found)} summary requests among {len(made)}")
        summary, after = found[0], made[1]
        count = len(ck.request_parts(summary)["messages"]) - 1  # the conversation's turns (without the instruction)
        s, a = ck.request_parts(summary), ck.request_parts(after)
        if s["tools"] != a["tools"] or s["system"] != a["system"]:
            wrong.append("tools or system changed across the compaction")
        first = block_text(after, 0)
        if not (
            first.lstrip().startswith("<summary>") and "</summary>" in first and ck.SUMMARY_TEXT.split("\n")[0] in first
        ):
            wrong.append(f"the first message is not the summary: {first[:60]!r}")
        kept = len(a["messages"]) - 2
        if kept < 1:
            wrong.append("no turns were kept")
        elif a["messages"][1 : 1 + kept] != s["messages"][count - kept : count]:
            wrong.append("the kept turns are not the conversation's last turns byte for byte")
        # the turn after that only appends
        _, more = ask_edge(owner, tab, fake, [ck.text_step("Again.")], question="and then one more thing")
        wrong += ck.prefix_wrong([after, more[-1]])
    g.say("F57", not wrong, "; ".join(wrong[:4]))


# ---------------------------------------------------------------- F58


def tool_pair_wrong(messages):
    """The problems of a kept run of messages: it starts on a tool result, a call lacks its result, a result its call."""
    wrong = []
    kinds = [
        [b.get("type") for b in m["content"]] if isinstance(m.get("content"), list) else ["text"] for m in messages
    ]
    if messages and messages[0].get("role") == "user" and kinds[0] and all(k == "tool_result" for k in kinds[0]):
        wrong.append("the kept turns start with a tool result")
    calls = {
        b["id"]
        for m in messages
        if isinstance(m.get("content"), list)
        for b in m["content"]
        if b.get("type") == "tool_use"
    }
    results = {
        b["tool_use_id"]
        for m in messages
        if isinstance(m.get("content"), list)
        for b in m["content"]
        if b.get("type") == "tool_result"
    }
    if calls - results:
        wrong.append("a kept tool call has no kept result")
    if results - calls:
        wrong.append("a kept tool result has no kept call")
    return wrong


@G.check("F58", "what-is-kept")
def f58(g, app, fault, keep):
    wrong = []
    with ck.stage(app, fault, keep) as (server, owner, fake):
        configure(owner, fake)
        block_tab = ck.pane(owner, shell=False)
        owner.call(
            1,
            "run",
            tab_id=block_tab,
            argv=["/bin/sh", "-c", "head -c 380 /dev/zero | tr '\\000' k; echo"],
            cwd=str(server.home),
        )
        time.sleep(1.5)
        # u1 a1 | u2 a2(call, 1,200 bytes of text) u2r(result) a2f | u3 a3
        fake.script([ck.text_step("one.")])
        ck.ask(owner, block_tab, "first small question", model=ck.MID)
        fake.script([ck.tool_step("read_block", {"number": 1}, text="y" * 1200), ck.text_step("z" * 1000)])
        ck.ask(owner, block_tab, "read that block please", model=ck.MID)
        fake.script([ck.text_step("w" * 1000)])
        ck.ask(owner, block_tab, "t" * 1000, model=ck.MID)
        fake.script([ck.text_step(ck.SUMMARY_TEXT), ck.text_step("Use du.")])
        owner.call(4, "ai_compact", tab_id=block_tab)
        mark = len(fake.posts())
        fake.script([ck.text_step("Fine.")])
        ck.ask(owner, block_tab, "continue", model=ck.MID)
        request = fake.posts()[mark]["body"]
        kept = request["messages"][1:-1]
        wrong += tool_pair_wrong(kept)
        total = sum(ck.tokens(ck.message_text(m)) for m in kept)
        if total > 1000:
            wrong.append(f"the kept turns hold {total} tokens, over the budget of 1,000")
        if not kept:
            wrong.append("nothing was kept")
        texts = [ck.message_text(m) for m in kept]
        if kept and ("w" * 100) not in texts[-1] and ("w" * 100) not in "".join(texts):
            wrong.append("the newest turns are not the ones kept")
    g.say("F58", not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- F59, F60


@G.check("F59", "the-record")
def f59(g, app, fault, keep):
    wrong = []
    with ck.stage(app, fault, keep) as (_server, owner, fake):
        configure(
            owner,
            fake,
            [ck.entry("anthropic", ck.MODEL, fake.base, context_window=WINDOW, prompt="M444", prompt_mode="add")],
            ai_default_prompt=DEFAULT_TEXT,
            ai_system_prompt="G1",
            ai_system_prompt_mode="add",
            ai_provider_prompts={"anthropic": {"prompt": "P22", "mode": "replace"}},
            ai_ask_prompt="A5555",
            ai_ask_prompt_mode="add",
        )
        est = estimate(owner, fake)
        tab = ck.pane(owner)
        warm(owner, tab, fake, 8000 - est)
        usage = {"input_tokens": 8100, "output_tokens": 140, "cache_read_input_tokens": 0}
        ask_edge(owner, tab, fake, [ck.text_step(ck.SUMMARY_TEXT, usage=usage), ck.text_step("Use du.")])
        records = ck.compactions(owner, tab)["compactions"]
        if len(records) != 1:
            raise Fail(f"{len(records)} compaction records")
        record = records[0]
        missing = RECORD_KEYS - set(record)
        if missing:
            wrong.append(f"missing fields {sorted(missing)}")
        transcript_ids = [
            t.get("id")
            for t in owner.call(4, "ai_compaction_transcript", tab_id=tab, compaction=record.get("id")).get("turns", [])
        ]
        levels = record.get("levels") or {}
        expected = {
            "format": 1,
            "trigger": "auto",
            "route": ck.MID,
            "window": WINDOW,
            "window_source": "user",
            "tokens_before": 8000,
            "summary": ck.SUMMARY_TEXT,
            "usage": {"input": 8100, "output": 140},
            "last_proposed": {"command": None, "run": None},
        }
        for key, value in expected.items():
            if key in record and record[key] != value:
                wrong.append(f"{key} is {record[key]!r}, want {value!r}")
        for key, shape in {
            "global": ("add", 2),
            "provider": ("replace", 3),
            "model": ("add", 4),
            "feature": ("add", 5),
        }.items():
            level = levels.get(key) or {}
            if (level.get("mode"), level.get("chars")) != shape:
                wrong.append(f"levels.{key} is {level}, want mode and chars {shape}")
        if (levels.get("default") or {}).get("hash") != ck.sha(DEFAULT_TEXT):
            wrong.append("levels.default.hash is not the SHA-256 of the default text in force")
        if not (
            isinstance(record.get("time"), int)
            and record["time"] > 0
            and isinstance(record.get("id"), str)
            and record["id"]
        ):
            wrong.append("time or id is not what the contract says")
        if not (isinstance(record.get("pane"), str) and record["pane"] and str(record.get("cwd", "")).startswith("/")):
            wrong.append(f"pane {record.get('pane')!r} or cwd {record.get('cwd')!r}")
        if not (
            isinstance(record.get("tokens_after"), int) and 0 < record["tokens_after"] < record.get("tokens_before", 0)
        ):
            wrong.append(f"tokens_after is {record.get('tokens_after')!r}")
        kept = record.get("kept")
        if not (
            isinstance(kept, list)
            and kept
            and set(kept) <= set(transcript_ids)
            and kept == transcript_ids[len(transcript_ids) - len(kept) :]
        ):
            wrong.append(f"kept is {kept!r}, not the last turn ids of {transcript_ids!r}")
    g.say("F59", not wrong, "; ".join(wrong))


@G.check("F60", "run-yes-no-unknown")
def f60(g, app, fault, keep):
    wrong = []
    command = "echo proposed-by-the-model-f60"
    other = "echo something-else-f60"
    with ck.stage(app, fault, keep) as (_server, owner, fake):
        configure(owner, fake)
        for label, typed, expect in (("yes", command, "yes"), ("no", other, "no")):
            tab = ck.pane(owner)
            ck.marked_shell(owner, tab)
            fake.script([ck.tool_step("propose_command", {"command": command}), ck.text_step("In your input.")])
            ck.ask(owner, tab, f"suggest {label}", model=ck.MID)
            ck.type_in(owner, tab, typed + "\n")
            time.sleep(1.5)
            fake.script([ck.text_step(ck.SUMMARY_TEXT)])
            owner.call(4, "ai_compact", tab_id=tab)
            record = (ck.compactions(owner, tab)["compactions"] or [{}])[-1]
            got = record.get("last_proposed") or {}
            if (got.get("command"), got.get("run")) != (command, expect):
                wrong.append(f"{label}: last_proposed is {got}, want ({command!r}, {expect!r})")
    # blocks that cannot be read
    with ck.stage(app, fault, keep, extra_env={"BOLTTY_GATE_AI_BLOCKS": "off"}) as (_server, owner, fake):
        configure(owner, fake)
        tab = ck.pane(owner)
        ck.marked_shell(owner, tab)
        fake.script([ck.tool_step("propose_command", {"command": command}), ck.text_step("In your input.")])
        ck.ask(owner, tab, "suggest unknown", model=ck.MID)
        ck.type_in(owner, tab, command + "\n")
        time.sleep(1.5)
        fake.script([ck.text_step(ck.SUMMARY_TEXT)])
        owner.call(4, "ai_compact", tab_id=tab)
        got = ((ck.compactions(owner, tab)["compactions"] or [{}])[-1]).get("last_proposed") or {}
        if (got.get("command"), got.get("run")) != (command, "unknown"):
            wrong.append(f"unreadable blocks: last_proposed is {got}, want unknown")
    g.say("F60", not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- F61, F62


@G.check("F61", "second-compaction")
def f61(g, app, fault, keep):
    wrong = []
    first_text = "FIRST-SUMMARY-MARK " + ck.SUMMARY_TEXT
    with ck.stage(app, fault, keep) as (_server, owner, fake):
        configure(owner, fake)
        tab = ck.pane(owner)
        fake.script([ck.text_step("one."), ck.text_step("two.")])
        ck.ask(owner, tab, "first", model=ck.MID)
        ck.ask(owner, tab, "second", model=ck.MID)
        fake.script([ck.text_step(first_text)])
        owner.call(4, "ai_compact", tab_id=tab)
        fake.script([ck.text_step("three.")])
        ck.ask(owner, tab, "third", model=ck.MID)
        mark = len(fake.posts())
        fake.script([ck.text_step("SECOND-SUMMARY " + ck.SUMMARY_TEXT)])
        owner.call(4, "ai_compact", tab_id=tab)
        made = fake.posts()[mark:]
        found = summarised(made)
        if len(found) != 1:
            raise Fail(f"{len(found)} summary requests for the second compaction")
        last = ck.message_text(found[0]["body"]["messages"][-1])
        if not last.startswith(ck.UPDATE_START):
            wrong.append(f"the instruction starts {last[:70]!r}")
        if not (
            "<previous-summary>" in last
            and "</previous-summary>" in last
            and "FIRST-SUMMARY-MARK" in last.split("<previous-summary>")[-1]
        ):
            wrong.append("the first summary is not inside <previous-summary> tags")
        records = ck.compactions(owner, tab)["compactions"]
        if len(records) != 2 or "SECOND-SUMMARY" not in (records[-1].get("summary") or ""):
            wrong.append(
                f"{len(records)} records, the last summary {records[-1].get('summary')!r}" if records else "no records"
            )
    g.say("F61", not wrong, "; ".join(wrong))


@G.check("F62", "the-transcript")
def f62(g, app, fault, keep):
    wrong = []
    with ck.stage(app, fault, keep) as (_server, owner, fake):
        configure(owner, fake)
        tab = ck.pane(owner)
        ck.type_in(owner, tab, 'printf "value: %s\\n" "$FIXTURE_API_KEY"\n')
        time.sleep(1.0)
        fake.script([ck.tool_step("read_screen"), ck.text_step(f"The value shown is {ck.SECRET}.")])
        ck.ask(owner, tab, "what is on the screen", model=ck.MID)
        fake.script([ck.text_step("two.")])
        ck.ask(owner, tab, "a second question", model=ck.MID)
        before = [t for t in ck.conversation(owner, tab)["turns"] if t.get("role")]
        fake.script([ck.text_step(f"## Goal\nThe value {ck.SECRET} was shown.\n" + ck.SUMMARY_TEXT)])
        record_id = owner.call(4, "ai_compact", tab_id=tab)["id"]
        reply = owner.call(4, "ai_compaction_transcript", tab_id=tab, compaction=record_id)
        transcript = reply.get("turns", [])
        text = str(transcript)
        if ck.leaks(text):
            wrong.append("the transcript holds the planted secret")
        if len(transcript) < len(before):
            wrong.append(f"the transcript has {len(transcript)} turns, the conversation had {len(before)}")
        first = next((t for t in transcript if t.get("role") == "user"), {})
        if "what is on the screen" not in str(first):
            wrong.append("the transcript does not begin with the first question")
        record = (ck.compactions(owner, tab)["compactions"] or [{}])[-1]
        if ck.leaks(str(record)):
            wrong.append("the record holds the planted secret")
    g.say("F62", not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- F63


NOTICE = {
    "kind": "window-full",
    "text": "This conversation has reached the context window of key/anthropic/mid-x (10,000 tokens).",
    "button": "Compact now",
}


@G.check("F63", "auto-compact-off")
def f63(g, app, fault, keep):
    wrong = []
    with ck.stage(app, fault, keep) as (_server, owner, fake):
        configure(owner, fake, ai_auto_compact=False)
        est = estimate(owner, fake)
        tab = ck.pane(owner)
        warm(owner, tab, fake, 8500 - est)
        _, made = ask_edge(owner, tab, fake, [ck.text_step("Use du.")])
        if len(made) != 1 or summarised(made):
            wrong.append(
                f"at 8,500 of 10,000: {len(made)} requests, {len(summarised(made))} summaries, want 1 and none"
            )
        if ck.compactions(owner, tab).get("notice"):
            wrong.append("a notice at 8,500 of 10,000")
        tab2 = ck.pane(owner)
        warm(owner, tab2, fake, 10000 - est + 5)
        _, made = ask_edge(owner, tab2, fake, [ck.text_step("Use du.")])
        if made:
            wrong.append(f"a question that passes the window was sent ({len(made)} requests)")
        notice = ck.compactions(owner, tab2).get("notice")
        if notice != NOTICE:
            wrong.append(f"the notice is {notice!r}")
        # Compact now, then the question goes
        fake.script([ck.text_step(ck.SUMMARY_TEXT), ck.text_step("Use du.")])
        mark = len(fake.posts())
        owner.call(4, "ai_compact", tab_id=tab2)
        records = ck.compactions(owner, tab2)
        if len(records["compactions"]) != 1 or records["compactions"][0].get("trigger") != "manual":
            wrong.append(f"Compact now made {records['compactions']!r}")
        answer = ck.ask(owner, tab2, QUESTION, model=ck.MID)
        sent = [r for r in fake.posts()[mark:] if not ck.is_summary_request(r)]
        if (answer or {}).get("state") != "done" or len(sent) != 1:
            wrong.append(
                f"after Compact now the question gave {(answer or {}).get('state')!r} with {len(sent)} requests"
            )
        if ck.compactions(owner, tab2).get("notice"):
            wrong.append("the notice stays after Compact now")
    g.say("F63", not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- F64


@G.check("F64", "idle")
def f64(g, app, fault, keep):
    wrong = []
    with ck.stage(app, fault, keep) as (server, owner, fake):
        configure(owner, fake, ai_compact_idle_minutes=5, ai_compact_idle_share=50)
        est = estimate(owner, fake)
        offset = [0]

        def case(label, total, advance, expect, trigger=None, **settings):
            if settings:
                configure(
                    owner,
                    fake,
                    ai_compact_idle_minutes=settings.pop("minutes", 5),
                    ai_compact_idle_share=50,
                    **settings,
                )
            tab = ck.pane(owner)
            warm(owner, tab, fake, total - est)
            offset[0] += advance
            server.advance_clock(offset[0])
            _, made = ask_edge(
                owner,
                tab,
                fake,
                [ck.text_step(ck.SUMMARY_TEXT), ck.text_step("Use du.")] if expect else [ck.text_step("Use du.")],
            )
            did = bool(summarised(made))
            if did != expect:
                wrong.append(f"{label}: {'no compaction' if expect else 'a compaction'}")
            elif expect:
                records = ck.compactions(owner, tab)["compactions"]
                if not records or records[-1].get("trigger") != trigger:
                    wrong.append(f"{label}: trigger {(records[-1:] or [{}])[0].get('trigger')!r}, want {trigger!r}")

        case("6 minutes idle at 60 percent", 6000, 360, True, "idle")
        case("6 minutes idle at 40 percent", 4000, 360, False)
        case("4 minutes idle at 60 percent", 6000, 240, False)
        case("no wait at 60 percent", 6000, 0, False)
        case("idle minutes 0", 6000, 360, False, minutes=0)
        case("auto-compact off", 6000, 360, False, ai_auto_compact=False)
    g.say("F64", not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- F65


@G.check("F65", "the-line")
def f65(g, app, fault, keep):
    wrong = []
    line = "Earlier messages were summarised to make room (the conversation reached 80% of 10,000 tokens). View them."
    with ck.stage(app, fault, keep) as (_server, owner, fake):
        configure(owner, fake)
        est = estimate(owner, fake)
        for feature in ("ask", "panel"):
            tab = ck.pane(owner)
            warm(owner, tab, fake, 8000 - est)
            ask_edge(owner, tab, fake, [ck.text_step(ck.SUMMARY_TEXT), ck.text_step("Use du.")], feature=feature)
            lines = [t for t in ck.conversation(owner, tab)["turns"] if t.get("kind") == "compaction"]
            if len(lines) != 1:
                wrong.append(f"{feature}: {len(lines)} compaction lines, want 1")
            elif lines[0].get("text") != line or lines[0].get("feature") != feature:
                wrong.append(f"{feature}: the line is {lines[0].get('text')!r} on {lines[0].get('feature')!r}")
    g.say("F65", not wrong, "; ".join(wrong))


if __name__ == "__main__":
    sys.exit(G.main(sys.argv[1:]))
