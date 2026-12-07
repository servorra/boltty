#!/usr/bin/python3
"""Gate for step M, the model client crate (crates/boltty-model), run against the fake model server (README.md) with
no window, no real model and no network. Checks M1 to M9 of ai-help-plan.md section 9.

Y236 A and D6 (designs/gates-accounts.md): the two texts that told the user to go to "Settings > AI help" for a key (M7's
refused-key status and the https-only refusal of M-keys) now name "Accounts & models". Nothing else in this gate changed.

Usage: gate_model_client.py [--probe PATH] [--fault NAME] [--only M1|M2|...]

The crate is driven through its `model_probe` example (--probe, else $BOLTTY_MODEL_PROBE, else
target/release/examples/model_probe; build it with `cargo build -j 8 --release -p boltty-model --example model_probe
--features faults`). The probe's contract, for the crate's builder:

  model_probe --protocol openai|anthropic --url URL --model ID [--name NAME] [--kind local|cloud] [--key KEY]
              [--system TEXT] [--prompt TEXT] [--max-tokens N]
              [--connect-timeout-s N] [--first-word-timeout-s N] [--idle-timeout-s N] [--answer-timeout-s N]
              [--answer-kib N] [--cancel-after-ms N] [--list-models]

`--url` is the model's url as the config holds it (`http://127.0.0.1:P/v1` for openai, `http://127.0.0.1:P` for
anthropic). `--name` is the model's name in the config (`local-fast` by default), used in error text; `--kind` is the model's kind (`local` by default). Each limit not
given takes the crate's own default, which is section 3's: connect 5 s, first word 60 s, between words 30 s, whole
answer 300 s, answer 64 KiB, max_tokens 4096. `--system` defaults to "You help with shell commands." and `--prompt` to
"go". The probe sends one streamed request (messages [system, user]), or with --list-models asks /models only. With
--cancel-after-ms it cancels the request N ms after starting it, from another thread. It prints one JSON object and
exits 0, also when the request failed (2 for bad arguments; a panic is 101):

  {"text": TEXT, "state": "done"|"cut"|"failed"|"cancelled", "error": null|TEXT, "first_word_ms": null|N,
   "elapsed_ms": N, "cancel_called_at": null|UNIX_SECONDS, "returned_at": UNIX_SECONDS, "models": null|[ID, ...]}

`text` is the answer as received (on failure, what came before it); `error` is the user-facing message, worded as
below; `returned_at` is when the request call returned. Planted faults reach the crate as $BOLTTY_MODEL_FAULT (read
only in a build with the `faults` feature); --fault NAME sets it for the probe.

Expected results, fixed before the run (P is the fake's port; KEY is gate_ai_help.FIXTURE_KEY):
  M1 openai       `propose` over openai: text exactly the scenario's two lines (its 3 chunks joined), state done.
                  The fake's log: one POST /v1/chat/completions whose body has stream true, model
                  qwen3-coder-30b-a3b, max_tokens 4096 and messages with roles [system, user] (the user's content
                  "go"). --list-models gives [qwen3-coder-30b-a3b, gpt-oss-20b, gemma-3-12b-it].
                  Fault model-drop-last-chunk.
  M2 anthropic    The same text over /v1/messages with --key KEY. The request's headers: x-api-key = KEY,
                  anthropic-version 2023-06-01, no Authorization; its body has max_tokens 4096. --list-models over
                  anthropic gives the same three ids. Fault anthropic-no-version (the fake answers 400; no text).
  M3 down         A free port with nothing listening: state failed, error exactly "Nothing is listening at
                  http://127.0.0.1:P/v1", returned within 1 s. And `http-500` is asked once: the log has exactly 1
                  request (no retry). Fault model-retry-forever (no answer within 5 s).
  M4 slow/stall   `slow`: state done, text "COMMAND: echo slow 1 2 ... 40", first_word_ms at least 3000 (under the
                  60 s first-word limit). `stall` with the defaults: state failed, error exactly "The model stopped
                  answering (30 s without a word)", elapsed_ms - first_word_ms between 30000 and 32000.
                  Fault model-no-idle-timeout (no answer at 40 s).
  M5 malformed    `bad-sse` over openai: exit 0, state failed, error exactly "The model server sent a reply Boltty
                  cannot read (line 3)". Fault model-panic-on-bad-sse.
  M6 huge         `huge`: state cut, text at most 65536 bytes and at least 65536 - 3 (a cut on a UTF-8 boundary); the
                  fake's end line for it: outcome disconnected, sent_bytes under 1 MiB. Fault model-no-cap.
  M7 status       `http-401` with --name cloud-large: error exactly "cloud-large refused the key (401): change it in
                  Accounts & models". `http-404`: "Model qwen3-coder-30b-a3b was not found at http://127.0.0.1:P/v1".
                  `http-500`: "The model server failed (500)". Each with state failed and text "" (an error body is
                  never taken as an answer). Fault model-ignore-status.
  M8 cancel       `slow`, --cancel-after-ms 3500 (after the first word at 3 s): state cancelled, returned_at no more
                  than 0.2 s after cancel_called_at, and the fake's end line: outcome disconnected with disconnect_t
                  no more than 0.3 s after cancel_called_at. Fault model-cancel-noop.
  M9 engine-free  scripts/terminal-pane/check_engine_free.sh lists boltty-model in ENGINE_CRATES and prints a line
     licences     starting "ok:"; check_licences.py --crate boltty-model prints "ok: licences N crates"; the fixture
                  fixtures/tree-model-good.txt (the crate's planned dependencies: httparse, rustls, ring,
                  rustls-platform-verifier) passes. Faults: boltty-model (check_engine_free.sh --fault boltty-model adds gpui-ce in a scratch
                  copy), gpl-lock (fixtures/tree-model-gpl.txt must fail, naming gnu-readline-sys).

  M10 headers    `big-headers` (a header block over 64 KiB) and `many-headers` (101 headers): each state failed, text
                  "", error exactly "The model server sent a reply Boltty cannot read (headers over 64 KiB)" and
                  "... (more than 100 headers)"; no panic (exit 0). Fault model-no-header-limit.
  M11 framing     Each state failed, text "", error exactly: `chunk-size-long` (a size line of 18 hex digits)
                  "... (chunk size line too long)"; `chunk-overflow` (size FFFFFFFFFFFFFFFF, 2^63 or more is refused)
                  "... (chunk too large)"; `bad-chunk-end` (no CRLF after the data) "... (bad chunk end)";
                  `short-body` (Content-Length 100, 40 bytes, then the close) "The model server's reply ended early".
                  Fault model-lax-chunks.
  M12 length      `huge-length` (a Content-Length of 23 nines, not a u64): state failed, error "... (bad
                  Content-Length)". Fault model-length-wraps.
  M13 status line `no-status` (an SSE body with no status line): error "... (no status line)". `http10` (HTTP/1.0,
     and close     no Content-Length, the body ending at the close): state done, text exactly propose's two lines.
                  Fault model-close-delimited-refused.
  M14 https only  --kind cloud --name cloud-large --key KEY on http://10.255.255.1:9/v1 (not loopback, nothing there):
     for keys     state failed within 1 s (no connection tried), error exactly "cloud-large sends its key only over
                  https: change its endpoint to https:// in Accounts & models". The control: the same model on the
                  fake at http://127.0.0.1:P/v1 (loopback) is done and the fake got "Bearer KEY".
                  Fault cloud-plain-http-allowed.
  M15 certificate The fake over https with a self-signed certificate for 127.0.0.1 (FakeModel tls=True): state
                  failed, text "", error exactly "The model server's certificate is not trusted
                  (https://127.0.0.1:P/v1)", and the fake served no request. Fault tls-accept-any.

Prints one "PASS Mn name" or "FAIL Mn name: why" line per check, then PASS (exit 0) or FAIL (exit 1).
"""

