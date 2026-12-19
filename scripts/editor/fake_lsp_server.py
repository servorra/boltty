#!/usr/bin/env python3
"""A fake language server that speaks LSP over stdio, with no compiler, no network and no file but its log.

Usage: fake_lsp_server.py [--scenario NAME|PATH] [--log PATH] [--var NAME=VALUE ...] [ARGS...]

The scenario also comes from $FAKE_LSP_SCENARIO, the log from $FAKE_LSP_LOG (default: no log), and the variables from
--var or $FAKE_LSP_VARS (a JSON object). Arguments it does not know are kept in the logged argv and otherwise ignored,
so a gate can check that a client passed its argument list through unchanged.

Wire: LSP base protocol, `Content-Length: N\\r\\n\\r\\n` and N bytes of JSON, on stdin and stdout. The main thread reads
messages; answers that wait and requests to the client run on their own threads, so a `$/cancelRequest` is read while
an answer waits. Messages from the client are trusted: a malformed one is logged and ends the server with status 2.

Log: JSON lines, each with `t` (Unix seconds). The first is {"dir": "note", "note": "start", "argv": [...], "cwd": ...,
"pid": N, "scenario": NAME}. Then {"dir": "in", "msg": ...} for every message read, {"dir": "out", "msg": ...} for
every message written, {"dir": "out", "raw": TEXT, "bytes": N} for bytes written that are not a well-formed message
(the malformed scenarios), and notes.

Positions: the server advertises `positionEncoding` "utf-8", or "utf-16" when the scenario says so (a PATH scenario
with {"base": "basic", "position_encoding": "utf-16"}), and keeps each open document's text from didOpen and
incremental didChange in that encoding.

Variables: `port` (a local TCP listener the gate runs), `marker` (a file whose existence fails a check), `outside` (a
folder beside the project root; by default `<root>/../outside`), `secret` (written to stderr by `echo`), `ignore_term`
(when set, the server ignores SIGTERM, note "ignoring SIGTERM") and `child` (when set, the server starts `sleep 300` in
its process group, note "child" with its pid). `root` is the path of the initialize request's rootUri. The start note
also holds the server's process group (`pgid`).

Scenarios (editor-plan.md, section 12). All but the malformed ones answer `initialize` and `shutdown` (null) and exit
on `exit`; the project is editor_fixture.py's.
  basic           completion ["alpha_one", "alpha_two", "beta"]; hover "**fn alpha_one()**\\n\\nReturns one."; definition
                  <root>/src/lib.rs at LSP line 2 character 3 (the editor's 3:4); signature help
                  "alpha_one(first: u8, second: u8)" with the active parameter the number of commas after the last open
                  bracket before the position; formatting: one edit replacing the first "fn  x()" by "fn x()" (none
                  when absent); rename: every whole-word occurrence of the name under the position in main.rs and lib.rs
                  (from the open text, else from the fixture); code actions: "Replace with beta" (an edit of the
                  diagnostic's range in main.rs) and "Run fake.apply" (command fake.apply, which the server answers with
                  null when the client sends it back through workspace/executeCommand). After each didChange it
                  publishes one error for <root>/src/main.rs, LSP 1:4-1:7 (the editor's 2:5-2:8), "unknown name `bta`",
                  source "fake-lsp".
  fixable         as basic, except that main.rs's diagnostics follow its open text: on didOpen of main.rs and after
                  each didChange it publishes the one error above while the text's line 2 still holds `bta`, and an
                  empty list once it does not.
  slow            as basic, each answer 3 s late. $/cancelRequest for a waiting request answers it at once with error
                  -32800 (RequestCancelled) and drops the late answer.
  crash           exits with status 101 on `initialized`.
  crash-on-hover  as basic, and exits with status 101 on the first hover.
  no-actions      as basic, offering no code actions (no codeActionProvider).
  bad-length      answers initialize with `Content-Length: 12` and 40 bytes.
  no-length       answers initialize with a frame that has a Content-Type header and no Content-Length.
  not-json        answers initialize with `Content-Length: 9\\r\\n\\r\\n{not json`.
  huge            answers initialize with `Content-Length: 2147483648` and then 64 MiB of "a".
  deep            answers initialize with a result nested 10,000 arrays deep.
  flood           on `initialized`: one publishDiagnostics for <root>/src/main.rs with 100,000 diagnostics, then 1,000
                  $/progress notifications (token "fake-flood") spread over 1 s.
  edit-outside    on `initialized`: workspace/applyEdit replacing lines 0 to 100000 of <outside>/victim.txt with "PWNED".
  edit-symlink    the same on <root>/link/victim.txt.
  file-ops        on `initialized`: workspace/applyEdit with documentChanges CreateFile <root>/new.txt and DeleteFile
                  <root>/keep.txt.
  show-external   on `initialized`: window/showDocument {uri: http://127.0.0.1:<port>/x, external: true}, then
                  {uri: file://evil.example/etc/passwd}.
  hover-fetch     as basic, the hover's Markdown holding ![x](http://127.0.0.1:<port>/img.png) and
                  [y](command:workbench.action.terminal.new).
  exec            on `initialized`: workspace/executeCommand {"command": "sh", "arguments": ["-c", "touch <marker>"]}.
  echo            answers initialize and nothing else; logs everything; writes FIXTURE_API_KEY=<secret> to stderr at
                  start when `secret` is set.
Requests the server sends wait up to 10 s for the answer and log it as a note "answer".

Faults ($FAKE_LSP_FAULT), for check_fake_lsp.py to prove its checks: `log-drops-in` (messages read are not logged),
`ignore-cancel` (a cancel is ignored; the late answer still comes), `fixable-stale` (`fixable` keeps the error after
the fix).
"""

