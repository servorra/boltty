#!/usr/bin/python3
"""Gate W, what the window draws for the context window, the cache share and compaction (plan section 11, checks 37, 39
(the field), 45, 63 (the notice) and 65 (the line)).

Usage: gate_conduct_window.py [--app PATH] [--fault NAME] [--only W37|...] [--keep]

A real window of --app with its own private session server and keyring, the models pointed at the stand-in provider
(conduct_fake.py). The landmarks are the ones the window's Settings and AI help panel record: model-window-row,
ai-cache-share, ai-notice and ai-compaction-line, with the fields named in designs/gates-signin-conduct.md 1.9. Windows
are driven the way the accounts and AI help gates drive them. The expected values were worked out from plan sections 6.2
to 6.4 before any build.

  W37 detected sizes  The stand-in's model list gives max_input_tokens 200000 (Anthropic) and context_length 256000 (xAI),
                      a null size for one Anthropic model and none for the local model. After Test on both cards the
                      rows show 200,000 "detected", 256,000 "default", 256,000 "detected" and, for the local model,
                      32,768 "default".
  W39 the field       Typing 0, -5, abc, 4095, 10000001 and 1.5 into a row's field, each followed by Enter, shows the
                      text "Context window: A whole number of tokens from 4,096 to 10,000,000, for example 200,000."
                      and the config file keeps no context_window; 4096 and 10000000 are taken (no error, the config
                      holds the value, the row shows it as the user's).
  W45 cache share     Before any answer the panel footer has no share; after an answer reporting input 100, cache read
                      800 and cache creation 100 (a whole input of 1,000) it shows 80 and the text "80% of the last
                      answer's input came from the cache".
  W63 the notice      With auto-compact off and an answer that filled the window (10,000 of 10,000), the next question
                      is not sent (no new request) and the panel shows the notice ("This conversation has reached the
                      context window of ... (10,000 tokens).") with a Compact now button. Pressing it compacts (a summary
                      request, a compaction line, the notice gone); the held question is not sent by it, and asked again it goes.
  W65 the line        A conversation that reaches exactly 80 percent of a 10,000 window compacts at the next question, in
                      the panel and in Ask each: one line "Earlier messages were summarised to make room (the
                      conversation reached 80% of 10,000 tokens). View them." (as the landmark's text, with or without
                      the button's words).
"""

import os
import shutil
import sys
import tempfile
import time
from contextlib import contextmanager
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import conduct_kit as ck

Fail = ck.Fail
kit, ak = ck.kit, ck.ak
FAULTS = {
    "window-row-missing": ["W37"],
    "window-source-wrong": ["W37"],
    "field-accepts-bad": ["W39"],
    "field-rejects-edge": ["W39"],
    "field-overwrites-on-error": ["W39"],
    "share-wrong": ["W45"],
    "share-without-counters": ["W45"],
    "notice-sends-question": ["W63"],
    "notice-no-button": ["W63"],
    "compact-now-dead": ["W63"],
    "line-missing": ["W65"],
    "line-text-wrong": ["W65"],
}
G = ck.gate("window", FAULTS)
ERROR = "Context window: A whole number of tokens from 4,096 to 10,000,000, for example 200,000."
LINE = "Earlier messages were summarised to make room (the conversation reached 80% of 10,000 tokens). View them."
NOTICE_START = "This conversation has reached the context window of"
QUIET = {"ai_context_lines": 0, "ai_send_shell_folder": False, "ai_compact_keep_tokens": 1000}


@contextmanager
def window(app, fault, keep, models=None, settings=None, listed=None, endpoint=False):
    """(win, fake): a window whose models point at a stand-in provider holding both keys."""
    folder = Path(tempfile.mkdtemp(prefix="conduct-window-"))
    try:
        with ck.Fake(folder / "fake") as fake, kit.PrivateKeyring() as keyring:
            if listed is not None:
                fake.models(listed)
            ck.store_keys(keyring, fake.base)
            entries = models(fake) if callable(models) else models
            urls = {"anthropic": fake.base, "xai": fake.base + "/v1"}
            with ak.window(
                app,
                urls=urls,
                keyring=keyring,
                fault=fault,
                keep=keep,
                models=entries,
                default=entries[0]["name"],
                settings={**QUIET, **(settings or {})},
                extra_config=(
                    "  <ai_endpoints><ai_endpoint><kind>LM Studio</kind>"
                    f"<url>{fake.base}/v1</url></ai_endpoint></ai_endpoints>\n"
                    if endpoint
                    else ""
                ),
            ) as win:
                yield win, fake
    finally:
        shutil.rmtree(folder, ignore_errors=True)


def expand(win, provider):
    """The card's manage panel (where Test and the models list are), opened when it is not."""
    if not ak.button(win, provider, "Test"):
        ak.press(win, provider, "Manage")
        kit.wait_for(lambda: ak.button(win, provider, "Test"), 3)


