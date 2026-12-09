#!/usr/bin/python3
"""Gate G, saved conversations of Boltty's own AI (plan section 11, checks 67 to 73).

Usage: gate_conduct_store.py [--app PATH] [--fault NAME] [--only G67|...] [--keep]

A private `boltty-server` next to --app, panes restored after a kill of the server (the way gate_restore.py restarts one),
a private keyring and the stand-in provider. Files the build must read are made from a real saved conversation of the same
run (conduct_kit.plant), so their shape is the build's own. The folder and file facts are the contract in
designs/gates-signin-conduct.md 1.8; the expected values were worked out from plan section 7 before any build.

  G67 resume          Three questions (the third with a tool call), the server killed and started again on the same
                      folders: the restored pane's conversation has the same id and the same three questions; the
                      fourth question's request begins with the last request before the kill, tools, system and
                      messages, byte for byte.
  G68 torn writes     A `.tmp` beside a good file and a `.tmp` of a conversation of no pane: both removed within 5 s and
                      the good file used (its turns come back, its bytes unchanged). A second pane's file cut in the
                      middle: that pane starts a new conversation (no turns) with the notice (in Recent activity, once) "This pane's saved AI
                      conversation could not be read. A new conversation starts here.", the cut file stays byte for byte
                      and the new conversation is written to another file.
  G69 masked on disk  The planted output secret in a question, in a read_screen result and in a summary: no 8 characters
                      in a row of it, and no provider key (the Anthropic key and the xAI key in the keyring), in any file
                      under the state folder; each of the three places holds a run of 8 or more "*" (the control).
                      A secret learned later (a key of a second endpoint stored in the keyring, then ai_models_set): the
                      turn already on disk still holds it byte for byte, the turn written after has it masked.
  G70 modes           With a folder that exists as 0755 and a server umask of 0: the folder is 0700 and every conversation
                      file 0600 when the run ends; every `.tmp` seen while a write is held open (BOLTTY_GATE_AI_STORE_PAUSE_MS)
                      is 0600, and at least one was seen.
  G71 limits          Total limit 8 MiB with four 3 MiB files of 4, 3, 2 and 1 days old and the file in use made the oldest
                      of all: the two oldest of the planted files go, the other two and the file in use stay. Age limit of
                      1 day: a file 2 days old and one 40 days old go, one 12 hours old stays, and the file in use (40
                      days old by its modification time) stays. At server start a file 40 days old goes under the default
                      30 days and a fresh one stays. A limit lowered in config.xml (64 to 8 MiB) applies to the next write with no restart. A conversation file of 4 MiB: the next question sends a summary
                      request first and the record's trigger is "size".
  G72 closing         Closing a pane deletes its file within 5 s and not another pane's. A file with "format":2 is left alone
                      (bytes unchanged) with the notice "This pane's saved AI conversation was written by a newer Boltty
                      and is left as it is. A new conversation starts here." and the pane starts a new conversation. A
                      pane restored without its folder starts a new conversation and keeps its old file, and a fresh
                      file of no pane stays, for at least 4 s.
  G73 features off    With AI features off, a folder holding a good file, a file 40 days old, a `.tmp` and a cut file: no
                      open, read, create, delete or change of anything in the folder in 5 s (watched with inotifywait from
                      before the server starts), the files unchanged, and a question is refused.
"""

import json
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import conduct_kit as ck