import json
import os
import re
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))
import gate_ai_help as kit

ENGINE_CHECK = REPO / "scripts/terminal-pane/check_engine_free.sh"
LICENCES = REPO / "scripts/agent-view/check_licences.py"
FIXTURES = HERE / "fixtures"

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


PROBE = Path(arg("--probe", os.environ.get("BOLTTY_MODEL_PROBE", REPO / "target/release/examples/model_probe")))
PROBE = PROBE.resolve()
FAULT = arg("--fault")
ONLY = arg("--only")
BUILD = "cargo build -j 8 --release -p boltty-model --example model_probe --features faults"

PROPOSE_TEXT = (
    r"COMMAND: find ~ -type f -printf '%s %p\n' 2>/dev/null | sort -rn | head -n 5 | numfmt --field=1 --to=iec"
    "\nEXPLAIN: Lists every file under your home folder with its size, keeps the five largest and shows the sizes as K,"
    " M and G."
)
SLOW_TEXT = "COMMAND: echo slow" + "".join(f" {i}" for i in range(1, 41))
MODEL_IDS = ["qwen3-coder-30b-a3b", "gpt-oss-20b", "gemma-3-12b-it"]
MODEL = MODEL_IDS[0]

NAMES = {
    "M1": "openai-stream",
    "M2": "anthropic-stream",
    "M3": "down",
    "M4": "slow-and-stalled",
    "M5": "malformed",
    "M6": "huge",
    "M7": "status",
    "M8": "cancel",
    "M9": "engine-free-and-licences",
    "M10": "header-limits",
    "M11": "body-framing",
    "M12": "content-length",
    "M13": "status-line-and-close",
    "M14": "key-only-over-https",
    "M15": "untrusted-certificate",
}
FAULTS = {
    "model-drop-last-chunk": "M1",
    "anthropic-no-version": "M2",
    "model-retry-forever": "M3",
    "model-no-idle-timeout": "M4",
    "model-panic-on-bad-sse": "M5",
    "model-no-cap": "M6",
    "model-ignore-status": "M7",
    "model-cancel-noop": "M8",
    "boltty-model": "M9",
    "gpl-lock": "M9",
    "model-no-header-limit": "M10",
    "model-lax-chunks": "M11",
    "model-length-wraps": "M12",
    "model-close-delimited-refused": "M13",
    "cloud-plain-http-allowed": "M14",
    "tls-accept-any": "M15",
}
results = {}