def digits(text):
    return int("".join(c for c in str(text) if c.isdigit()) or -1)


def rows(win):
    return {r.get("model"): r for r in ak.lines(win, "model-window-row")}


def field(win, name):
    label = f"Context window of {name}, in tokens"
    return next((c for c in ak.aset.controls(win) if c.get("label") == label and c.get("kind") == "field"), None)


def type_value(win, name, text):
    control = kit.wait_for(lambda: field(win, name), 3)
    if control is None:
        raise Fail(f"no field 'Context window of {name}, in tokens'")
    win.click_box(control["box"])
    win.key("ctrl+a")
    if not text:
        win.key("BackSpace")
    else:
        # xdotool reads a leading "-" as an option, so a minus sign goes in as a key.
        if text.startswith("-"):
            win.key("minus")
            text = text[1:]
        win.type(text)
    win.key("Return")
    time.sleep(0.4)


def mark(win, name):
    """The latest line of landmark `name`, or {} when it is absent."""
    found = ak.lines(win, name)
    return found[-1] if found else {}


def open_panel(win):
    if not mark(win, "help-panel"):
        win.key("ctrl+shift+h")
        if not kit.wait_for(lambda: mark(win, "help-panel"), 3):
            raise Fail("the help panel did not open")
    composer = mark(win, "help-composer")
    if composer and composer.get("focused") is not True:
        win.click_box(composer["box"])
        time.sleep(0.3)


def say_panel(win, text):
    open_panel(win)
    win.type(text)
    win.key("Return")


def say_ask(win, text):
    if (win.landmark_lines("command-input") or {}).get(0, {}).get("mode") != "ask":
        win.key("ctrl+shift+k")
        time.sleep(0.4)
    else:
        win.key("ctrl+a")
        win.key("BackSpace")
    win.type(text)
    win.key("Return")


def two_cards(fake):
    return [
        ck.entry("anthropic", "mid-x", fake.base),
        ck.entry("anthropic", "small-x", fake.base),
        ck.entry("xai", "grok-4", fake.base),
        ck.entry("local", "qwen3-coder-30b-a3b", fake.base),
    ]


LISTED = [
    {"id": "mid-x", "type": "model", "max_input_tokens": 200000},
    {"id": "small-x", "type": "model", "max_input_tokens": None},
    {"id": "grok-4", "context_length": 256000},
    {"id": "qwen3-coder-30b-a3b"},
]


# ---------------------------------------------------------------- W37


