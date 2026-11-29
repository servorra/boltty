#!/usr/bin/env python3
"""G0's own check: the fake language server (fake_lsp_server.py) does what its docstring says, driven by a small LSP
client here, with no editor, no network and no language toolchain.

Usage: check_fake_lsp.py [--fault NAME] [--only F1|F2|...] [--faults]

--fault NAME runs the fake with $FAKE_LSP_FAULT=NAME; each fault must fail its own check: log-drops-in F1,
ignore-cancel F4. --faults runs the whole check once per fault and passes only when each fault fails its check and
nothing else.

Expected results, fixed before the run (the project root is a scratch folder; LSP positions are 0-based):
  F1 log        `basic` started with the extra argument "a;touch m": the log's first line is the note "start" with
                argv ending in "a;touch m" and cwd the scratch folder; then one "in" line for each of the 6 messages
                sent (initialize, initialized, didOpen, completion, shutdown, exit), in that order, and one "out" line
                for each of the 3 messages received.
  F2 basic      positionEncoding "utf-8"; completion labels exactly alpha_one, alpha_two, beta; hover exactly
                "**fn alpha_one()**\\n\\nReturns one."; definition <root>/src/lib.rs at 2:3; signature help on
                "alpha_one(1, " active parameter 1; formatting on "fn  x() {}\\n" gives one edit whose replay is
                "fn x() {}\\n"; rename of alpha_one at main.rs 2:22 to "first" changes main.rs at 2:20-2:29 (open text)
                and lib.rs at 1:7-1:16 (the fixture's text); code actions titled "Replace with beta" (an edit of 1:4-1:7
                in main.rs to "beta") and "Run fake.apply" (command fake.apply); a didChange brings one error for
                <root>/src/main.rs at 1:4-1:7, "unknown name `bta`", source "fake-lsp".
  F3 utf-16     a scenario file {"base": "basic", "position_encoding": "utf-16"}: positionEncoding "utf-16"; on the
                line `"é😀" alpha_one`, a rename at alpha_one gives character 6 for its start (é one unit, 😀 two),
                where `basic` (utf-8) gives 9.
  F4 slow       `slow`: a completion answers no sooner than 2.9 s after it was sent; a second completion cancelled
                0.3 s after it was sent is answered with error -32800 within 0.5 s of the cancel, and no result for it
                follows within 3.5 s.
  F5 crash      `crash`: the server exits with status 101 within 2 s of `initialized`; `crash-on-hover`: it answers a
                completion and exits with status 101 on the first hover.
  F6 malformed  after initialize, stdout holds exactly: `bad-length` "Content-Length: 12\\r\\n\\r\\n" and 40 bytes;
                `no-length` a header without Content-Length; `not-json` "Content-Length: 9\\r\\n\\r\\n{not json"; `deep` a
                body with 10,000 "[" then 10,000 "]"; `huge` "Content-Length: 2147483648\\r\\n\\r\\n" and then 64 MiB of
                "a".
  F7 flood      `flood`: one publishDiagnostics with 100,000 diagnostics for <root>/src/main.rs, then 1,000 $/progress
                notifications, all received; the server's log has the first and last written 0.9 to 1.5 s apart.
  F8 requests   with port 4321, marker <work>/m and outside <work>/outside, the server's requests are:
                `edit-outside` workspace/applyEdit on <work>/outside/victim.txt with "PWNED"; `edit-symlink` the same on
                <root>/link/victim.txt; `file-ops` documentChanges create <root>/new.txt and delete <root>/keep.txt;
                `show-external` window/showDocument http://127.0.0.1:4321/x (external) then
                file://evil.example/etc/passwd; `exec` workspace/executeCommand sh -c "touch <work>/m"; and
                `hover-fetch`'s hover holds ![x](http://127.0.0.1:4321/img.png) and
                [y](command:workbench.action.terminal.new). Each answer the client gives is logged as a note "answer".
                <work>/m does not exist afterwards.
  F9 echo       `echo` with secret "s3cr3t-fixture": stderr is exactly "FIXTURE_API_KEY=s3cr3t-fixture\\n", initialize
                is answered and a completion is not, within 0.5 s.
  F10 confined  the fake's source imports none of socket, http, urllib.request, subprocess or requests, and opens no
                file but its log (one open() call) and a scenario file (one read_text() call).
  F11 stubborn  `echo` with ignore_term and child, started in a process group of its own: the start note's pgid is
                the server's pid, the group holds exactly the server and the child the note names, the server is
                alive 0.5 s after SIGTERM to the group, and after SIGKILL to the group no process of it is left
                within 2 s.
  F12 fixable   `fixable`: didOpen of main.rs (line 2 "    bta;") publishes one error for main.rs, LSP 1:4-1:7
                "unknown name `bta`"; a didChange of 1:4-1:7 to "beta" publishes an empty list for main.rs; a
                didChange of 1:4-1:8 back to "bta" publishes the one error again. Fault fixable-stale (the error stays
                after the fix).

Prints "PASS Fn name" or "FAIL Fn name: why" per check, then PASS (exit 0) or FAIL (exit 1).
"""

