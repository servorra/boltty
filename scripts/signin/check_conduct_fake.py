#!/usr/bin/python3
"""The conduct gates' own check: the stand-in provider does what conduct_fake.py says, and the kit's raw-span reader keeps
text byte for byte. Run before the gates are trusted: `check_conduct_fake.py [--fault NAME]` prints one PASS or FAIL line
per check, then PASS or FAIL. Faults (set in the stand-in as CONDUCT_FAKE_FAULT, or, for the kit, KIT_FAULT):
script-skips-first C2, retry-after-dropped C3, tokens-off C4, spans-reformat C7.
"""

import json
import os
import shutil
import sys
import tempfile
import time
import urllib.error
import urllib.request
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import conduct_kit as ck

FAULTS = {
    "script-skips-first": "C2",
    "retry-after-dropped": "C3",
    "tokens-off": "C4",
    "spans-reformat": "C7",
    "plant-reorders": "C8",
}
ARGS = sys.argv[1:]
FAULT = ARGS[ARGS.index("--fault") + 1] if "--fault" in ARGS else None
results = {}


def say(number, name, passed, why=""):
    results[number] = passed
    print(f"PASS {number} {name}" if passed else f"FAIL {number} {name}: {why}", flush=True)


def post(fake, path, payload, headers=None):
    request = urllib.request.Request(
        fake.base + path,
        data=json.dumps(payload).encode(),
        method="POST",
        headers={"anthropic-version": "2023-06-01", **(headers or {})},
    )
    try:
        with urllib.request.urlopen(request, timeout=10) as reply:
            return reply.status, dict(reply.headers), reply.read().decode()
    except urllib.error.HTTPError as error:
        return error.code, dict(error.headers), error.read().decode()


def events(text):
    out = []
    for block in text.split("\n\n"):
        for line in block.splitlines():
            if line.startswith("data: ") and line != "data: [DONE]":
                out.append(json.loads(line[6:]))
    return out