Fail = ck.Fail
FAULTS = {
    "ai-store-not-loaded": ["G67"],
    "restore-id-dropped": ["G67"],
    "ai-store-remasked": ["G69"],
    "ai-store-tmp-kept": ["G68"],
    "ai-store-cut-silent": ["G68"],
    "ai-store-in-place": ["G68"],
    "ai-store-unmasked": ["G69"],
    "ai-store-world-readable": ["G70"],
    "ai-store-newest-first": ["G71"],
    "conversation-limits-at-start": ["G71"],
    "ai-store-kept-on-close": ["G72"],
    "ai-store-format-ignored": ["G72"],
    "ai-store-when-off": ["G73"],
}
G = ck.gate("store", FAULTS)
SETTINGS = {"restore_save_seconds": 5}
MIB = 1 << 20
DAY = 86400
CUT_NOTICE = "This pane's saved AI conversation could not be read. A new conversation starts here."
NEWER_NOTICE = "This pane's saved AI conversation was written by a newer Boltty and is left as it is. A new conversation starts here."


def configure(owner, fake, **settings):
    reply = ck.models_set(owner, [ck.entry("anthropic", ck.MODEL, fake.base)], **ck.quiet_settings(**settings))
    if not reply.get("ok"):
        raise Fail(f"ai_models_set: {reply.get('error')}")


def question(owner, tab, fake, text, steps=None):
    fake.script(steps or [ck.text_step("Use du -sh.")])
    return ck.ask(owner, tab, text, model=ck.MID)


def file_of(server, owner, tab):
    return server.state_ai / f"conversation-{ck.conversation(owner, tab)['id']}.json"


def restart(server, fake):
    """The kill and start of the reboot: same folders and socket; returns the new owner connection."""
    server.restart(kill=True)
    owner = server.owner()
    configure(owner, fake)
    return owner


def sha_of(path):
    return ck.sha(Path(path).read_bytes().decode("latin-1"))


def gone_within(path, seconds):
    return ck.kit.wait_for(lambda: not Path(path).exists(), seconds)


# ---------------------------------------------------------------- G67


@G.check("G67", "resume-after-restart")
def g67(g, app, fault, keep):
    wrong = []
    questions = ["first question about disks", "second question about files", "third question about the folder"]
    with ck.stage(app, fault, keep, settings=SETTINGS) as (server, owner, fake):
        configure(owner, fake)
        tab = ck.pane(owner)
        question(owner, tab, fake, questions[0])
        question(owner, tab, fake, questions[1])
        question(owner, tab, fake, questions[2], [ck.tool_step("get_cwd"), ck.text_step("In your home folder.")])
        before = ck.conversation(owner, tab)
        ck.wait_saved(server, 1)
        previous = fake.posts()[-1]
        owner = restart(server, fake)
        tabs = ck.tabs_in_order(owner)
        if len(tabs) != 1:
            raise Fail(f"{len(tabs)} tabs after the restart, want 1")
        tab = tabs[0]
        after = ck.conversation(owner, tab)
        if after.get("id") != before.get("id"):
            wrong.append(f"the conversation id is {after.get('id')!r}, was {before.get('id')!r}")
        texts = [t.get("text") for t in ck.turns(owner, tab, "user")]
        if texts != questions:
            wrong.append(f"the restored questions are {texts!r}")
        mark = len(fake.posts())
        question(owner, tab, fake, "fourth question after the restart")
        made = fake.posts()[mark:]
        if len(made) != 1:
            wrong.append(f"{len(made)} requests for the fourth question")
        else:
            wrong += [f"after the restart: {w}" for w in ck.prefix_wrong([previous, made[0]])]
    g.say("G67", not wrong, "; ".join(wrong[:4]))


# ---------------------------------------------------------------- G68