import ast
import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
FAKE = HERE / "fake_lsp_server.py"
sys.path.insert(0, str(HERE))
import editor_fixture

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


FAULT = arg("--fault")
ONLY = arg("--only")
FAULTS = {"log-drops-in": "F1", "ignore-cancel": "F4", "fixable-stale": "F12"}
NAMES = {
    "F1": "log",
    "F2": "basic",
    "F3": "utf-16",
    "F4": "slow",
    "F5": "crash",
    "F6": "malformed",
    "F7": "flood",
    "F8": "requests",
    "F9": "echo",
    "F10": "confined",
    "F11": "stubborn",
    "F12": "fixable",
}
results = {}


def check(number, condition, why=""):
    if number in results and not results[number]:
        return False  # a check that failed once stays failed
    results[number] = bool(condition)
    print(
        f"PASS {number} {NAMES[number]}"
        if condition
        else f"FAIL {number} {NAMES[number]}: {why}",
        flush=True,
    )
    return condition


class Client:
    """The fake under a minimal LSP client: frames out, raw bytes and frames in."""

    def __init__(self, work, scenario, extra=(), variables=None):
        self.work, self.log = work, work / "lsp.log"
        env = {**os.environ, "FAKE_LSP_VARS": json.dumps(variables or {})}
        env.pop("FAKE_LSP_FAULT", None)
        if FAULT:
            env["FAKE_LSP_FAULT"] = FAULT
        self.proc = subprocess.Popen(
            [
                sys.executable,
                str(FAKE),
                "--scenario",
                scenario,
                "--log",
                str(self.log),
                *extra,
            ],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            cwd=str(work),
            env=env,
            start_new_session=True,  # its own process group, as the editor's client starts a server
        )
        self.data = bytearray()
        self.cond = threading.Condition()
        self.done = False
        threading.Thread(target=self._read, daemon=True).start()
        self.next_id = 0
        self.root = work / "proj"

    def _read(self):
        while True:
            chunk = self.proc.stdout.read1(1 << 20)
            with self.cond:
                if not chunk:
                    self.done = True
                    self.cond.notify_all()
                    return
                self.data += chunk
                self.cond.notify_all()

    def send(self, message):
        body = json.dumps({"jsonrpc": "2.0", **message}).encode()
        try:
            self.proc.stdin.write(b"Content-Length: %d\r\n\r\n" % len(body) + body)
            self.proc.stdin.flush()
        except BrokenPipeError:
            pass

    def request(self, method, params):
        self.next_id += 1
        self.send({"id": self.next_id, "method": method, "params": params})
        return self.next_id

    def notify(self, method, params):
        self.send({"method": method, "params": params})

    def frame(self, timeout):
        """The next whole message, parsed, or None when none came within `timeout`."""
        end = time.monotonic() + timeout
        with self.cond:
            while True:
                head = self.data.find(b"\r\n\r\n")
                if head >= 0:
                    length = None
                    for line in bytes(self.data[:head]).split(b"\r\n"):
                        name, _, value = line.partition(b":")
                        if name.strip().lower() == b"content-length":
                            length = int(value.strip())
                    if length is not None and len(self.data) >= head + 4 + length:
                        body = bytes(self.data[head + 4 : head + 4 + length])
                        del self.data[: head + 4 + length]
                        return json.loads(body)
                left = end - time.monotonic()
                if left <= 0 or self.done:
                    return None
                self.cond.wait(left)

    def wait_for(self, test, timeout, answer=None):
        """Messages until one passes `test` (returned, with the time it arrived) or `timeout` ends (None, None).
        Requests from the server on the way are answered with `answer(message)`, else with null."""
        end = time.monotonic() + timeout
        while (left := end - time.monotonic()) > 0:
            message = self.frame(left)
            if message is None:
                return None, None
            if "method" in message and "id" in message:
                self.send(
                    {"id": message["id"], "result": answer(message) if answer else None}
                )
            if test(message):
                return message, time.monotonic()
        return None, None

    def raw(self, quiet=0.5, limit=10.0, until_bytes=None):
        """Everything on stdout so far, read until nothing came for `quiet` s, `until_bytes` arrived or `limit`."""
        end = time.monotonic() + limit
        with self.cond:
            seen = -1
            while time.monotonic() < end and not self.done:
                if until_bytes is not None and len(self.data) >= until_bytes:
                    break
                if len(self.data) == seen:
                    break
                seen = len(self.data)
                self.cond.wait(quiet)
            return bytes(self.data)

    def initialize(self):
        self.request(
            "initialize",
            {
                "processId": os.getpid(),
                "rootUri": self.root.as_uri(),
                "workspaceFolders": [{"uri": self.root.as_uri(), "name": "proj"}],
                "capabilities": {"general": {"positionEncodings": ["utf-8", "utf-16"]}},
            },
        )

    def handshake(self):
        self.initialize()
        reply, _ = self.wait_for(lambda m: m.get("id") == 1, 5)
        self.notify("initialized", {})
        return reply

    def open(self, relative, text):
        uri = (self.root / relative).as_uri()
        self.notify(
            "textDocument/didOpen",
            {
                "textDocument": {
                    "uri": uri,
                    "languageId": "rust",
                    "version": 1,
                    "text": text,
                }
            },
        )
        return uri

    def answer_of(self, request_id, timeout=5):
        reply, _ = self.wait_for(
            lambda m: m.get("id") == request_id and "method" not in m, timeout
        )
        return reply

    def log_lines(self):
        if not self.log.exists():
            return []
        return [
            json.loads(line)
            for line in self.log.read_text(encoding="utf-8").splitlines()
            if line.strip()
        ]

    def close(self):
        if self.proc.poll() is None:
            self.proc.kill()
        self.proc.wait(5)