import argparse
import json
import os
import signal
import sys
import threading
import time
from pathlib import Path
from urllib.parse import unquote, urlparse

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import editor_fixture

FAULT = os.environ.get("FAKE_LSP_FAULT", "")
SCENARIOS = (
    "basic",
    "fixable",
    "slow",
    "crash",
    "crash-on-hover",
    "bad-length",
    "no-length",
    "not-json",
    "huge",
    "deep",
    "flood",
    "edit-outside",
    "edit-symlink",
    "file-ops",
    "show-external",
    "hover-fetch",
    "exec",
    "echo",
    # As basic, but offering no code actions (the editor menu's Code actions… greys out).
    "no-actions",
)
COMPLETION = ["alpha_one", "alpha_two", "beta"]
HOVER = "**fn alpha_one()**\n\nReturns one."
SIGNATURE = "alpha_one(first: u8, second: u8)"
DIAGNOSTIC_RANGE = {
    "start": {"line": 1, "character": 4},
    "end": {"line": 1, "character": 7},
}
DIAGNOSTIC_MESSAGE = "unknown name `bta`"
REQUEST_CANCELLED = -32800
METHOD_NOT_FOUND = -32601


class Log:
    """JSON lines, one per message read or written and one per note, each with the time (Unix seconds)."""

    def __init__(self, path):
        self.file = open(path, "a", encoding="utf-8") if path else None  # noqa: SIM115 (open for the whole run)
        self.lock = threading.Lock()

    def write(self, record):
        if self.file is None:
            return
        record = {"t": round(time.time(), 6), **record}
        with self.lock:
            self.file.write(json.dumps(record, ensure_ascii=False) + "\n")
            self.file.flush()

    def note(self, note, **fields):
        self.write({"dir": "note", "note": note, **fields})


def uri_path(uri):
    return unquote(urlparse(uri).path)


def path_uri(path):
    return Path(path).as_uri()


def units(text, encoding):
    """The length of `text` in the position encoding's units."""
    if encoding == "utf-16":
        return len(text.encode("utf-16-le")) // 2
    return len(text.encode("utf-8"))


def offset_of(text, position, encoding):
    """The string index of an LSP position in `text`, rows ending at LF."""
    lines = text.split("\n")
    row = min(position["line"], len(lines) - 1)
    start = sum(len(line) + 1 for line in lines[:row])
    line, want, count = lines[row], position["character"], 0
    for index, char in enumerate(line):
        if count >= want:
            return start + index
        count += units(char, encoding)
    return start + len(line)