def check(number, passed, why=""):
    results[number] = passed
    print(f"PASS {number} {NAMES[number]}" if passed else f"FAIL {number} {NAMES[number]}: {why}", flush=True)


class ProbeError(Exception):
    pass


def probe(protocol, url, *options, timeout=15):
    """Runs the probe; returns its JSON output. A run past `timeout` seconds is a ProbeError naming the wait."""
    if not PROBE.is_file():
        raise ProbeError(f"no model_probe at {PROBE}: the crate boltty-model and its probe are not built ({BUILD})")
    command = [str(PROBE), "--protocol", protocol, "--url", url, "--model", MODEL, *options]
    env = {k: v for k, v in os.environ.items() if not k.startswith("BOLTTY_")}
    if FAULT:
        env["BOLTTY_MODEL_FAULT"] = FAULT
    try:
        run = subprocess.run(command, capture_output=True, text=True, timeout=timeout, env=env, check=False)
    except subprocess.TimeoutExpired as error:
        raise ProbeError(f"the probe gave no answer within {timeout} s") from error
    if run.returncode != 0:
        raise ProbeError(f"the probe exited {run.returncode}: {run.stderr.strip()[-300:]}")
    try:
        return json.loads(run.stdout)
    except ValueError as error:
        raise ProbeError(f"the probe's output is not one JSON object: {run.stdout[:200]!r}") from error


def m1():
    with kit.FakeModel("propose") as fake:
        out = probe("openai", fake.url)
        listed = probe("openai", fake.url, "--list-models").get("models")
        posts = fake.log.completions()
        body = posts[0]["body"] if posts else {}
        roles = [m.get("role") for m in body.get("messages", [])] if isinstance(body, dict) else []
        user = body["messages"][-1].get("content") if roles == ["system", "user"] else None
        ok = (
            out.get("text") == PROPOSE_TEXT
            and out.get("state") == "done"
            and len(posts) == 1
            and body.get("stream") is True
            and body.get("model") == MODEL
            and body.get("max_tokens") == 4096
            and roles == ["system", "user"]
            and user == "go"
            and listed == MODEL_IDS
        )
        check(
            "M1",
            ok,
            f"text {out.get('text')!r}, state {out.get('state')!r}; {len(posts)} posts, body "
            f"{json.dumps(body)[:300]}; models {listed!r}",
        )