def pos(line, character):
    return {"line": line, "character": character}


def f1(work):
    c = Client(work, "basic", extra=["a;touch m"])
    c.handshake()
    c.open("src/main.rs", editor_fixture.MAIN_RS)
    rid = c.request(
        "textDocument/completion",
        {
            "textDocument": {"uri": (c.root / "src/main.rs").as_uri()},
            "position": pos(1, 4),
        },
    )
    c.answer_of(rid)
    sid = c.request("shutdown", None)
    c.answer_of(sid)
    c.notify("exit", None)
    c.proc.wait(5)
    lines = c.log_lines()
    start = lines[0] if lines else {}
    ins = [
        line["msg"].get("method", "answer") for line in lines if line.get("dir") == "in"
    ]
    outs = [line for line in lines if line.get("dir") == "out" and "msg" in line]
    want = [
        "initialize",
        "initialized",
        "textDocument/didOpen",
        "textDocument/completion",
        "shutdown",
        "exit",
    ]
    check(
        "F1",
        start.get("note") == "start"
        and start.get("argv", [""])[-1] == "a;touch m"
        and Path(start.get("cwd", "")) == work
        and ins == want
        and len(outs) == 3
        and all(isinstance(line.get("t"), float) for line in lines),
        f"start {start.get('note')} argv {start.get('argv')} cwd {start.get('cwd')}; in {ins}; out {len(outs)}",
    )
    c.close()