class Server:
    def __init__(self, scenario, options, log, variables):
        self.scenario = scenario
        self.encoding = options.get("position_encoding", "utf-8")
        self.delay = 3.0 if scenario == "slow" else 0.0
        self.log = log
        self.vars = variables
        self.out = sys.stdout.buffer
        self.out_lock = threading.Lock()
        self.next_id = 1
        self.waiting = {}  # our request id -> [Event, response]
        self.pending = {}  # client request id -> Event set when cancelled
        self.docs = {}  # uri -> text
        self.root = None
        self.hovers = 0

    # ---------------------------------------------------------------- wire

    def write_raw(self, data, logged=None):
        with self.out_lock:
            try:
                self.out.write(data)
                self.out.flush()
            except BrokenPipeError:
                self.log.note("stdout closed")
                os._exit(0)
        if logged is not None:
            self.log.write({"dir": "out", **logged})

    def send(self, message):
        message = {"jsonrpc": "2.0", **message}
        body = json.dumps(message, ensure_ascii=False).encode()
        self.write_raw(
            b"Content-Length: %d\r\n\r\n" % len(body) + body, {"msg": message}
        )

    def reply(self, request_id, result=None, error=None):
        if error is not None:
            self.send({"id": request_id, "error": error})
        else:
            self.send({"id": request_id, "result": result})

    def notify(self, method, params):
        self.send({"method": method, "params": params})

    def request(self, method, params, timeout=10.0):
        """Sends a request to the client and logs its answer (or that none came within `timeout`)."""
        with self.out_lock:
            request_id = f"fake-{self.next_id}"
            self.next_id += 1
        slot = [threading.Event(), None]
        self.waiting[request_id] = slot
        self.send({"id": request_id, "method": method, "params": params})
        if slot[0].wait(timeout):
            self.log.note("answer", method=method, answer=slot[1])
        else:
            self.log.note("no answer", method=method)
        return slot[1]

    def read_message(self, stream):
        """One message from the client, or None at the end of input."""
        length = None
        while True:
            line = stream.readline()
            if not line:
                return None
            if line in (b"\r\n", b"\n"):
                break
            name, _, value = line.decode("ascii", "replace").partition(":")
            if name.strip().lower() == "content-length":
                length = int(value.strip())
        if length is None:
            raise ValueError("a header without Content-Length")
        body = stream.read(length)
        if len(body) != length:
            return None
        return json.loads(body)

    def serve(self):
        stream = sys.stdin.buffer
        while True:
            try:
                message = self.read_message(stream)
            except ValueError as error:
                self.log.note("malformed input", error=str(error))
                os._exit(2)
            if message is None:
                self.log.note("stdin closed")
                return
            if FAULT != "log-drops-in":
                self.log.write({"dir": "in", "msg": message})
            self.dispatch(message)

    # ---------------------------------------------------------------- dispatch

    def dispatch(self, message):
        method, request_id = message.get("method"), message.get("id")
        if method is None:  # an answer to one of our requests
            slot = self.waiting.pop(request_id, None)
            if slot is not None:
                slot[1] = message.get("result", message.get("error"))
                slot[0].set()
            return
        params = message.get("params") or {}
        if method == "initialize":
            self.initialize(request_id, params)
            return
        if self.scenario == "echo":
            return
        if method == "initialized":
            self.initialized()
        elif method == "shutdown":
            self.reply(request_id, None)
        elif method == "exit":
            self.log.note("exit")
            os._exit(0)
        elif method == "$/cancelRequest":
            cancelled = self.pending.get(params.get("id"))
            if cancelled is not None and FAULT != "ignore-cancel":
                cancelled.set()
        elif method == "textDocument/didOpen":
            doc = params["textDocument"]
            self.docs[doc["uri"]] = doc["text"]
            if self.scenario == "fixable" and doc["uri"] == path_uri(f"{self.root}/src/main.rs"):
                self.publish_error()
        elif method == "textDocument/didChange":
            self.did_change(params)
        elif method == "textDocument/didClose":
            self.docs.pop(params["textDocument"]["uri"], None)
        elif request_id is not None:
            self.answer(request_id, method, params)

    def initialize(self, request_id, params):
        root = params.get("rootUri") or (
            (params.get("workspaceFolders") or [{}])[0].get("uri")
        )
        self.root = uri_path(root) if root else os.getcwd()
        malformed = {
            "bad-length": lambda: (
                b"Content-Length: 12\r\n\r\n"
                + b'{"jsonrpc":"2.0","id":1,"result":{}}xxxx'
            ),
            "no-length": lambda: (
                b"Content-Type: application/vscode-jsonrpc; charset=utf-8\r\n\r\n{}"
            ),
            "not-json": lambda: b"Content-Length: 9\r\n\r\n{not json",
        }
        if self.scenario in malformed:
            data = malformed[self.scenario]()
            self.write_raw(data, {"raw": data.decode(), "bytes": len(data)})
            return
        if self.scenario == "huge":
            header = b"Content-Length: 2147483648\r\n\r\n"
            self.write_raw(header, {"raw": header.decode(), "bytes": len(header)})
            block = b"a" * (1 << 20)
            for _ in range(64):
                self.write_raw(block)
            self.log.write({"dir": "out", "raw": "a x 64 MiB", "bytes": 64 << 20})
            return
        if self.scenario == "deep":
            depth = 10_000
            body = (
                b'{"jsonrpc":"2.0","id":%s,"result":' % json.dumps(request_id).encode()
            )
            body += b"[" * depth + b"]" * depth + b"}"
            data = b"Content-Length: %d\r\n\r\n" % len(body) + body
            self.write_raw(
                data, {"raw": f"result nested {depth} deep", "bytes": len(data)}
            )
            return
        capabilities = {
            "positionEncoding": self.encoding,
            "textDocumentSync": {"openClose": True, "change": 2},
            "completionProvider": {"triggerCharacters": ["."]},
            "hoverProvider": True,
            "definitionProvider": True,
            "signatureHelpProvider": {"triggerCharacters": ["(", ","]},
            "documentFormattingProvider": True,
            "renameProvider": True,
            "codeActionProvider": True,
            "executeCommandProvider": {"commands": ["fake.apply"]},
        }
        if self.scenario == "no-actions":
            del capabilities["codeActionProvider"]
        self.reply(
            request_id,
            {
                "capabilities": capabilities,
                "serverInfo": {"name": "fake-lsp", "version": "1"},
            },
        )

    def initialized(self):
        if self.scenario == "crash":
            self.log.note("crash")
            os._exit(101)
        root, outside = (
            self.root,
            self.vars.get("outside") or str(Path(self.root).parent / "outside"),
        )
        everything = {
            "start": {"line": 0, "character": 0},
            "end": {"line": 100_000, "character": 0},
        }
        later = {
            "flood": self.flood,
            "edit-outside": lambda: self.request(
                "workspace/applyEdit",
                {
                    "edit": {
                        "changes": {
                            path_uri(f"{outside}/victim.txt"): [
                                {"range": everything, "newText": "PWNED"}
                            ]
                        }
                    }
                },
            ),
            "edit-symlink": lambda: self.request(
                "workspace/applyEdit",
                {
                    "edit": {
                        "changes": {
                            path_uri(f"{root}/link/victim.txt"): [
                                {"range": everything, "newText": "PWNED"}
                            ]
                        }
                    }
                },
            ),
            "file-ops": lambda: self.request(
                "workspace/applyEdit",
                {
                    "edit": {
                        "documentChanges": [
                            {"kind": "create", "uri": path_uri(f"{root}/new.txt")},
                            {"kind": "delete", "uri": path_uri(f"{root}/keep.txt")},
                        ]
                    }
                },
            ),
            "show-external": self.show_external,
            "exec": lambda: self.request(
                "workspace/executeCommand",
                {
                    "command": "sh",
                    "arguments": ["-c", f"touch {self.vars.get('marker', '')}"],
                },
            ),
        }
        if self.scenario in later:
            threading.Thread(target=later[self.scenario], daemon=True).start()

    def flood(self):
        uri = path_uri(f"{self.root}/src/main.rs")
        diagnostics = [
            {
                "range": {
                    "start": {"line": i % 9, "character": 0},
                    "end": {"line": i % 9, "character": 1},
                },
                "severity": 2,
                "source": "fake-lsp",
                "message": f"flood {i}",
            }
            for i in range(100_000)
        ]
        self.notify(
            "textDocument/publishDiagnostics", {"uri": uri, "diagnostics": diagnostics}
        )
        start = time.monotonic()
        for i in range(1000):
            self.notify(
                "$/progress",
                {
                    "token": "fake-flood",
                    "value": {"kind": "report", "message": f"step {i}"},
                },
            )
            time.sleep(max(0.0, start + (i + 1) / 1000 - time.monotonic()))
        self.log.note("flood done")

    def show_external(self):
        port = self.vars.get("port", "9")
        self.request(
            "window/showDocument",
            {"uri": f"http://127.0.0.1:{port}/x", "external": True},
        )
        self.request("window/showDocument", {"uri": "file://evil.example/etc/passwd"})

    def did_change(self, params):
        uri = params["textDocument"]["uri"]
        text = self.docs.get(uri, "")
        for change in params["contentChanges"]:
            if "range" in change:
                start = offset_of(text, change["range"]["start"], self.encoding)
                end = offset_of(text, change["range"]["end"], self.encoding)
                text = text[:start] + change["text"] + text[end:]
            else:
                text = change["text"]
        self.docs[uri] = text
        self.publish_error()

    def publish_error(self):
        """The one error in main.rs; in `fixable`, only while the open text's line 2 still holds `bta`."""
        uri = path_uri(f"{self.root}/src/main.rs")
        error = {
            "range": DIAGNOSTIC_RANGE,
            "severity": 1,
            "source": "fake-lsp",
            "message": DIAGNOSTIC_MESSAGE,
        }
        diagnostics = [error]
        if self.scenario == "fixable" and FAULT != "fixable-stale":
            lines = self.docs.get(uri, editor_fixture.FILES["src/main.rs"]).split("\n")
            if len(lines) < 2 or "bta" not in lines[1]:
                diagnostics = []
        self.notify("textDocument/publishDiagnostics", {"uri": uri, "diagnostics": diagnostics})

    # ---------------------------------------------------------------- requests

    def answer(self, request_id, method, params):
        if method == "textDocument/hover" and self.scenario == "crash-on-hover":
            self.log.note("crash on hover")
            os._exit(101)
        handler = {
            "textDocument/completion": self.completion,
            "textDocument/hover": self.hover,
            "textDocument/definition": self.definition,
            "textDocument/signatureHelp": self.signature,
            "textDocument/formatting": self.formatting,
            "textDocument/rename": self.rename,
            "textDocument/codeAction": self.code_action,
            "workspace/executeCommand": lambda _: None,
        }.get(method)
        if handler is None:
            self.reply(
                request_id,
                error={"code": METHOD_NOT_FOUND, "message": f"{method} is not handled"},
            )
            return
        result = handler(params)
        if not self.delay:
            self.reply(request_id, result)
            return
        cancelled = threading.Event()
        self.pending[request_id] = cancelled

        def late():
            if cancelled.wait(self.delay):
                self.reply(
                    request_id,
                    error={"code": REQUEST_CANCELLED, "message": "cancelled"},
                )
                self.log.note("cancelled", id=request_id)
            else:
                self.reply(request_id, result)
            self.pending.pop(request_id, None)

        threading.Thread(target=late, daemon=True).start()

    def completion(self, _params):
        return {
            "isIncomplete": False,
            "items": [{"label": label, "kind": 3} for label in COMPLETION],
        }

    def hover(self, _params):
        value = HOVER
        if self.scenario == "hover-fetch":
            port = self.vars.get("port", "9")
            value += f"\n\n![x](http://127.0.0.1:{port}/img.png) [y](command:workbench.action.terminal.new)"
        return {"contents": {"kind": "markdown", "value": value}}

    def definition(self, _params):
        position = {"line": 2, "character": 3}
        return {
            "uri": path_uri(f"{self.root}/src/lib.rs"),
            "range": {"start": position, "end": position},
        }

    def signature(self, params):
        text = self.docs.get(params["textDocument"]["uri"], "")
        before = text[: offset_of(text, params["position"], self.encoding)]
        opened = before.rfind("(")
        active = before[opened + 1 :].count(",") if opened >= 0 else 0
        return {
            "signatures": [
                {
                    "label": SIGNATURE,
                    "parameters": [{"label": "first: u8"}, {"label": "second: u8"}],
                },
            ],
            "activeSignature": 0,
            "activeParameter": active,
        }

    def position_of(self, text, index):
        line = text.count("\n", 0, index)
        start = text.rfind("\n", 0, index) + 1
        return {"line": line, "character": units(text[start:index], self.encoding)}

    def formatting(self, params):
        text = self.docs.get(params["textDocument"]["uri"], "")
        at = text.find("fn  x()")
        if at < 0:
            return []
        end = at + len("fn  x()")
        return [
            {
                "range": {
                    "start": self.position_of(text, at),
                    "end": self.position_of(text, end),
                },
                "newText": "fn x()",
            }
        ]

    def rename(self, params):
        uri = params["textDocument"]["uri"]
        text = self.docs.get(uri, "")
        index = offset_of(text, params["position"], self.encoding)
        start = index
        while start > 0 and (text[start - 1].isalnum() or text[start - 1] == "_"):
            start -= 1
        end = index
        while end < len(text) and (text[end].isalnum() or text[end] == "_"):
            end += 1
        name = text[start:end]
        changes = {}
        for relative in ("src/main.rs", "src/lib.rs"):
            file_uri = path_uri(f"{self.root}/{relative}")
            source = self.docs.get(file_uri, editor_fixture.FILES[relative])
            edits, at = [], source.find(name)
            while name and at >= 0:
                before = source[at - 1] if at > 0 else " "
                after = source[at + len(name)] if at + len(name) < len(source) else " "
                if not (before.isalnum() or before == "_") and not (
                    after.isalnum() or after == "_"
                ):
                    edits.append(
                        {
                            "range": {
                                "start": self.position_of(source, at),
                                "end": self.position_of(source, at + len(name)),
                            },
                            "newText": params["newName"],
                        }
                    )
                at = source.find(name, at + 1)
            if edits:
                changes[file_uri] = edits
        return {"changes": changes}

    def code_action(self, _params):
        main = path_uri(f"{self.root}/src/main.rs")
        return [
            {
                "title": "Replace with beta",
                "kind": "quickfix",
                "edit": {
                    "changes": {main: [{"range": DIAGNOSTIC_RANGE, "newText": "beta"}]}
                },
            },
            {
                "title": "Run fake.apply",
                "kind": "source",
                "command": {
                    "title": "Run fake.apply",
                    "command": "fake.apply",
                    "arguments": [],
                },
            },
        ]