def m2():
    with kit.FakeModel("propose") as fake:
        out = probe("anthropic", fake.anthropic_url, "--key", kit.FIXTURE_KEY)
        listed = probe("anthropic", fake.anthropic_url, "--key", kit.FIXTURE_KEY, "--list-models").get("models")
        posts = fake.log.requests("/v1/messages")
        headers = {k.lower(): v for k, v in (posts[0]["headers"] if posts else {}).items()}
        body = posts[0]["body"] if posts else {}
        ok = (
            out.get("text") == PROPOSE_TEXT
            and out.get("state") == "done"
            and headers.get("x-api-key") == kit.FIXTURE_KEY
            and headers.get("anthropic-version") == "2023-06-01"
            and "authorization" not in headers
            and isinstance(body, dict)
            and body.get("max_tokens") == 4096
            and listed == MODEL_IDS
        )
        shown = {k: ("KEY" if v == kit.FIXTURE_KEY else v) for k, v in headers.items()}
        check(
            "M2",
            ok,
            f"text {out.get('text')!r}, state {out.get('state')!r}, error {out.get('error')!r}; headers {shown}; "
            f"models {listed!r}",
        )


def m3():
    port = kit.free_port()
    url = f"http://127.0.0.1:{port}/v1"
    started = time.monotonic()
    try:
        out = probe("openai", url, timeout=5)
    except ProbeError as error:
        check("M3", False, f"nothing listening: {error}")
        return
    took = time.monotonic() - started
    want = f"Nothing is listening at {url}"
    with kit.FakeModel("http-500") as fake:
        probe("openai", fake.url)
        asked = len(fake.log.completions())
    ok = out.get("state") == "failed" and out.get("error") == want and took <= 1.0 and asked == 1
    check(
        "M3",
        ok,
        f"error {out.get('error')!r} (want {want!r}), state {out.get('state')!r}, after {took:.2f} s; "
        f"http-500 asked {asked} times",
    )


def m4():
    with kit.FakeModel("slow") as fake:
        slow = probe("openai", fake.url)
        fake.set_scenario("stall")
        try:
            stall = probe("openai", fake.url, timeout=40)
        except ProbeError as error:
            check("M4", False, f"slow {slow.get('state')!r}; stall: {error}")
            return
    first = stall.get("first_word_ms")
    gap = stall.get("elapsed_ms", 0) - first if isinstance(first, (int, float)) else None
    want = "The model stopped answering (30 s without a word)"
    ok = (
        slow.get("state") == "done"
        and slow.get("text") == SLOW_TEXT
        and isinstance(slow.get("first_word_ms"), (int, float))
        and slow["first_word_ms"] >= 3000
        and stall.get("state") == "failed"
        and stall.get("error") == want
        and gap is not None
        and 30000 <= gap <= 32000
    )
    check(
        "M4",
        ok,
        f"slow: state {slow.get('state')!r}, text {slow.get('text')!r}, first word {slow.get('first_word_ms')} ms; "
        f"stall: state {stall.get('state')!r}, error {stall.get('error')!r}, {gap} ms after its first word",
    )


def m5():
    with kit.FakeModel("bad-sse") as fake:
        out = probe("openai", fake.url)
    want = "The model server sent a reply Boltty cannot read (line 3)"
    ok = out.get("state") == "failed" and out.get("error") == want
    check("M5", ok, f"state {out.get('state')!r}, error {out.get('error')!r} (want {want!r})")


def m6():
    with kit.FakeModel("huge") as fake:
        out = probe("openai", fake.url, timeout=30)
        posts = fake.log.completions()
        end = fake.log.wait_end(posts[0]["id"], 5) if posts else None
    size = len((out.get("text") or "").encode())
    ok = (
        out.get("state") == "cut"
        and 65536 - 3 <= size <= 65536
        and end is not None
        and end.get("outcome") == "disconnected"
        and end.get("sent_bytes", 1 << 30) < 1024 * 1024
    )
    check("M6", ok, f"state {out.get('state')!r}, {size} bytes of text; the fake's end line {end!r}")