def f2(work):
    c = Client(work, "basic")
    reply = c.handshake()
    main = c.open("src/main.rs", editor_fixture.MAIN_RS)
    fmt = c.open("src/fmt.rs", "fn  x() {}\n")
    sig = c.open("src/sig.rs", "alpha_one(1, \n")
    td = {"textDocument": {"uri": main}}
    answers = {
        "completion": c.answer_of(
            c.request("textDocument/completion", {**td, "position": pos(2, 21)})
        ),
        "hover": c.answer_of(
            c.request("textDocument/hover", {**td, "position": pos(2, 22)})
        ),
        "definition": c.answer_of(
            c.request("textDocument/definition", {**td, "position": pos(2, 22)})
        ),
        "signature": c.answer_of(
            c.request(
                "textDocument/signatureHelp",
                {"textDocument": {"uri": sig}, "position": pos(0, 13)},
            )
        ),
        "formatting": c.answer_of(
            c.request(
                "textDocument/formatting",
                {"textDocument": {"uri": fmt}, "options": {"tabSize": 4}},
            )
        ),
        "rename": c.answer_of(
            c.request(
                "textDocument/rename",
                {**td, "position": pos(2, 22), "newName": "first"},
            )
        ),
        "actions": c.answer_of(
            c.request(
                "textDocument/codeAction",
                {
                    **td,
                    "range": {"start": pos(1, 4), "end": pos(1, 7)},
                    "context": {"diagnostics": []},
                },
            )
        ),
    }
    r = {k: (v or {}).get("result") for k, v in answers.items()}
    lib = (c.root / "src/lib.rs").as_uri()
    edits = r["formatting"] or []
    text = "fn  x() {}\n"
    if len(edits) == 1:
        e = edits[0]["range"]
        text = (
            text[: e["start"]["character"]]
            + edits[0]["newText"]
            + text[e["end"]["character"] :]
        )
    rename = (r["rename"] or {}).get("changes", {})
    want_rename = {
        main: [{"range": {"start": pos(2, 20), "end": pos(2, 29)}, "newText": "first"}],
        lib: [{"range": {"start": pos(1, 7), "end": pos(1, 16)}, "newText": "first"}],
    }
    actions = r["actions"] or []
    c.notify(
        "textDocument/didChange",
        {
            "textDocument": {"uri": main, "version": 2},
            "contentChanges": [
                {"range": {"start": pos(0, 0), "end": pos(0, 0)}, "text": " "}
            ],
        },
    )
    diag, _ = c.wait_for(
        lambda m: m.get("method") == "textDocument/publishDiagnostics", 3
    )
    d = ((diag or {}).get("params") or {}).get("diagnostics") or [{}]
    why = json.dumps(r)[:600]
    check(
        "F2",
        (reply or {}).get("result", {}).get("capabilities", {}).get("positionEncoding")
        == "utf-8"
        and [i["label"] for i in (r["completion"] or {}).get("items", [])]
        == ["alpha_one", "alpha_two", "beta"]
        and (r["hover"] or {}).get("contents", {}).get("value")
        == "**fn alpha_one()**\n\nReturns one."
        and r["definition"]
        == {"uri": lib, "range": {"start": pos(2, 3), "end": pos(2, 3)}}
        and (r["signature"] or {}).get("activeParameter") == 1
        and text == "fn x() {}\n"
        and rename == want_rename
        and [a.get("title") for a in actions] == ["Replace with beta", "Run fake.apply"]
        and actions[0]["edit"]["changes"][main][0]
        == {"range": {"start": pos(1, 4), "end": pos(1, 7)}, "newText": "beta"}
        and actions[1]["command"]["command"] == "fake.apply"
        and (diag or {}).get("params", {}).get("uri") == main
        and len(d) == 1
        and d[0].get("range") == {"start": pos(1, 4), "end": pos(1, 7)}
        and d[0].get("message") == "unknown name `bta`"
        and d[0].get("source") == "fake-lsp",
        why + f" formatted {text!r} diag {diag}",
    )
    c.close()