@G.check("W37", "detected-sizes")
def w37(g, app, fault, keep):
    wrong = []
    with window(app, fault, keep, two_cards, listed=LISTED, endpoint=True) as (win, _fake):
        ak.open_accounts(win)
        for provider in ("anthropic", "xai", "local"):
            expand(win, provider)
            ak.press(win, provider, "Test", 1.0)
        time.sleep(1.0)
        got = {m: (digits(r.get("value")), r.get("source")) for m, r in rows(win).items()}
        want = {
            "key/anthropic/mid-x": (200000, "detected"),
            "key/anthropic/small-x": (256000, "default"),
            "key/xai/grok-4": (256000, "detected"),
            "local/qwen3-coder-30b-a3b": (32768, "default"),
        }
        for name, expected in want.items():
            if got.get(name) != expected:
                wrong.append(f"{name}: {got.get(name)}, want {expected}")
    g.say("W37", not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- W39


@G.check("W39", "the-field")
def w39(g, app, fault, keep):
    wrong = []
    name = "key/anthropic/mid-x"
    with window(app, fault, keep, lambda fake: [ck.entry("anthropic", "mid-x", fake.base)]) as (win, _fake):
        ak.open_accounts(win)
        expand(win, "anthropic")
        for bad in ("0", "-5", "abc", "4095", "10000001", "1.5"):
            type_value(win, name, bad)
            row = rows(win).get(name) or {}
            if row.get("error") != ERROR:
                wrong.append(f"{bad!r}: the error is {row.get('error')!r}")
            if "<context_window>" in ak.config_text(win):
                wrong.append(f"{bad!r}: the config holds a context_window")
        for good in ("4096", "10000000"):
            type_value(win, name, good)
            row = rows(win).get(name) or {}
            if row.get("error"):
                wrong.append(f"{good}: an error {row.get('error')!r}")
            if f"<context_window>{good}</context_window>" not in ak.config_text(win) or row.get("source") != "user":
                wrong.append(f"{good}: not taken (source {row.get('source')!r})")
    g.say("W39", not wrong, "; ".join(wrong[:4]))


# ---------------------------------------------------------------- W45


def sized(fake):
    return [ck.entry("anthropic", "mid-x", fake.base, context_window=10000)]


@G.check("W45", "cache-share")
def w45(g, app, fault, keep):
    wrong = []
    usage = {
        "input_tokens": 100,
        "output_tokens": 20,
        "cache_read_input_tokens": 800,
        "cache_creation_input_tokens": 100,
    }
    with window(app, fault, keep, sized) as (win, fake):
        open_panel(win)
        if mark(win, "ai-cache-share"):
            wrong.append("a share is shown before any answer")
        fake.script([ck.text_step("Use du.", usage=usage)])
        say_panel(win, "how-big-is-this-folder")
        shown = kit.wait_for(lambda: mark(win, "ai-cache-share"), 15)
        if not shown:
            raise Fail("no cache share after an answer with cache counters")
        if shown.get("share") != 80 or "80% of the last answer's input came from the cache" not in str(
            shown.get("text")
        ):
            wrong.append(f"the share line is {shown.get('share')!r} {shown.get('text')!r}")
    g.say("W45", not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- W63


@G.check("W63", "the-notice")
def w63(g, app, fault, keep):
    wrong = []
    with window(app, fault, keep, sized, settings={"ai_auto_compact": False}) as (win, fake):
        fake.script([ck.usage_step(10000)])
        say_panel(win, "fill-the-window")
        kit.wait_for(lambda: len(fake.posts()) >= 1, 15)
        time.sleep(1.0)
        before = len(fake.posts())
        say_panel(win, "one-more-question")
        notice = kit.wait_for(lambda: mark(win, "ai-notice"), 10)
        time.sleep(1.0)
        if len(fake.posts()) != before:
            wrong.append(f"{len(fake.posts()) - before} request(s) after the window was full")
        if not notice:
            raise Fail("no ai-notice")
        if not str(notice.get("text")).startswith(NOTICE_START) or "(10,000 tokens)." not in str(notice.get("text")):
            wrong.append(f"the notice text is {notice.get('text')!r}")
        if notice.get("button") != "Compact now":
            wrong.append(f"the notice button is {notice.get('button')!r}")
        else:
            fake.script([ck.text_step(ck.SUMMARY_TEXT), ck.text_step("Use du.")])
            controls = (win.screen("main-window") or {}).get("controls") or []
            control = next(
                (c for c in controls if c.get("label") == "Compact now" and c.get("group") == "help-notice"), None
            )
            if control is None:
                wrong.append("no Compact now control")
            else:
                win.click_box(control["box"])
                done = kit.wait_for(lambda: any(ck.is_summary_request(r) for r in fake.posts()[before:]), 15)
                if not done:
                    wrong.append("Compact now sent no summary request")
                if not kit.wait_for(lambda: mark(win, "ai-compaction-line") and not mark(win, "ai-notice"), 10):
                    wrong.append("after Compact now the line is not there or the notice stays")
                # Compact now does not send the held question; the person asks again and it is answered.
                if any(not ck.is_summary_request(r) for r in fake.posts()[before:]):
                    wrong.append("the held question was sent by Compact now itself")
                say_panel(win, "one-more-question")
                if not kit.wait_for(lambda: any(not ck.is_summary_request(r) for r in fake.posts()[before:]), 15):
                    wrong.append("the question asked again after Compact now was not sent")
    g.say("W63", not wrong, "; ".join(wrong[:4]))


# ---------------------------------------------------------------- W65


@G.check("W65", "the-line")
def w65(g, app, fault, keep):
    wrong = []
    for feature, say in (("panel", say_panel), ("ask", say_ask)):
        with window(app, fault, keep, sized) as (win, fake):
            question = "edge-question-number-%d-about-the-disk-usage-here"
            fake.script([ck.text_step("one.")])
            say(win, question % 1)
            kit.wait_for(lambda: len(fake.posts()) >= 1, 15)
            est = ck.tokens(ck.message_text(fake.posts()[0]["body"]["messages"][-1]))
            fake.script([ck.usage_step(8000 - est)])
            say(win, question % 2)
            kit.wait_for(lambda: len(fake.posts()) >= 2, 15)
            time.sleep(1.0)
            fake.script([ck.text_step(ck.SUMMARY_TEXT), ck.text_step("Use du.")])
            say(win, question % 3)
            kit.wait_for(lambda: any(ck.is_summary_request(r) for r in fake.posts()), 20)
            shown = kit.wait_for(
                lambda feature=feature: [m for m in ak.lines(win, "ai-compaction-line") if m.get("feature") == feature],
                10,
            )
            if not shown or len(shown) != 1:
                wrong.append(f"{feature}: {len(shown or [])} compaction lines, want 1")
            else:
                text = str(shown[0].get("text"))
                if LINE.replace(" View them.", "") not in text:
                    wrong.append(f"{feature}: the line is {text!r}")
    g.say("W65", not wrong, "; ".join(wrong[:4]))


if __name__ == "__main__":
    sys.exit(G.main(sys.argv[1:]))