def m7():
    wrong = []
    cases = (
        ("http-401", ["--name", "cloud-large"], "cloud-large refused the key (401): change it in Accounts & models"),
        ("http-404", [], None),
        ("http-500", [], "The model server failed (500)"),
    )
    for scenario, options, want in cases:
        with kit.FakeModel(scenario) as fake:
            want = want or f"Model {MODEL} was not found at {fake.url}"
            out = probe("openai", fake.url, *options)
        if out.get("state") != "failed" or out.get("error") != want or out.get("text") != "":
            wrong.append(
                f"{scenario}: state {out.get('state')!r}, error {out.get('error')!r} (want {want!r}), "
                f"text {out.get('text')!r}"
            )
    check("M7", not wrong, "; ".join(wrong))


def m8():
    with kit.FakeModel("slow") as fake:
        out = probe("openai", fake.url, "--cancel-after-ms", "3500")
        posts = fake.log.completions()
        end = fake.log.wait_end(posts[0]["id"], 3) if posts else None
    called, returned = out.get("cancel_called_at"), out.get("returned_at")
    back = returned - called if called and returned else None
    gone = end.get("disconnect_t") - called if called and end and end.get("disconnect_t") else None
    ok = (
        out.get("state") == "cancelled"
        and back is not None
        and back <= 0.2
        and end is not None
        and end.get("outcome") == "disconnected"
        and gone is not None
        and -0.05 <= gone <= 0.3
    )
    check(
        "M8",
        ok,
        f"state {out.get('state')!r}, returned {back} s after cancel, the fake saw the disconnect {gone} s after; "
        f"end {end!r}",
    )


def m9():
    script = ENGINE_CHECK.read_text(encoding="utf-8")
    listed = re.search(r"^ENGINE_CRATES=\(([^)]*)\)", script, re.MULTILINE)
    if not listed or "boltty-model" not in listed.group(1).split():
        check("M9", False, "check_engine_free.sh does not list boltty-model in ENGINE_CRATES")
        return
    if FAULT == "gpl-lock":
        run = subprocess.run(
            [sys.executable, str(LICENCES), "--tree-file", str(FIXTURES / "tree-model-gpl.txt")],
            capture_output=True,
            text=True,
            check=False,
        )
        check("M9", run.returncode == 0, run.stdout.strip()[-200:])
        return
    command = ["bash", str(ENGINE_CHECK)] + (["--fault", "boltty-model"] if FAULT == "boltty-model" else [])
    engine = subprocess.run(command, capture_output=True, text=True, cwd=REPO, check=False)
    lines = (engine.stdout + engine.stderr).strip().splitlines()
    engine_ok = engine.returncode == 0 and any(line.startswith("ok:") for line in lines)
    good = subprocess.run(
        [sys.executable, str(LICENCES), "--tree-file", str(FIXTURES / "tree-model-good.txt")],
        capture_output=True,
        text=True,
        check=False,
    )
    real = subprocess.run(
        [sys.executable, str(LICENCES), "--crate", "boltty-model"],
        capture_output=True,
        text=True,
        cwd=REPO,
        check=False,
    )
    ok = engine_ok and good.returncode == 0 and real.returncode == 0 and real.stdout.startswith("ok: licences ")
    check(
        "M9",
        ok,
        f"engine-free exit {engine.returncode}: {lines[-2:]}; fixture: {good.stdout.strip()[-150:]}; "
        f"boltty-model: {real.stdout.strip()[-200:]}",
    )


# M10 and up: boltty-model's own HTTP/1.1 client (httparse for the head, its own body framing, rustls).
UNREADABLE = "The model server sent a reply Boltty cannot read ({})"
FRAMING = {
    "big-headers": UNREADABLE.format("headers over 64 KiB"),
    "many-headers": UNREADABLE.format("more than 100 headers"),
    "chunk-size-long": UNREADABLE.format("chunk size line too long"),
    "chunk-overflow": UNREADABLE.format("chunk too large"),
    "bad-chunk-end": UNREADABLE.format("bad chunk end"),
    "short-body": "The model server's reply ended early",
    "huge-length": UNREADABLE.format("bad Content-Length"),
    "no-status": UNREADABLE.format("no status line"),
}
FAR_HOST = "10.255.255.1"  # not loopback, and nothing answers there: a client that tried to connect would wait