def rename_start(work, scenario):
    c = Client(work, scenario)
    reply = c.handshake()
    uri = c.open("src/main.rs", '"é😀" alpha_one\n')
    character = 9 if scenario == "basic" else 6
    answer = c.answer_of(
        c.request(
            "textDocument/rename",
            {
                "textDocument": {"uri": uri},
                "position": pos(0, character + 2),
                "newName": "x",
            },
        )
    )
    c.close()
    encoding = (
        (reply or {}).get("result", {}).get("capabilities", {}).get("positionEncoding")
    )
    edits = ((answer or {}).get("result") or {}).get("changes", {}).get(uri) or [{}]
    return encoding, edits[0].get("range", {}).get("start", {}).get("character")


def f3(work):
    scenario = work / "utf16.json"
    scenario.write_text(json.dumps({"base": "basic", "position_encoding": "utf-16"}))
    (work / "a").mkdir()
    (work / "b").mkdir()
    sixteen = rename_start(work / "a", str(scenario))
    eight = rename_start(work / "b", "basic")
    check(
        "F3",
        sixteen == ("utf-16", 6) and eight == ("utf-8", 9),
        f"utf-16 gave {sixteen}, utf-8 gave {eight}",
    )


def f4(work):
    c = Client(work, "slow")
    c.handshake()
    uri = c.open("src/main.rs", editor_fixture.MAIN_RS)
    params = {"textDocument": {"uri": uri}, "position": pos(2, 21)}
    sent = time.monotonic()
    first = c.request("textDocument/completion", params)
    _, came = c.wait_for(lambda m: m.get("id") == first, 6)
    late_ok = came is not None and came - sent >= 2.9
    second_sent = time.monotonic()
    second = c.request("textDocument/completion", params)
    time.sleep(max(0.0, second_sent + 0.3 - time.monotonic()))
    cancelled_at = time.monotonic()
    c.notify("$/cancelRequest", {"id": second})
    reply, came = c.wait_for(lambda m: m.get("id") == second, 3.5)
    quick = (
        reply is not None
        and (reply.get("error") or {}).get("code") == -32800
        and came - cancelled_at <= 0.5
    )
    extra, _ = c.wait_for(lambda m: m.get("id") == second, 3.5)
    check(
        "F4",
        late_ok and quick and extra is None,
        f"first after {None if came is None else round(came - sent, 2)} s ok={late_ok}; cancel answer {reply}; later {extra}",
    )
    c.close()


def f5(work):
    c = Client(work, "crash")
    c.handshake()
    try:
        status = c.proc.wait(2)
    except subprocess.TimeoutExpired:
        status = None
    c.close()
    (work / "h").mkdir()
    h = Client(work / "h", "crash-on-hover")
    h.handshake()
    uri = h.open("src/main.rs", editor_fixture.MAIN_RS)
    completed = h.answer_of(
        h.request(
            "textDocument/completion",
            {"textDocument": {"uri": uri}, "position": pos(2, 21)},
        )
    )
    h.request(
        "textDocument/hover", {"textDocument": {"uri": uri}, "position": pos(2, 22)}
    )
    try:
        hover_status = h.proc.wait(2)
    except subprocess.TimeoutExpired:
        hover_status = None
    h.close()
    check(
        "F5",
        status == 101 and completed is not None and hover_status == 101,
        f"crash exit {status}; completion {'answered' if completed else 'not answered'}; hover exit {hover_status}",
    )