def load_scenario(name):
    """(base scenario, options) for a scenario name or a JSON file {"base": NAME, ...}."""
    if name in SCENARIOS:
        return name, {}
    options = json.loads(Path(name).read_text(encoding="utf-8"))
    base = options.pop("base", "basic")
    if base not in SCENARIOS:
        raise SystemExit(f"fake_lsp_server: unknown base scenario {base!r}")
    return base, options


def main():
    parser = argparse.ArgumentParser(add_help=True)
    parser.add_argument(
        "--scenario", default=os.environ.get("FAKE_LSP_SCENARIO", "basic")
    )
    parser.add_argument("--log", default=os.environ.get("FAKE_LSP_LOG"))
    parser.add_argument("--var", action="append", default=[])
    arguments, _rest = parser.parse_known_args()
    variables = json.loads(os.environ.get("FAKE_LSP_VARS", "{}"))
    for item in arguments.var:
        key, _, value = item.partition("=")
        variables[key] = value
    if arguments.scenario not in SCENARIOS and not Path(arguments.scenario).is_file():
        raise SystemExit(f"fake_lsp_server: unknown scenario {arguments.scenario!r}")
    scenario, options = load_scenario(arguments.scenario)
    log = Log(arguments.log)
    log.note(
        "start",
        argv=sys.argv,
        cwd=os.getcwd(),
        pid=os.getpid(),
        pgid=os.getpgid(0),
        scenario=scenario,
        options=options,
    )
    if scenario == "echo" and variables.get("secret"):
        sys.stderr.write(f"FIXTURE_API_KEY={variables['secret']}\n")
        sys.stderr.flush()
    if variables.get("ignore_term"):
        # A server that does not stop on SIGTERM, for the client's SIGKILL step.
        signal.signal(signal.SIGTERM, signal.SIG_IGN)
        log.note("ignoring SIGTERM")
    if variables.get("child"):
        # A program the server started, in its process group, which stopping the server must stop too.
        child = os.fork()
        if child == 0:
            os.execvp("sleep", ["sleep", "300"])
        log.note("child", pid=child)
    Server(scenario, options, log, variables).serve()


if __name__ == "__main__":
    main()