def torn_midwrite(app, fault, keep, wrong):
    """The server killed while a write is held with its .tmp in place: the last good file is untouched and used."""
    with ck.stage(app, fault, keep, settings=SETTINGS, extra_env={"BOLTTY_GATE_AI_STORE_PAUSE_MS": "3000"}) as (
        server,
        owner,
        fake,
    ):
        configure(owner, fake)
        tab = ck.pane(owner)
        question(owner, tab, fake, "the first question, written whole")
        ck.wait_saved(server, 1, seconds=40)
        path = file_of(server, owner, tab)
        before = sha_of(path)
        fake.script([ck.text_step("Use du -sh.")])
        owner.call(
            4, "ai_ask", tab_id=tab, feature="ask", text="the second question", attach=None, branch="main", model=ck.MID
        )
        held = ck.kit.wait_for(lambda: list(server.state_ai.glob("*.tmp")), 12)
        server.stop(kill=True)
        if not held:
            wrong.append("mid-write: no .tmp file existed while a write was held")
        if sha_of(path) != before:
            wrong.append("mid-write: the good file changed before the write was finished")
        server.start()
        owner = server.owner()
        configure(owner, fake)
        if not gone_within(next(iter(held), server.state_ai / "none"), 5):
            wrong.append("mid-write: the .tmp left by the kill is still there 5 s after the start")
        mark = len(fake.posts())
        question(owner, ck.tabs_in_order(owner)[0], fake, "the third question")
        sent = fake.posts()[mark]["body"]["messages"]
        if len(sent) != 3 or "the first question, written whole" not in ck.message_text(sent[0]):
            wrong.append(f"mid-write: the good file was not used after the kill ({len(sent)} messages)")