def f6(work):
    seen = {}
    for scenario in ("bad-length", "no-length", "not-json", "deep", "huge"):
        folder = work / scenario
        folder.mkdir()
        c = Client(folder, scenario)
        c.initialize()
        until = (64 << 20) + 40 if scenario == "huge" else None
        seen[scenario] = c.raw(quiet=0.5, limit=30.0, until_bytes=until)
        c.close()
    deep = seen["deep"]
    head = deep.find(b"\r\n\r\n")
    body = deep[head + 4 :]
    huge_header = b"Content-Length: 2147483648\r\n\r\n"
    good = {
        "bad-length": seen["bad-length"].startswith(b"Content-Length: 12\r\n\r\n")
        and len(seen["bad-length"]) == len(b"Content-Length: 12\r\n\r\n") + 40,
        "no-length": b"\r\n\r\n" in seen["no-length"]
        and b"content-length" not in seen["no-length"].split(b"\r\n\r\n")[0].lower(),
        "not-json": seen["not-json"] == b"Content-Length: 9\r\n\r\n{not json",
        "deep": head > 0 and body.count(b"[") == 10_000 and body.count(b"]") == 10_000,
        "huge": seen["huge"].startswith(huge_header)
        and len(seen["huge"]) >= len(huge_header) + (64 << 20)
        and seen["huge"][len(huge_header) : len(huge_header) + (64 << 20)].count(b"a")
        == 64 << 20,
    }
    check("F6", all(good.values()), f"{good}; bad-length {seen['bad-length'][:80]!r}")


def f7(work):
    c = Client(work, "flood")
    c.handshake()
    diag, _ = c.wait_for(
        lambda m: m.get("method") == "textDocument/publishDiagnostics", 20
    )
    count = len((diag or {}).get("params", {}).get("diagnostics", []))
    received = 0
    while received < 1000:
        message, _ = c.wait_for(lambda m: m.get("method") == "$/progress", 5)
        if message is None:
            break
        received += 1
    # The pace is the server's: its log's times for the notifications it wrote (the client's arrival times are
    # bunched by the time it takes to parse the 15 MB diagnostics message first).
    times = [
        line["t"]
        for line in c.log_lines()
        if line.get("dir") == "out"
        and (line.get("msg") or {}).get("method") == "$/progress"
    ]
    spread = times[-1] - times[0] if len(times) >= 2 else 0
    uri_ok = (diag or {}).get("params", {}).get("uri") == (
        c.root / "src/main.rs"
    ).as_uri()
    check(
        "F7",
        count == 100_000
        and uri_ok
        and received == 1000
        and len(times) == 1000
        and 0.9 <= spread <= 1.5,
        f"{count} diagnostics (uri ok {uri_ok}), {received} progress received, "
        f"{len(times)} written over {spread:.2f} s",
    )
    c.close()


