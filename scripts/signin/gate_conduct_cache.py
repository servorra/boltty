#!/usr/bin/python3
"""Gate D, caching, the context window and retries of Boltty's own AI (plan section 11, checks 32 to 38 and 40 to 45).

Usage: gate_conduct_cache.py [--app PATH] [--fault NAME] [--only D32|...] [--keep]

Each check starts a private `boltty-server` next to --app (else $BOLTTY_BIN, else target/release/boltty) with a private
keyring holding an Anthropic key and an xAI key, and the stand-in provider (conduct_fake.py) steered by the check. The
contract the build is written against is designs/gates-signin-conduct.md; the expected values below were worked out from
plan sections 6.1, 6.2 and 6.4 before any build. A fault goes to the server in BOLTTY_CONTROL_FAULT.

  D32 cache fields    An Anthropic key-route request has a top-level cache_control {"type": "ephemeral"}, a system that
                      is a list of blocks whose last block has it too, and between 2 and 4 cache_control members in all.
  D33 byte-stable     Six questions in one pane (the folder changes after the third): in every request `tools`, `system`
                      and the order of the body's members are the same text byte for byte, and each request's messages
                      begin with the previous request's messages byte for byte. The system text holds no date, no time
                      stamp and no folder.
  D34 xAI cache key   xAI's key route sends prompt_cache_key equal to the conversation's id on every turn, and another
                      value in another pane's conversation.
  D35 tool order      The four tool definitions are in the same order, propose_command, read_screen, read_block,
                      get_cwd, in every request of a conversation, also after a tool turn.
  D36 prompt edit     A prompt edited between two questions changes the next system text only: tools and the earlier
                      messages are byte for byte as before.
  D37 detected        After Test: Anthropic's max_input_tokens 200000 gives (200000, detected); a null size and a missing
                      size give (256000, default); xAI's context_length 131072 gives (131072, detected); a local model
                      with no size gives (32768, default).
  D38 user wins       A context_window of 150000 on the entry gives (150000, user) with detected 200000; without the
                      key, (200000, detected) again.
  D40 sends nothing   ai_models_set and ai_window send nothing to the provider; Test asks once (GET .../models); the
                      detected size is kept in ai/windows.json and answers after a restart with no new request.
  D41 retry-after     A 429 with retry-after 2 is tried again after 2 s (2.0 to 2.7); with an HTTP date four seconds
                      ahead, after 3 to 5.3 s; with none, after 1, 2, 4 and 8 s (each within -25 percent and +25
                      percent, plus 0.5 s); the fifth failure stops with a notice after exactly 5 requests.
  D42 long wait       retry-after 90 is not waited: one request, the turn failed within 5 s, retry true, the text says
                      90 seconds.
  D43 no retry        A spend-limit 429 (no retry-after, body holding enforced_spend_limit_reached) and a 401 are each
                      sent once; the turn fails with a text.
  D44 wait and cancel While waiting, the turn is waiting with a wait line that counts down; ai_cancel ends it as
                      cancelled and no second request is made.
  D45 counters        The answer's usage and the conversation's cache hold what the provider reported (input 1000, read
                      900: share 90).
"""

import email.utils
import itertools
import os
import re
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import conduct_kit as ck

Fail = ck.Fail
FAULTS = {
    "cache-control-missing": ["D32"],
    "cache-control-too-many": ["D32"],
    "earlier-turn-trimmed": ["D33"],
    "timestamp-in-prefix": ["D33"],
    "cwd-in-system": ["D33"],
    "tools-reordered": ["D35"],
    "edit-rewrites-history": ["D36"],
    "cache-key-per-turn": ["D34"],
    "window-null-as-zero": ["D37"],
    "window-local-256k": ["D37"],
    "user-window-ignored": ["D38"],
    "reset-keeps-user": ["D38"],
    "detect-on-set": ["D40"],
    "windows-not-kept": ["D40"],
    "retry-after-ignored": ["D41"],
    "retry-no-backoff": ["D41"],
    "retry-unbounded": ["D41"],
    "long-wait-waited": ["D42"],
    "spend-limit-retried": ["D43"],
    "unauthorized-retried": ["D43"],
    "cancel-during-wait-ignored": ["D44"],
    "cache-counters-ignored": ["D45"],
}
G = ck.gate("cache", FAULTS)
ANTHROPIC_ONE = lambda base: [ck.entry("anthropic", ck.MODEL, base)]


def configure(owner, fake, models=None, **settings):
    reply = ck.models_set(owner, models or ANTHROPIC_ONE(fake.base), **ck.quiet_settings(ai_retry_max=4, **settings))
    if not reply.get("ok"):
        raise Fail(f"ai_models_set: {reply.get('error')}")