@G.check("G68", "torn-writes")
def g68(g, app, fault, keep):
    wrong = []
    with ck.stage(app, fault, keep, settings=SETTINGS) as (server, owner, fake):
        configure(owner, fake)
        t1, t2 = ck.pane(owner), ck.pane(owner)
        question(owner, t1, fake, "question of the good pane")
        question(owner, t2, fake, "question of the pane whose file is cut")
        ck.wait_saved(server, 2)
        good, cut = file_of(server, owner, t1), file_of(server, owner, t2)
        server.stop(kill=True)
        folder = server.state_ai
        good_sha = sha_of(good)
        stray_beside = folder / (good.name + ".tmp")
        stray_beside.write_text('{"format":1,"id":"x","pane":"y","turns":[{"id":"t1","role":"us', encoding="utf-8")
        stray_alone = folder / f"conversation-{ck.hex32('stray')}.json.tmp"
        stray_alone.write_text('{"format":1,', encoding="utf-8")
        data = cut.read_bytes()
        cut.write_bytes(data[: len(data) // 2])
        cut_sha = sha_of(cut)
        server.start()
        owner = server.owner()
        configure(owner, fake)
        if not gone_within(stray_beside, 5) or not gone_within(stray_alone, 5):
            wrong.append("a leftover .tmp is still there 5 s after the start")
        tabs = ck.tabs_in_order(owner)
        if len(tabs) != 2:
            raise Fail(f"{len(tabs)} tabs after the restart, want 2")
        a, b = tabs
        if sha_of(good) != good_sha:
            wrong.append("the good file changed before any question")
        # Panes load their conversation at their first question, as a person's first question after a restart does.
        mark = len(fake.posts())
        question(owner, a, fake, "a second question in the good pane")
        sent = fake.posts()[mark]["body"]["messages"]
        if len(sent) != 3 or "question of the good pane" not in ck.message_text(sent[0]):
            wrong.append(f"the good file was not used: the request holds {len(sent)} messages")
        if len([t for t in ck.read_saved(good).get("turns", []) if t.get("role") == "user"]) != 2:
            wrong.append("the good file was not extended by the new question")
        mark = len(fake.posts())
        question(owner, b, fake, "a new question in the pane with the cut file")
        sent = fake.posts()[mark]["body"]["messages"]
        if len(sent) != 1:
            wrong.append(f"the cut file's pane did not start a new conversation: {len(sent)} messages")
        if ck.notices(owner).count(CUT_NOTICE) != 1:
            wrong.append(f"the notice for the cut file is shown {ck.notices(owner).count(CUT_NOTICE)} times, want 1")
        if not cut.exists() or sha_of(cut) != cut_sha:
            wrong.append("the cut file did not stay as it was")
        if len(ck.saved_files(server)) != 3:
            wrong.append(f"{len(ck.saved_files(server))} conversation files, want 3 (good, cut, the new one)")
    torn_midwrite(app, fault, keep, wrong)
    g.say("G68", not wrong, "; ".join(wrong[:4]))


# ---------------------------------------------------------------- G69


@G.check("G69", "masked-on-disk")
def g69(g, app, fault, keep):
    wrong = []
    with ck.stage(app, fault, keep, settings=SETTINGS) as (server, owner, fake):
        configure(owner, fake, ai_context_lines=20)
        tab = ck.pane(owner)
        ck.type_in(owner, tab, 'printf "value: %s\\n" "$FIXTURE_API_KEY"\n')
        time.sleep(1.0)
        question(owner, tab, fake, f"is {ck.SECRET} a valid key", [ck.tool_step("read_screen"), ck.text_step("Seen.")])
        question(owner, tab, fake, "and now the summary", [ck.text_step(f"It printed {ck.SECRET} as the value.")])
        fake.script([ck.text_step(f"## Goal\nThe value {ck.SECRET} was shown.\n" + ck.SUMMARY_TEXT)])
        owner.call(4, "ai_compact", tab_id=tab)
        ck.wait_saved(server, 1)
        time.sleep(1.5)
        ck.wait_saved(server, 1)
        text = ck.tree_text(server.state_ai)
        if ck.leaks(text):
            wrong.append("a planted secret is on disk in the saved folder")
        for name, key in (("Anthropic key", ck.API_KEY), ("xAI key", ck.XAI_KEY)):
            if key in ck.tree_text(server.work / "state"):
                wrong.append(f"the {name} is in the state folder")
        data = ck.read_saved(file_of(server, owner, tab))
        stars = "*" * 8
        user = json.dumps([t for t in data.get("turns", []) if t.get("role") == "user"][:1])
        results = json.dumps(
            [
                b
                for t in data.get("turns", [])
                for b in (t.get("content") or [])
                if isinstance(b, dict) and b.get("type") == "tool_result"
            ]
        )
        summary = json.dumps([c.get("summary") for c in data.get("compactions", [])])
        for label, part in (("the question", user), ("the read_screen result", results), ("the summary", summary)):
            if stars not in part:
                wrong.append(f"{label} holds no run of 8 or more *")
        # a secret learned later: turns already on disk keep it byte for byte, new turns have it masked
        learned = "violet-harbor-river-stone"
        other = fake.base + "/second"
        tab2 = ck.pane(owner)
        question(owner, tab2, fake, f"first mention of {learned}")
        ck.wait_saved(server, 2)
        path = file_of(server, owner, tab2)
        if not ck.kit.wait_for(lambda: learned in path.read_text(encoding="utf-8"), 10):
            raise Fail("the first mention is not on disk 10 s after its answer")
        time.sleep(0.5)
        first_before = next(t for t in ck.read_saved(path).get("turns", []) if t.get("role") == "user")
        first_mtime = path.stat().st_mtime
        server.keyring.store(learned, url=ck.ak.item_url("anthropic", other), username="anthropic")
        reply = ck.models_set(
            owner,
            [ck.entry("anthropic", ck.MODEL, fake.base), ck.entry("anthropic", "small-x", other)],
            **ck.quiet_settings(),
        )
        if not reply.get("ok"):
            raise Fail(f"ai_models_set with the second key: {reply.get('error')}")
        question(owner, tab2, fake, f"second mention of {learned}")
        ck.kit.wait_for(
            lambda: len([t for t in ck.read_saved(path).get("turns", []) if t.get("role") == "user"]) == 2, 10
        )
        time.sleep(1.0)
        ck.wait_saved(server, 2)
        mine = [t for t in ck.read_saved(path).get("turns", []) if t.get("role") == "user"]
        if len(mine) != 2:
            raise Fail(f"{len(mine)} user turns on disk, want 2")
        if learned not in json.dumps(mine[0]):
            wrong.append(
                "a turn already on disk was masked again when a secret was learned: before "
                f"{json.dumps(first_before)[:160]} (file mtime {first_mtime:.2f}), after {json.dumps(mine[0])[:160]} "
                f"(file mtime {path.stat().st_mtime:.2f})"
            )
        if learned in json.dumps(mine[1]) or stars not in json.dumps(mine[1]):
            wrong.append("a turn written after the secret was learned is not masked")
    g.say("G69", not wrong, "; ".join(wrong[:4]))


# ---------------------------------------------------------------- G70


@G.check("G70", "modes")
def g70(g, app, fault, keep):
    wrong = []

    def prepare(server):
        server.state_ai.mkdir(parents=True, mode=0o755)
        server.state_ai.chmod(0o755)

    with ck.stage(
        app,
        fault,
        keep,
        settings=SETTINGS,
        umask=0,
        prepare=prepare,
        extra_env={"BOLTTY_GATE_AI_STORE_PAUSE_MS": "1500"},
    ) as (server, owner, fake):
        configure(owner, fake)
        tab = ck.pane(owner)
        fake.script([ck.text_step("Use du -sh.")])
        owner.call(4, "ai_ask", tab_id=tab, feature="ask", text="a question", attach=None, branch="main", model=ck.MID)
        seen = set()
        deadline = time.monotonic() + 25
        while time.monotonic() < deadline:
            for path in server.state_ai.glob("*.tmp"):
                try:
                    seen.add(path.stat().st_mode & 0o777)
                except OSError:
                    pass
            last = ck.turns(owner, tab, "assistant")
            if last and last[-1].get("state") in ck.FINAL and not list(server.state_ai.glob("*.tmp")) and seen:
                break
            time.sleep(0.02)
        if not seen:
            wrong.append("no .tmp file was seen while a write was held")
        elif seen != {0o600}:
            wrong.append(f".tmp modes seen: {sorted(oct(m) for m in seen)}")
        ck.wait_saved(server, 1)
        folder_mode = server.state_ai.stat().st_mode & 0o777
        if folder_mode != 0o700:
            wrong.append(f"the folder is {oct(folder_mode)}, want 0o700")
        for path in ck.saved_files(server):
            mode = path.stat().st_mode & 0o777
            if mode != 0o600:
                wrong.append(f"{path.name} is {oct(mode)}, want 0o600")
    g.say("G70", not wrong, "; ".join(wrong[:4]))


# ---------------------------------------------------------------- G71


def two_panes_and_base(owner, fake):
    a, b = ck.pane(owner), ck.pane(owner)
    question(owner, a, fake, "the conversation in use")
    return a, b


def limit_total(app, fault, keep, wrong):
    with ck.stage(app, fault, keep, settings={**SETTINGS, "ai_conversation_mib": 8, "ai_conversation_days": 365}) as (
        server,
        owner,
        fake,
    ):
        configure(owner, fake)
        a, b = two_panes_and_base(owner, fake)
        ck.wait_saved(server, 1)
        use = file_of(server, owner, a)
        base = ck.read_saved(use)
        planted = [
            ck.plant(server, base, ck.hex32(f"total-{n}"), ck.hex32(f"total-pane-{n}"), pad=3 * MIB, age=days * DAY)
            for n, days in enumerate((4, 3, 2, 1))
        ]
        old = time.time() - 10 * DAY
        os.utime(use, (old, old))
        question(owner, b, fake, "this write enforces the limit")
        removed = ck.kit.wait_for(lambda: not planted[0].exists() and not planted[1].exists(), 10)
        time.sleep(1.0)
        if not removed:
            wrong.append("total limit: the two oldest planted files are still there")
        if not (planted[2].exists() and planted[3].exists()):
            wrong.append(
                f"total limit: the newer planted files are {[p.exists() for p in planted[2:]]}, want both there"
            )
        if not use.exists():
            wrong.append("total limit: the file in use was removed")


def limit_age(app, fault, keep, wrong):
    with ck.stage(app, fault, keep, settings={**SETTINGS, "ai_conversation_days": 1, "ai_conversation_mib": 1024}) as (
        server,
        owner,
        fake,
    ):
        configure(owner, fake)
        a, b = two_panes_and_base(owner, fake)
        ck.wait_saved(server, 1)
        use = file_of(server, owner, a)
        base = ck.read_saved(use)
        two = ck.plant(server, base, ck.hex32("age-two"), ck.hex32("age-two-pane"), age=2 * DAY)
        forty = ck.plant(server, base, ck.hex32("age-forty"), ck.hex32("age-forty-pane"), age=40 * DAY)
        half = ck.plant(server, base, ck.hex32("age-half"), ck.hex32("age-half-pane"), age=DAY // 2)
        old = time.time() - 40 * DAY
        os.utime(use, (old, old))
        question(owner, b, fake, "this write enforces the limit")
        removed = ck.kit.wait_for(lambda: not two.exists() and not forty.exists(), 10)
        time.sleep(1.0)
        if not removed:
            wrong.append("age limit: the files 2 and 40 days old are still there")
        if not half.exists():
            wrong.append("age limit: the file 12 hours old was removed")
        if not use.exists():
            wrong.append("age limit: the file in use was removed")


def limit_start(app, fault, keep, wrong):
    with ck.stage(app, fault, keep, settings=SETTINGS) as (server, owner, fake):
        configure(owner, fake)
        tab = ck.pane(owner)
        question(owner, tab, fake, "the conversation to keep")
        ck.wait_saved(server, 1)
        use = file_of(server, owner, tab)
        base = ck.read_saved(use)
        server.stop(kill=True)
        forty = ck.plant(server, base, ck.hex32("start-forty"), ck.hex32("start-forty-pane"), age=40 * DAY)
        fresh = ck.plant(server, base, ck.hex32("start-fresh"), ck.hex32("start-fresh-pane"), age=60)
        server.start()
        if not gone_within(forty, 8):
            wrong.append("at start: the file 40 days old is still there under the default 30 days")
        if not fresh.exists() or not use.exists():
            wrong.append("at start: a fresh file was removed")


def limit_size(app, fault, keep, wrong):
    with ck.stage(app, fault, keep, settings=SETTINGS) as (server, owner, fake):
        configure(owner, fake)
        tab = ck.pane(owner)
        question(owner, tab, fake, "the conversation that grows")
        ck.wait_saved(server, 1)
        use = file_of(server, owner, tab)
        data = ck.read_saved(use)
        pane = data["pane"]
        ident = data["id"]
        server.stop(kill=True)
        ck.plant(server, use, ident, pane, pad=4 * MIB + 1000)
        if use.stat().st_size < 4 * MIB:
            raise Fail("the planted file is under 4 MiB")
        server.start()
        owner = server.owner()
        configure(owner, fake)
        tab = ck.tabs_in_order(owner)[0]
        mark = len(fake.posts())
        fake.script([ck.text_step(ck.SUMMARY_TEXT), ck.text_step("Use du -sh.")])
        ck.ask(owner, tab, "the question at 4 MiB", model=ck.MID)
        made = fake.posts()[mark:]
        if not made or not ck.is_summary_request(made[0]):
            wrong.append(f"at 4 MiB the first request was not a summary request ({len(made)} requests)")
        records = ck.compactions(owner, tab)["compactions"]
        if not records or records[-1].get("trigger") != "size":
            wrong.append(f"at 4 MiB the record's trigger is {(records[-1:] or [{}])[0].get('trigger')!r}, want 'size'")


def limit_reload(app, fault, keep, wrong):
    """A limit lowered in config.xml applies to the next write, with no restart."""
    with ck.stage(app, fault, keep, settings={**SETTINGS, "ai_conversation_mib": 64, "ai_conversation_days": 365}) as (
        server,
        owner,
        fake,
    ):
        configure(owner, fake)
        a, b = two_panes_and_base(owner, fake)
        ck.wait_saved(server, 1)
        use = file_of(server, owner, a)
        base = ck.read_saved(use)
        planted = [
            ck.plant(server, base, ck.hex32(f"reload-{n}"), ck.hex32(f"reload-pane-{n}"), pad=3 * MIB, age=days * DAY)
            for n, days in enumerate((4, 3, 2, 1))
        ]
        old = time.time() - 10 * DAY
        os.utime(use, (old, old))
        question(owner, b, fake, "a write under the 64 MiB limit")
        time.sleep(3)
        if not all(p.exists() for p in planted):
            wrong.append("reload: a file was removed under a limit of 64 MiB")
        server.write_config(ai_conversation_mib=8)
        time.sleep(1.5)
        question(owner, b, fake, "a write after the limit was lowered")
        removed = ck.kit.wait_for(lambda: not planted[0].exists() and not planted[1].exists(), 10)
        time.sleep(1.0)
        if not removed:
            wrong.append("reload: the limit lowered in config.xml was not applied at the next write")
        if not (planted[2].exists() and planted[3].exists()) or not use.exists():
            wrong.append("reload: a file that should stay was removed")


@G.check("G71", "limits")
def g71(g, app, fault, keep):
    wrong = []
    for part in (limit_total, limit_age, limit_start, limit_size, limit_reload):
        part(app, fault, keep, wrong)
    g.say("G71", not wrong, "; ".join(wrong[:5]))


# ---------------------------------------------------------------- G72


@G.check("G72", "closing-and-formats")
def g72(g, app, fault, keep):
    wrong = []
    # a) closing a pane
    with ck.stage(app, fault, keep, settings=SETTINGS) as (server, owner, fake):
        configure(owner, fake)
        one, two = ck.pane(owner), ck.pane(owner)
        question(owner, one, fake, "first pane")
        question(owner, two, fake, "second pane")
        ck.wait_saved(server, 2)
        first, second = file_of(server, owner, one), file_of(server, owner, two)
        owner.call(1, "close_tab", tab_id=one)
        if not gone_within(first, 6):
            wrong.append("closing a pane left its file")
        if not second.exists():
            wrong.append("closing a pane removed another pane's file")
    # b) a higher format, then c) a pane restored without its folder
    with ck.stage(app, fault, keep, settings=SETTINGS) as (server, owner, fake):
        configure(owner, fake)
        folder = server.home / "gone-folder"
        folder.mkdir()
        newer, lost = ck.pane(owner), ck.pane(owner)
        question(owner, newer, fake, "pane whose file gets a newer format")
        ck.type_in(owner, lost, f"cd {folder}\n")
        time.sleep(1.5)
        question(owner, lost, fake, "pane whose folder will be gone")
        ck.wait_saved(server, 2)
        deadline = time.monotonic() + 15
        while time.monotonic() < deadline and str(folder) not in ck.restore_text(server):
            time.sleep(0.3)
        if str(folder) not in ck.restore_text(server):
            raise Fail("the restore state never named the pane's folder")
        newer_file, lost_file = file_of(server, owner, newer), file_of(server, owner, lost)
        server.stop(kill=True)
        text = newer_file.read_text(encoding="utf-8")
        newer_file.write_text(text.replace('{"format":1,', '{"format":2,', 1), encoding="utf-8")
        newer_sha, lost_sha = sha_of(newer_file), sha_of(lost_file)
        orphan = ck.plant(server, ck.read_saved(lost_file), ck.hex32("orphan"), ck.hex32("orphan-pane"), age=60)
        shutil.rmtree(folder)
        server.start()
        owner = server.owner()
        configure(owner, fake)
        tabs = ck.tabs_in_order(owner)
        if len(tabs) != 2:
            raise Fail(f"{len(tabs)} tabs after the restart, want 2")
        a, b = tabs
        mark = len(fake.posts())
        question(owner, a, fake, "a new conversation in the pane with the newer file")
        if len(fake.posts()[mark]["body"]["messages"]) != 1:
            wrong.append("a file with a higher format was read")
        if ck.notices(owner).count(NEWER_NOTICE) != 1:
            wrong.append(
                f"the notice for a higher format is shown {ck.notices(owner).count(NEWER_NOTICE)} times, want 1"
            )
        if sha_of(newer_file) != newer_sha:
            wrong.append("the file with a higher format changed")
        mark = len(fake.posts())
        question(owner, b, fake, "a question in the pane restored without its folder")
        if len(fake.posts()[mark]["body"]["messages"]) != 1:
            wrong.append("a pane restored without its folder kept its conversation")
        time.sleep(4.5)
        if not lost_file.exists() or sha_of(lost_file) != lost_sha:
            wrong.append("the file of the pane restored without its folder did not stay as it was")
        if not orphan.exists():
            wrong.append("a fresh file of no pane was removed")
    g.say("G72", not wrong, "; ".join(wrong[:4]))


# ---------------------------------------------------------------- G73


EVENTS = "open,opendir,access,modify,create,delete,moved_to,moved_from,attrib,close_write"


def listing(folder):
    return sorted(
        (p.name, p.stat().st_mtime_ns, ck.sha(p.read_bytes().decode("latin-1"))) for p in Path(folder).iterdir()
    )


@G.check("G73", "features-off")
def g73(g, app, fault, keep):
    wrong = []
    with ck.stage(app, fault, keep, settings=SETTINGS) as (server, owner, fake):
        configure(owner, fake)
        tab = ck.pane(owner)
        question(owner, tab, fake, "a conversation to copy the shape from")
        ck.wait_saved(server, 1)
        base = ck.read_saved(file_of(server, owner, tab))
    watcher = {}

    def prepare(server):
        ck.plant(server, base, ck.hex32("off-good"), ck.hex32("off-good-pane"), age=60)
        ck.plant(server, base, ck.hex32("off-old"), ck.hex32("off-old-pane"), age=40 * DAY)
        ck.plant(server, base, ck.hex32("off-cut"), ck.hex32("off-cut-pane"), age=60, cut=True)
        (server.state_ai / f"conversation-{ck.hex32('off-tmp')}.json.tmp").write_text('{"format":1,', encoding="utf-8")
        watcher["before"] = listing(server.state_ai)
        watcher["proc"] = subprocess.Popen(
            ["/usr/bin/inotifywait", "-m", "-q", "-r", "-e", EVENTS, "--format", "%e %f", str(server.state_ai)],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            text=True,
        )
        time.sleep(0.5)

    with ck.stage(app, fault, keep, post_ai=True, settings=SETTINGS, prepare=prepare) as (server, owner, fake):
        try:
            tab = ck.pane(owner)
            reply = owner.ask(
                4,
                "ai_ask",
                tab_id=tab,
                feature="ask",
                text="a question while AI features are off",
                attach=None,
                branch="main",
                model=ck.MID,
            )
            if reply.get("ok"):
                wrong.append("a question was accepted with AI features off")
            time.sleep(5)
        finally:
            proc = watcher["proc"]
            proc.terminate()
            events = proc.communicate(timeout=10)[0].strip().splitlines()
        if events:
            wrong.append(f"{len(events)} events in the folder, first {events[0]!r}")
        if listing(server.state_ai) != watcher["before"]:
            wrong.append("the folder's files changed")
    g.say("G73", not wrong, "; ".join(wrong[:3]))


if __name__ == "__main__":
    sys.exit(G.main(sys.argv[1:]))