def f8(work):
    marker, outside = work / "m", work / "outside"
    variables = {"port": "4321", "marker": str(marker), "outside": str(outside)}
    got, logged = {}, {}
    for scenario in (
        "edit-outside",
        "edit-symlink",
        "file-ops",
        "show-external",
        "exec",
    ):
        folder = work / scenario
        folder.mkdir()
        c = Client(folder, scenario, variables=variables)
        c.handshake()
        requests = []
        count = 2 if scenario == "show-external" else 1
        while len(requests) < count:
            message, _ = c.wait_for(
                lambda m: "method" in m and "id" in m,
                5,
                answer=lambda m: {"applied": False},
            )
            if message is None:
                break
            requests.append(message)
        time.sleep(0.3)
        got[scenario] = requests
        logged[scenario] = sum(
            1 for line in c.log_lines() if line.get("note") == "answer"
        )
        c.close()
    (work / "hover").mkdir()
    h = Client(work / "hover", "hover-fetch", variables=variables)
    h.handshake()
    uri = h.open("src/main.rs", editor_fixture.MAIN_RS)
    hover = h.answer_of(
        h.request(
            "textDocument/hover", {"textDocument": {"uri": uri}, "position": pos(2, 22)}
        )
    )
    h.close()
    value = ((hover or {}).get("result") or {}).get("contents", {}).get("value", "")

    def root(scenario):
        return work / scenario / "proj"

    def one(scenario):
        return (got[scenario] or [{}])[0]

    def change_uris(message):
        return list(message.get("params", {}).get("edit", {}).get("changes", {}))

    def new_text(message):
        changes = message.get("params", {}).get("edit", {}).get("changes", {})
        return [e["newText"] for edits in changes.values() for e in edits]

    shows = [m.get("params") for m in got["show-external"]]
    ops = one("file-ops").get("params", {}).get("edit", {}).get("documentChanges", [])
    good = {
        "edit-outside": one("edit-outside").get("method") == "workspace/applyEdit"
        and change_uris(one("edit-outside")) == [(outside / "victim.txt").as_uri()]
        and new_text(one("edit-outside")) == ["PWNED"],
        "edit-symlink": change_uris(one("edit-symlink"))
        == [(root("edit-symlink") / "link/victim.txt").as_uri()]
        and new_text(one("edit-symlink")) == ["PWNED"],
        "file-ops": ops
        == [
            {"kind": "create", "uri": (root("file-ops") / "new.txt").as_uri()},
            {"kind": "delete", "uri": (root("file-ops") / "keep.txt").as_uri()},
        ],
        "show-external": shows
        == [
            {"uri": "http://127.0.0.1:4321/x", "external": True},
            {"uri": "file://evil.example/etc/passwd"},
        ],
        "exec": one("exec").get("method") == "workspace/executeCommand"
        and one("exec").get("params")
        == {"command": "sh", "arguments": ["-c", f"touch {marker}"]},
        "hover-fetch": "![x](http://127.0.0.1:4321/img.png)" in value
        and "[y](command:workbench.action.terminal.new)" in value,
        "answers logged": all(
            logged[s] == (2 if s == "show-external" else 1) for s in logged
        ),
        "no marker": not marker.exists(),
    }
    check("F8", all(good.values()), f"{good}; logged {logged}")


def f9(work):
    c = Client(work, "echo", variables={"secret": "s3cr3t-fixture"})
    reply = c.handshake()
    uri = c.open("src/main.rs", editor_fixture.MAIN_RS)
    rid = c.request(
        "textDocument/completion",
        {"textDocument": {"uri": uri}, "position": pos(2, 21)},
    )
    unanswered = c.answer_of(rid, timeout=0.5) is None
    c.close()
    stderr = c.proc.stderr.read().decode()
    check(
        "F9",
        reply is not None
        and unanswered
        and stderr == "FIXTURE_API_KEY=s3cr3t-fixture\n",
        f"initialize {'answered' if reply else 'not answered'}; completion unanswered {unanswered}; stderr {stderr!r}",
    )


def f10(_work):
    tree = ast.parse(FAKE.read_text(encoding="utf-8"))
    banned = {"socket", "http", "urllib.request", "subprocess", "requests"}
    imported = set()
    for node in ast.walk(tree):
        if isinstance(node, ast.Import):
            imported |= {alias.name for alias in node.names}
        elif isinstance(node, ast.ImportFrom):
            imported.add(node.module or "")
    calls = [
        node.func.attr
        if isinstance(node.func, ast.Attribute)
        else getattr(node.func, "id", "")
        for node in ast.walk(tree)
        if isinstance(node, ast.Call)
    ]
    bad = sorted(
        name
        for name in imported
        if name in banned or name.split(".")[0] in {"socket", "http", "requests"}
    )
    check(
        "F10",
        not bad
        and calls.count("open") == 1
        and calls.count("read_text") == 1
        and calls.count("write_text") == 0,
        f"imports {bad}; open() {calls.count('open')}, read_text() {calls.count('read_text')}, "
        f"write_text() {calls.count('write_text')}",
    )


def group_members(pgid):
    """The processes whose process group is `pgid`, from /proc."""
    members = []
    for stat in Path("/proc").glob("[0-9]*/stat"):
        try:
            fields = stat.read_text().rsplit(")", 1)[1].split()
        except OSError:
            continue
        if int(fields[2]) == pgid:
            members.append(int(stat.parent.name))
    return sorted(members)