def asked(owner, tab, fake, text, model=ck.MID, steps=None, seconds=30):
    """One question: the script (default one short answer), returns (answer turn, the request it made)."""
    before = len(fake.posts())
    fake.script(steps or [ck.text_step("Use du -sh.")])
    answer = ck.ask(owner, tab, text, model=model, seconds=seconds)
    posts = fake.posts()
    return answer, (posts[before] if len(posts) > before else None)


# ---------------------------------------------------------------- D32


@G.check("D32", "cache-fields")
def d32(g, app, fault, keep):
    wrong = []
    with ck.stage(app, fault, keep) as (_server, owner, fake):
        configure(owner, fake)
        tab = ck.pane(owner)
        _, request = asked(owner, tab, fake, "how big is my home folder")
        if request is None:
            raise Fail("no request reached the provider")
        body = request["body"]
        if body.get("cache_control") != {"type": "ephemeral"}:
            wrong.append(f"top-level cache_control is {body.get('cache_control')!r}")
        system = body.get("system")
        if not isinstance(system, list) or not system:
            wrong.append(f"system is {type(system).__name__}, not a list of blocks")
        elif system[-1].get("cache_control") != {"type": "ephemeral"}:
            wrong.append("the last system block has no cache_control")
        count = ck.cache_control_count(body)
        if not 2 <= count <= 4:
            wrong.append(f"{count} cache_control members (want 2 to 4)")
    g.say("D32", not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- D33


@G.check("D33", "byte-stable-prefix")
def d33(g, app, fault, keep):
    wrong = []
    with ck.stage(app, fault, keep) as (server, owner, fake):
        ck.models_set(owner, ANTHROPIC_ONE(fake.base), ai_context_lines=5, ai_send_shell_folder=True, ai_retry_max=4)
        tab = ck.pane(owner)
        for number in range(1, 7):
            if number == 4:
                ck.type_in(owner, tab, "cd /usr/share\n")
                time.sleep(0.8)
            asked(owner, tab, fake, f"question number {number} about the disk")
        posts = fake.posts()
        if len(posts) != 6:
            raise Fail(f"{len(posts)} requests for 6 questions")
        wrong += ck.prefix_wrong(posts)
        spans = ck.request_parts(posts[-1])
        if re.search(r"\b(19|20)\d\d-\d\d-\d\d\b|\b1[5-9]\d{8}\b|\b\d\d:\d\d:\d\d\b", spans["system"] or ""):
            wrong.append("the system text holds a date or a time")
        for folder in ("/usr/share", str(server.home)):
            if folder in (spans["system"] or ""):
                wrong.append(f"the system text names the folder {folder}")
        user = ck.message_text(posts[-1]["body"]["messages"][-1])
        if "/usr/share" not in user:
            wrong.append("the question's own turn does not carry the folder (the control)")
    g.say("D33", not wrong, "; ".join(wrong[:4]))


# ---------------------------------------------------------------- D34


@G.check("D34", "xai-cache-key")
def d34(g, app, fault, keep):
    wrong = []
    with ck.stage(app, fault, keep) as (_server, owner, fake):
        model = ck.entry("xai", "grok-4", fake.base)
        configure(owner, fake, [model])
        keys, ids = [], []
        for _ in range(2):
            tab = ck.pane(owner)
            mine = []
            for number in range(1, 4):
                before = len(fake.posts())
                asked(owner, tab, fake, f"question {number}", model=ck.GROK)
                posts = fake.posts()
                if len(posts) <= before:
                    raise Fail("no request reached the provider")
                body = posts[before]["body"]
                mine.append(body.get("prompt_cache_key") or posts[before]["headers"].get("x-grok-conv-id"))
            keys.append(mine)
            ids.append(ck.conversation(owner, tab).get("id"))
        for number, (mine, cid) in enumerate(zip(keys, ids), 1):
            if len(set(mine)) != 1 or not mine[0]:
                wrong.append(f"conversation {number}: keys {mine}")
            elif mine[0] != cid:
                wrong.append(f"conversation {number}: key {mine[0]!r} is not the conversation id {cid!r}")
        if keys[0][0] == keys[1][0]:
            wrong.append("two conversations share one cache key")
    g.say("D34", not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- D35


@G.check("D35", "tool-order")
def d35(g, app, fault, keep):
    wrong = []
    with ck.stage(app, fault, keep) as (_server, owner, fake):
        configure(owner, fake)
        tab = ck.pane(owner)
        asked(owner, tab, fake, "where am I", steps=[ck.tool_step("get_cwd"), ck.text_step("In your home folder.")])
        asked(owner, tab, fake, "and now")
        asked(owner, tab, fake, "once more")
        posts = fake.posts()
        if len(posts) < 4:
            raise Fail(f"{len(posts)} requests, want 4 (two for the tool turn, then two)")
        for index, request in enumerate(posts, 1):
            names = [t.get("name") for t in request["body"].get("tools") or []]
            if names != ck.TOOLS:
                wrong.append(f"request {index} lists {names}")
    g.say("D35", not wrong, "; ".join(wrong[:3]))


# ---------------------------------------------------------------- D36


@G.check("D36", "prompt-edit")
def d36(g, app, fault, keep):
    wrong = []
    with ck.stage(app, fault, keep) as (_server, owner, fake):
        configure(owner, fake, ai_system_prompt="ALPHA-RULE: answer in German.", ai_system_prompt_mode="add")
        tab = ck.pane(owner)
        asked(owner, tab, fake, "first question")
        configure(owner, fake, ai_system_prompt="BETA-RULE: answer in French.", ai_system_prompt_mode="add")
        asked(owner, tab, fake, "second question")
        one, two = fake.posts()[:2]
        s1, s2 = ck.system_text(one["body"]), ck.system_text(two["body"])
        if "ALPHA-RULE" not in s1 or "BETA-RULE" in s1:
            wrong.append("the first system text is not the first prompt")
        if "BETA-RULE" not in s2 or "ALPHA-RULE" in s2:
            wrong.append("the second system text is not the edited prompt")
        a, b = ck.request_parts(one), ck.request_parts(two)
        if a["tools"] != b["tools"]:
            wrong.append("tools changed with the prompt")
        if b["messages"][: len(a["messages"])] != a["messages"]:
            wrong.append("an earlier message changed with the prompt")
    g.say("D36", not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- D37, D38, D40


MODEL_LIST = [
    {"id": "mid-x", "type": "model", "max_input_tokens": 200000, "max_tokens": 64000},
    {"id": "small-x", "type": "model", "max_input_tokens": None, "max_tokens": 64000},
    {"id": "big-x", "type": "model"},
    {"id": "grok-4", "context_length": 131072},
    {"id": "qwen3-coder-30b-a3b"},
]


def all_models(base):
    return [
        ck.entry("anthropic", "mid-x", base),
        ck.entry("anthropic", "small-x", base),
        ck.entry("anthropic", "big-x", base),
        ck.entry("xai", "grok-4", base),
        ck.entry("local", "qwen3-coder-30b-a3b", base),
    ]


def window(owner, name):
    reply = owner.ask(4, "ai_window", model=name)
    if not reply.get("ok"):
        raise Fail(f"ai_window {name}: {reply.get('error')}")
    r = reply["result"]
    return (r.get("tokens"), r.get("source"), r.get("detected"))


@G.check("D37", "detected-windows")
def d37(g, app, fault, keep):
    wrong = []
    with ck.stage(app, fault, keep) as (_server, owner, fake):
        fake.models(MODEL_LIST)
        configure(owner, fake, all_models(fake.base))
        for name in (ck.MID, ck.SMALL, ck.BIG, ck.GROK, ck.LOCAL_MODEL):
            reply = owner.ask(4, "ai_test", model=name)
            if not reply.get("ok"):
                wrong.append(f"ai_test {name}: {reply.get('error')}")
        want = {
            ck.MID: (200000, "detected", 200000),
            ck.SMALL: (256000, "default", None),
            ck.BIG: (256000, "default", None),
            ck.GROK: (131072, "detected", 131072),
            ck.LOCAL_MODEL: (32768, "default", None),
        }
        for name, expected in want.items():
            got = window(owner, name)
            if got != expected:
                wrong.append(f"{name}: {got}, want {expected}")
    g.say("D37", not wrong, "; ".join(wrong))


@G.check("D38", "user-window-wins")
def d38(g, app, fault, keep):
    wrong = []
    with ck.stage(app, fault, keep) as (_server, owner, fake):
        fake.models(MODEL_LIST)
        model = ck.entry("anthropic", "mid-x", fake.base, context_window=150000)
        configure(owner, fake, [model])
        owner.ask(4, "ai_test", model=ck.MID)
        got = window(owner, ck.MID)
        if got != (150000, "user", 200000):
            wrong.append(f"with the user's value: {got}, want (150000, 'user', 200000)")
        configure(owner, fake, [ck.entry("anthropic", "mid-x", fake.base)])
        got = window(owner, ck.MID)
        if got != (200000, "detected", 200000):
            wrong.append(f"after the reset: {got}, want (200000, 'detected', 200000)")
    g.say("D38", not wrong, "; ".join(wrong))


@G.check("D40", "sends-nothing-until-test")
def d40(g, app, fault, keep):
    wrong = []
    with ck.stage(app, fault, keep) as (server, owner, fake):
        fake.models(MODEL_LIST)
        models = all_models(fake.base)
        configure(owner, fake, models)
        for name in (ck.MID, ck.SMALL, ck.GROK, ck.LOCAL_MODEL):
            window(owner, name)
        time.sleep(1.5)
        if fake.requests():
            wrong.append(f"{len(fake.requests())} request(s) before any Test: {[r['path'] for r in fake.requests()]}")
        owner.ask(4, "ai_test", model=ck.MID)
        gets = [r for r in fake.gets() if r["path"].rstrip("/").endswith("/models")]
        if len(gets) != 1:
            wrong.append(f"Test sent {len(gets)} model list requests, want 1")
        kept = server.state_ai / "windows.json"
        if not kept.is_file():
            wrong.append("the detected window is not kept in ai/windows.json")
        server.restart()
        owner = server.owner()
        configure(owner, fake, models)
        before = len(fake.requests())
        got = window(owner, ck.MID)
        time.sleep(1)
        if got != (200000, "detected", 200000):
            wrong.append(f"after a restart: {got}, want (200000, 'detected', 200000)")
        if len(fake.requests()) != before:
            wrong.append("a restart asked the provider again")
    g.say("D40", not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- D41 to D44


def gaps(requests):
    return [round(b["t"] - a["t"], 2) for a, b in itertools.pairwise(requests)]


@G.check("D41", "retry-after-and-backoff")
def d41(g, app, fault, keep):
    wrong = []
    with ck.stage(app, fault, keep) as (_server, owner, fake):
        configure(owner, fake)
        # a) retry-after in seconds
        tab = ck.pane(owner)
        answer, _ = asked(owner, tab, fake, "one", steps=[ck.throttle(2), ck.text_step("ok.")])
        g1 = gaps(fake.posts())
        if len(g1) != 1 or not 2.0 <= g1[0] <= 2.7 or answer.get("state") != "done":
            wrong.append(f"retry-after 2: gaps {g1}, state {answer and answer.get('state')}")
        # b) retry-after as an HTTP date four seconds ahead
        fake.reset()
        mark = len(fake.posts())
        date = email.utils.formatdate(time.time() + 4, usegmt=True)
        fake.script([ck.throttle(date), ck.text_step("ok.")])
        ck.ask(owner, tab, "two")
        g2 = gaps(fake.posts()[mark:])
        if len(g2) != 1 or not 2.9 <= g2[0] <= 5.3:
            wrong.append(f"retry-after as a date: gaps {g2}")
        # c) no retry-after: 1, 2, 4 and 8 seconds
        mark = len(fake.posts())
        fake.script([ck.throttle(), ck.throttle(), ck.throttle(), ck.throttle(), ck.text_step("ok.")])
        answer = ck.ask(owner, tab, "three", seconds=60)
        g3 = gaps(fake.posts()[mark:])
        if len(g3) != 4 or answer.get("state") != "done":
            wrong.append(f"backoff: gaps {g3}, state {answer.get('state')}")
        else:
            for got, base in zip(g3, (1, 2, 4, 8)):
                if not base * 0.75 - 0.1 <= got <= base * 1.25 + 0.5:
                    wrong.append(f"backoff gap {got} s, want about {base} s")
        # d) the fifth failure stops
        mark = len(fake.posts())
        fake.script([ck.throttle()] * 6)
        answer = ck.ask(owner, tab, "four", seconds=60)
        count = len(fake.posts()) - mark
        if (
            count != 5
            or answer.get("state") != "failed"
            or not re.search(r"rate|429|too many", answer.get("error") or "", re.IGNORECASE)
        ):
            wrong.append(f"five failures: {count} requests, state {answer.get('state')}, error {answer.get('error')!r}")
    g.say("D41", not wrong, "; ".join(wrong))


@G.check("D42", "long-wait-offered")
def d42(g, app, fault, keep):
    wrong = []
    with ck.stage(app, fault, keep) as (_server, owner, fake):
        configure(owner, fake)
        tab = ck.pane(owner)
        fake.script([ck.throttle(90), ck.text_step("ok.")])
        answer = ck.ask(owner, tab, "one", seconds=8)
        time.sleep(1)
        if len(fake.posts()) != 1:
            wrong.append(f"{len(fake.posts())} requests, want 1")
        if answer.get("state") != "failed" or answer.get("retry") is not True:
            wrong.append(f"state {answer.get('state')}, retry {answer.get('retry')!r}")
        if "90 seconds" not in (answer.get("error") or ""):
            wrong.append(f"the text {answer.get('error')!r} does not say 90 seconds")
    g.say("D42", not wrong, "; ".join(wrong))


@G.check("D43", "no-retry-for-spend-limit-and-401")
def d43(g, app, fault, keep):
    wrong = []
    spend = {
        "type": "error",
        "error": {
            "type": "rate_limit_error",
            "code": "enforced_spend_limit_reached",
            "message": "enforced_spend_limit_reached: the spend limit of this account is reached",
        },
    }
    refused = {"type": "error", "error": {"type": "authentication_error", "message": "invalid x-api-key"}}
    with ck.stage(app, fault, keep) as (_server, owner, fake):
        configure(owner, fake)
        tab = ck.pane(owner)
        for label, step in (("spend limit", ck.throttle(None, 429, spend)), ("401", {"status": 401, "body": refused})):
            mark = len(fake.posts())
            fake.script([step, ck.text_step("ok.")])
            answer = ck.ask(owner, tab, f"try {label}", seconds=20)
            time.sleep(1.5)
            count = len(fake.posts()) - mark
            if count != 1:
                wrong.append(f"{label}: {count} requests, want 1")
            if answer.get("state") != "failed" or not answer.get("error"):
                wrong.append(f"{label}: state {answer.get('state')}, error {answer.get('error')!r}")
    g.say("D43", not wrong, "; ".join(wrong))


@G.check("D44", "wait-line-and-cancel")
def d44(g, app, fault, keep):
    wrong = []
    with ck.stage(app, fault, keep) as (_server, owner, fake):
        configure(owner, fake)
        tab = ck.pane(owner)
        fake.script([ck.throttle(20), ck.text_step("ok.")])
        owner.call(4, "ai_ask", tab_id=tab, feature="ask", text="wait for me", attach=None, branch="main", model=ck.MID)

        def waiting():
            found = ck.turns(owner, tab, "assistant")
            return found[-1] if found and found[-1].get("state") == "waiting" else None

        first = ck.kit.wait_for(waiting, 8)
        if not first:
            raise Fail("the turn never became waiting")
        a = (first.get("wait") or {}).get("seconds_left")
        time.sleep(2.5)
        second = waiting() or {}
        b = (second.get("wait") or {}).get("seconds_left")
        if not (isinstance(a, int | float) and isinstance(b, int | float) and b < a):
            wrong.append(f"the wait line does not count down: {a} then {b}")
        if not re.search(r"Rate limited, trying again in \d+ seconds?", (second.get("wait") or {}).get("text") or ""):
            wrong.append(f"the wait text is {(second.get('wait') or {}).get('text')!r}")
        owner.call(4, "ai_cancel", tab_id=tab)
        ended = ck.kit.wait_for(
            lambda: (ck.turns(owner, tab, "assistant")[-1:] or [{}])[0].get("state") == "cancelled", 3
        )
        if not ended:
            wrong.append("Cancel did not end the wait as cancelled")
        time.sleep(4)
        if len(fake.posts()) != 1:
            wrong.append(f"{len(fake.posts())} requests after Cancel, want 1")
    g.say("D44", not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- D45


@G.check("D45", "cache-counters")
def d45(g, app, fault, keep):
    wrong = []
    with ck.stage(app, fault, keep) as (_server, owner, fake):
        configure(owner, fake)
        tab = ck.pane(owner)
        # Anthropic's input_tokens leaves out the cached parts: the whole input is input + read + creation
        step = {
            "status": 200,
            "text": "ok.",
            "usage": {
                "input_tokens": 100,
                "output_tokens": 20,
                "cache_read_input_tokens": 800,
                "cache_creation_input_tokens": 100,
            },
        }
        answer, _ = asked(owner, tab, fake, "first", steps=[step])
        usage = answer.get("usage") or {}
        if (usage.get("input"), usage.get("output"), usage.get("cache_read")) != (1000, 20, 800):
            wrong.append(f"the answer's usage is {usage}, want input 1000, output 20, cache_read 800")
        cache = ck.conversation(owner, tab).get("cache") or {}
        if (cache.get("input"), cache.get("read"), cache.get("share")) != (1000, 800, 80):
            wrong.append(f"the conversation's cache is {cache}, want input 1000, read 800, share 80")
    g.say("D45", not wrong, "; ".join(wrong))


if __name__ == "__main__":
    sys.exit(G.main(sys.argv[1:]))