def main():
    if FAULT and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}")
        return 1
    if FAULT in ("script-skips-first", "retry-after-dropped", "tokens-off"):
        os.environ["CONDUCT_FAKE_FAULT"] = FAULT
    work = Path(tempfile.mkdtemp(prefix="conduct-fake-"))
    with ck.Fake(work) as fake:
        body = {
            "model": "m",
            "tools": [{"name": "t"}],
            "system": [{"type": "text", "text": "S"}],
            "messages": [{"role": "user", "content": "hello there"}],
        }
        # C1 the log keeps the body exactly as sent, in the order sent
        raw = '{"model": "m",  "messages":[{"role":"user","content":"x"}] , "system" : "S"}'
        request = urllib.request.Request(
            fake.base + "/v1/messages", data=raw.encode(), method="POST", headers={"anthropic-version": "2023-06-01"}
        )
        urllib.request.urlopen(request, timeout=10).read()
        logged = fake.posts()[-1]
        say(
            "C1",
            "log-keeps-raw-body",
            logged["raw"] == raw and logged["body"]["model"] == "m",
            f"raw {logged['raw']!r}",
        )
        # C2 the script plays in order, one step per completion request
        fake.reset()
        fake.script([ck.text_step("first"), ck.text_step("second"), ck.text_step("third")])
        got = []
        for _ in range(3):
            _, _, text = post(fake, "/v1/messages", body)
            got.append("".join(e["delta"]["text"] for e in events(text) if e.get("type") == "content_block_delta"))
        say("C2", "script-in-order", got == ["first", "second", "third"], f"got {got}")
        # C3 a throttle carries its headers and body, and the next request gets the next step
        fake.script([ck.throttle(retry_after=2), ck.text_step("again")])
        status, headers, text = post(fake, "/v1/messages", body)
        status2, _, text2 = post(fake, "/v1/messages", body)
        retry = {k.lower(): v for k, v in headers.items()}.get("retry-after")
        say(
            "C3",
            "throttle-headers",
            status == 429
            and retry == "2"
            and "rate_limit_error" in text
            and status2 == 200
            and "".join(e["delta"]["text"] for e in events(text2) if e.get("type") == "content_block_delta") == "again",
            f"{status} {retry} {status2}",
        )
        # C4 usage by the fixed rule, and by the step's own numbers
        fake.reset()
        fake.script([ck.text_step("abcdefgh"), ck.usage_step(7990, text="x")])
        _, _, text = post(fake, "/v1/messages", body)
        used = events(text)
        start = next(e for e in used if e["type"] == "message_start")["message"]["usage"]
        end = next(e for e in used if e["type"] == "message_delta")["usage"]
        want_in = ck.tokens(
            json.dumps(
                {"messages": body["messages"], "system": body["system"], "tools": body["tools"]},
                sort_keys=True,
                separators=(",", ":"),
            )
        )
        _, _, text = post(fake, "/v1/messages", body)
        used2 = events(text)
        start2 = next(e for e in used2 if e["type"] == "message_start")["message"]["usage"]
        end2 = next(e for e in used2 if e["type"] == "message_delta")["usage"]
        ok = (
            start["input_tokens"] == want_in
            and end["output_tokens"] == 2
            and start2["input_tokens"] + end2["output_tokens"] == 7990
        )
        say("C4", "token-rule", ok, f"{start} {end} {start2} {end2} want input {want_in}")
        # C5 the cache read is the common prefix of this request and the previous one
        fake.reset()
        fake.script([ck.text_step("a"), ck.text_step("b")])
        post(fake, "/v1/messages", body)
        longer = {
            **body,
            "messages": body["messages"] + [{"role": "assistant", "content": "a"}, {"role": "user", "content": "more"}],
        }
        _, _, text = post(fake, "/v1/messages", longer)
        cached = next(e for e in events(text) if e["type"] == "message_start")["message"]["usage"][
            "cache_read_input_tokens"
        ]
        say("C5", "cache-read-is-the-prefix", cached > 0, f"cache read {cached}")
        # C6 models: Anthropic's shape with the sizes the gate set, and a tool call as a tool_use block
        fake.models([{"id": "mid-x", "type": "model", "max_input_tokens": 200000}])
        listed = json.loads(
            urllib.request.urlopen(
                urllib.request.Request(fake.base + "/v1/models", headers={"anthropic-version": "2023-06-01"}),
                timeout=10,
            ).read()
        )
        fake.reset()
        fake.script([ck.tool_step("read_screen")])
        _, _, text = post(fake, "/v1/messages", body)
        blocks = [e for e in events(text) if e.get("type") == "content_block_start"]
        stop = next(e for e in events(text) if e["type"] == "message_delta")["delta"]["stop_reason"]
        say(
            "C6",
            "models-and-tool-use",
            listed["data"][0]["max_input_tokens"] == 200000
            and blocks
            and blocks[-1]["content_block"]["name"] == "read_screen"
            and stop == "tool_use",
            f"{listed} {blocks} {stop}",
        )
    # C7 the raw-span reader keeps bytes, whitespace included
    raw = '{"model":"m", "tools":[ {"a":1} ,{"b":2}],"system" :[{"type":"text","text":"S \\u00e9"}], "messages":[ {"r":1}, {"r":2} ]}'
    spans = ck.object_spans(raw)
    msgs = ck.array_spans(spans["messages"])
    if FAULT == "spans-reformat":
        msgs = [json.dumps(json.loads(m)) for m in msgs]
    say(
        "C7",
        "raw-spans-byte-for-byte",
        spans["tools"] == '[ {"a":1} ,{"b":2}]'
        and spans["system"] == '[{"type":"text","text":"S \\u00e9"}]'
        and msgs == ['{"r":1}', '{"r":2}'],
        f"{spans} {msgs}",
    )
    # C8 plant() makes a file with the format's own prefix, size, age and mode; prefix_wrong() sees a changed message
    folder = Path(tempfile.mkdtemp(prefix="conduct-plant-"))

    class Stub:
        state_ai = folder / "ai"

    base = {
        "format": 1,
        "id": "a",
        "pane": "b",
        "created": 1,
        "updated": 2,
        "turns": [{"id": "t1", "role": "user", "content": [{"type": "text", "text": "hi"}]}],
        "compactions": [],
    }
    if FAULT == "plant-reorders":
        base = dict(reversed(list(base.items())))
    problems = []
    try:
        ident, pane = "1" * 32, "2" * 32
        made = ck.plant(Stub, base, ident, pane, pad=1000, age=3600)
        text = made.read_text(encoding="utf-8")
        if not text.startswith(f'{{"format":1,"id":"{ident}","pane":"{pane}",'):
            problems.append("prefix")
        if not 1000 < made.stat().st_size < 1400 or oct(made.stat().st_mode & 0o777) != "0o600":
            problems.append(f"size or mode {made.stat().st_size} {oct(made.stat().st_mode & 0o777)}")
        if not 3500 < time.time() - made.stat().st_mtime < 3700:
            problems.append("age")
        newer = ck.plant(Stub, base, "3" * 32, pane, format_number=2).read_text(encoding="utf-8")
        cut = ck.plant(Stub, base, "4" * 32, pane, cut=True).read_text(encoding="utf-8")
        if not newer.startswith('{"format":2,"id":"') or json.loads(newer)["format"] != 2:
            problems.append("format")
        try:
            json.loads(cut)
            problems.append("cut is still valid JSON")
        except ValueError:
            pass
    except ck.Fail as error:
        problems.append(str(error)[:80])
    one = {"raw": '{"tools":[1],"system":"S","messages":[{"a":1},{"b":2}]}'}
    two = {"raw": '{"tools":[1],"system":"S","messages":[{"a":1},{"b":2},{"c":3}]}'}
    changed = {"raw": '{"tools":[1],"system":"S","messages":[{"a": 1},{"b":2},{"c":3}]}'}
    if ck.prefix_wrong([one, two]) or not ck.prefix_wrong([one, changed]):
        problems.append("prefix_wrong")
    say("C8", "plant-and-prefix", not problems, "; ".join(problems))
    shutil.rmtree(folder, ignore_errors=True)
    passed = all(results.get(c) for c in ("C1", "C2", "C3", "C4", "C5", "C6", "C7", "C8"))
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