def refused(scenarios, number):
    wrong = []
    with kit.FakeModel("propose") as fake:
        for scenario in scenarios:
            fake.set_scenario(scenario)
            out = probe("openai", fake.url)
            want = FRAMING[scenario]
            if out.get("state") != "failed" or out.get("error") != want or out.get("text") != "":
                wrong.append(f"{scenario}: state {out.get('state')!r}, error {out.get('error')!r} (want {want!r})")
    check(number, not wrong, "; ".join(wrong))


def m10():
    refused(("big-headers", "many-headers"), "M10")


def m11():
    refused(("chunk-size-long", "chunk-overflow", "bad-chunk-end", "short-body"), "M11")


def m12():
    refused(("huge-length",), "M12")


def m13():
    with kit.FakeModel("no-status") as fake:
        bare = probe("openai", fake.url)
        fake.set_scenario("http10")
        old = probe("openai", fake.url)
    want = FRAMING["no-status"]
    ok = (
        bare.get("state") == "failed"
        and bare.get("error") == want
        and old.get("state") == "done"
        and old.get("text") == PROPOSE_TEXT
    )
    check(
        "M13",
        ok,
        f"no status line: {bare.get('state')!r} {bare.get('error')!r}; HTTP/1.0 with close: {old.get('state')!r} "
        f"{old.get('text')!r} {old.get('error')!r}",
    )


def m14():
    url = f"http://{FAR_HOST}:9/v1"
    cloud = ["--kind", "cloud", "--name", "cloud-large", "--key", kit.FIXTURE_KEY]
    started = time.monotonic()
    out = probe("openai", url, *cloud, "--connect-timeout-s", "5", timeout=10)
    took = time.monotonic() - started
    want = "cloud-large sends its key only over https: change its endpoint to https:// in Accounts & models"
    with kit.FakeModel("echo") as fake:
        near = probe("openai", fake.url, *cloud)
        posts = fake.log.completions()
        auth = {k.lower(): v for k, v in (posts[0]["headers"] if posts else {}).items()}.get("authorization")
    ok = (
        out.get("state") == "failed"
        and out.get("error") == want
        and took < 1.0
        and near.get("state") == "done"
        and auth == f"Bearer {kit.FIXTURE_KEY}"
    )
    check(
        "M14",
        ok,
        f"http://{FAR_HOST}: {out.get('state')!r} {out.get('error')!r} after {took:.2f} s (want {want!r} at once); "
        f"loopback control: {near.get('state')!r}, key sent {auth == f'Bearer {kit.FIXTURE_KEY}'}",
    )


def m15():
    with kit.FakeModel("propose", tls=True) as fake:
        out = probe("openai", fake.url, timeout=10)
        served = fake.log.requests()
        refused_tls = [x for x in fake.log.lines() if x.get("event") == "tls_failed"]
    want = f"The model server's certificate is not trusted ({fake.url})"
    ok = out.get("state") == "failed" and out.get("error") == want and out.get("text") == "" and not served
    check(
        "M15",
        ok,
        f"state {out.get('state')!r}, error {out.get('error')!r} (want {want!r}), text {out.get('text')!r}; the fake "
        f"served {len(served)} requests, refused {len(refused_tls)} handshakes",
    )


CHECKS = {
    "M1": m1,
    "M2": m2,
    "M3": m3,
    "M4": m4,
    "M5": m5,
    "M6": m6,
    "M7": m7,
    "M8": m8,
    "M9": m9,
    "M10": m10,
    "M11": m11,
    "M12": m12,
    "M13": m13,
    "M14": m14,
    "M15": m15,
}


def main():
    if FAULT is not None and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    chosen = [ONLY] if ONLY else list(CHECKS)
    for number in chosen:
        try:
            CHECKS[number]()
        except (ProbeError, kit.Fail, KeyError, IndexError, TypeError, ValueError, OSError) as error:
            if number not in results:
                check(number, False, str(error))
    passed = all(results.get(number) for number in chosen)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