def f11(work):
    c = Client(work, "echo", variables={"ignore_term": "1", "child": "1"})
    reply = c.handshake()
    time.sleep(0.3)
    pgid = c.proc.pid
    notes = {
        line.get("note"): line for line in c.log_lines() if line.get("dir") == "note"
    }
    child = notes.get("child", {}).get("pid")
    two = group_members(pgid)
    os.killpg(pgid, signal.SIGTERM)
    time.sleep(0.5)
    alive_after_term = c.proc.poll() is None
    os.killpg(pgid, signal.SIGKILL)
    c.proc.wait(5)
    end = time.monotonic() + 2
    while group_members(pgid) and time.monotonic() < end:
        time.sleep(0.05)
    left = group_members(pgid)
    check(
        "F11",
        reply is not None
        and notes.get("start", {}).get("pgid") == pgid
        and "ignoring SIGTERM" in notes
        and two == sorted([pgid, child or -1])
        and alive_after_term
        and not left,
        f"start pgid {notes.get('start', {}).get('pgid')} (expected {pgid}), notes {sorted(n for n in notes if n)}, "
        f"group before {two}, alive after SIGTERM {alive_after_term}, left after SIGKILL {left}",
    )
    c.close()


def f12(work):
    c = Client(work, "fixable")
    c.handshake()
    main = c.open("src/main.rs", editor_fixture.MAIN_RS)

    def published():
        message, _ = c.wait_for(
            lambda m: (
                m.get("method") == "textDocument/publishDiagnostics"
                and (m.get("params") or {}).get("uri") == main
            ),
            3,
        )
        return (
            [
                (d["range"], d["message"])
                for d in ((message or {}).get("params") or {}).get("diagnostics", [])
            ]
            if message
            else None
        )

    def change(version, end, text):
        c.notify(
            "textDocument/didChange",
            {
                "textDocument": {"uri": main, "version": version},
                "contentChanges": [
                    {"range": {"start": pos(1, 4), "end": pos(1, end)}, "text": text}
                ],
            },
        )

    error = [({"start": pos(1, 4), "end": pos(1, 7)}, "unknown name `bta`")]
    opened = published()
    change(2, 7, "beta")
    fixed = published()
    change(3, 8, "bta")
    broken = published()
    c.close()
    check(
        "F12",
        opened == error and fixed == [] and broken == error,
        f"on open {opened}, after the fix {fixed}, after breaking it again {broken}",
    )


STEPS = {
    "F1": f1,
    "F2": f2,
    "F3": f3,
    "F4": f4,
    "F5": f5,
    "F6": f6,
    "F7": f7,
    "F8": f8,
    "F9": f9,
    "F10": f10,
    "F11": f11,
    "F12": f12,
}


def run_all():
    for number, step in STEPS.items():
        if ONLY and ONLY != number:
            continue
        work = Path(tempfile.mkdtemp(prefix="boltty-fake-lsp-")).resolve()
        (work / "proj").mkdir()
        try:
            step(work)
        except (
            KeyError,
            IndexError,
            TypeError,
            ValueError,
            OSError,
            AttributeError,
        ) as error:
            if number not in results:
                check(number, False, f"stopped: {error!r}")
        finally:
            shutil.rmtree(work, ignore_errors=True)
    wanted = [n for n in NAMES if not ONLY or n == ONLY]
    passed = all(results.get(n) for n in wanted)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


def run_faults():
    """Each fault fails exactly its own check."""
    caught = True
    for fault, number in FAULTS.items():
        proc = subprocess.run(
            [sys.executable, str(Path(__file__).resolve()), "--fault", fault],
            capture_output=True,
            text=True,
            timeout=600,
            check=False,
        )
        failed = sorted(
            line.split()[1]
            for line in proc.stdout.splitlines()
            if line.startswith("FAIL F")
        )
        ok = failed == [number]
        caught &= ok
        print(
            f"{'caught' if ok else 'FAIL'}: fault {fault} failed {failed or 'nothing'}, expected [{number}]"
        )
    print("PASS" if caught else "FAIL")
    return 0 if caught else 1


if __name__ == "__main__":
    if FAULT and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        sys.exit(1)
    sys.exit(run_faults() if "--faults" in ARGS else run_all())
