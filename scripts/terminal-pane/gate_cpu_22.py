#!/usr/bin/env python3
"""Gate for the session server's CPU work of 2.2 (designs/cpu-2.2-plan.md): one VT parse per terminal (C1), no
masked mirror terminal (C2), a window that gathers without asking (C3) and compact snapshot rows (C4).

Usage: gate_cpu_22.py --bin DIR [--dev4 DIR] [--release21 DIR] [--only P1,P2] [--fault NAME] [--keep]
       gate_cpu_22.py --bin DIR --record P2,P3     (writes the golden files; see below)

DIR holds boltty-server and boltty-cli (and boltty for the window checks), built with the control-faults feature.
The programs are copied into the run's own folder first, so a build during the run cannot change what is tested.
Every server runs on a private socket, with its own HOME, XDG folders and config under the run's folder in TMPDIR;
nothing here talks to any other server. The window checks take the window-gate lock (<TMPDIR>/boltty-gate.lock,
BOLTTY_GATE_LOCK overrides) unless BOLTTY_GATE_LOCK_HELD=1 says the caller holds it.

The output corpora are built by cpu22_corpus.py, byte for byte the same on every run. A pane gets one by running
`stty -opost` and then `cat FILE`, so the server reads exactly the corpus's bytes (no newline turned into CR LF).
Two hooks of builds with control-faults are used (crates/boltty-core/src/parse_count.rs):
  BOLTTY_PARSE_COUNT=<file>    one line "<command_id> <bytes> <parser>" for each parser that walked a chunk of a
                               program's output; made-up bytes (the cursor moves after an image) are not counted.
  BOLTTY_GATE_FEED_CHUNK=N     the server feeds each pane's output in pieces of exactly N bytes (a shorter one only
                               when the program pauses or ends).

Golden files (cpu22-golden/, beside this file) were recorded with --record from v2.2.0-dev.4 plus only those two
hooks, before any of the changes: P2's at each chunk size (1, 7, 4096; the three were equal) and P3's. A golden file
holds the reads below with run-specific values taken out (the run's folder is written <work>; block durations and
start times are left out), and long texts as their length, SHA-256, first and last lines. Image keys (the server's
handles for decoded images, numbered as it goes) are renumbered in order of first appearance.

Three kinds of value in the golden files were set by hand, because dev.4 got them wrong (decided 2026-12-07):
  - P2: a block's command is the whole command: "ls --color", "ls -la", "false". dev.4 took a command from the
    masked screen when its C mark came, while the masker still held back the last letters it had not decided on, so
    it showed "ls --colo*" and "ls -l*" every time and "fals*" now and then.
  - P3: the anchors of the private-key block and the blocks after it count the real screen's lines (the key block
    ends at line 16, not 14). dev.4 took anchors from its masked mirror terminal, where the 8 key lines had become a
    run of stars over fewer rows.
  - P3: the key block's output and Copy star each character of the key's text (459 stars). dev.4 starred the raw
    bytes, the key's carriage returns too (466).

Two fields were added by hand to the three blocks of P2's block anchors when anchors got them (2.8, docs/agent-api.md):
`actor` "you", since the owner ran the program and no agent typed, and `masked` false, since "ls --color", "ls -la" and
"false" hold no secret.

Expected results, fixed before the build:

  P1 one-parse       headless server with BOLTTY_PARSE_COUNT. One tab prints 1,048,576 bytes (16,384 lines of 63
                     'a' and a newline). Once the command is done, the bytes of all count lines added up: exactly
                     1,048,576 (dev.4: 4,194,304, two terminals of two parsers each).
  P2 same-states     the P2 corpus (bash and fish blocks with OSC 133, OSC 7, OSC 9 and 777, OSC 52, kitty and iTerm2
                     images, colours and wide characters, the alternate screen, a clear, a scroll region, a
                     10,000-line scroll, an open prompt) in a 24 x 80 tab, fed in pieces of 1, 7 and 4,096 bytes
                     (three servers). For each: the owner snapshot (cells, cursor, modes, images, block anchors), the
                     whole history, list_blocks, block_events, terminal_cwd and notices, equal to the golden file.
  P3 masked-blocks   the P3 corpus (a token in a block's output and in a command, the answer to a password prompt
                     that is the value of a password variable of the server's environment, a private key) in a
                     24 x 80 tab: list_blocks, and for each block the palette's Copy (v2 select over its whole output,
                     then copy), equal to the golden file; and no read holds the token, the password or a key line.

  P4 cut-blocks      a block's output is kept up to 1 MiB of its text and cut there. Two finished blocks (exit 0)
                     in 24 x 80 tabs. list_blocks gives a block's first 256 KiB; the whole output's length is found
                     with v2 select (refused past the end), and its last 64 KiB read with the palette's Copy:
                     a) filler (16,383 lines of 63 f's, 53 f's and a space) and then "ghp_" and 36 Q's: the cut keeps
                     10 characters of the token. The output is exactly the filler, 1,048,566 bytes (the token's kept
                     start left out: it may go on past the cut, so it is never shown in part): list_blocks' 256 KiB
                     are its start, the Copy its last 64 KiB; truncated true. b) filler of 16,383 lines and then a
                     private key, cut 28 letters into its first body line: list_blocks' 256 KiB are the filler's
                     start, truncated true, and the Copy of the last 64 KiB starts with filler and holds no
                     GATEKEYBODY (the body's marker).
  P5 handover        state version 10 (C1 made it 3, C2 4, 2.7.0 10). a) The new build's `--check-state` on dev.4's sample
                     crates/boltty-core/tests/handover/v2.state: "ok 2", exit 0. b) A new-build server holding the P2
                     corpus's tab updates to the same build: the P2 reads afterwards equal those before. c) It is then
                     asked to update to dev.4 (--dev4) and to 2.1.0 (--release21): refused, update_refused, "The new
                     server could not take over: state version 4 is newer than this build reads (2) (exit 1). Nothing
                     changed." and "... reads (1) (exit 1). ...", the reads unchanged. d) A dev.4 server holding the
                     same tab updates to the new build: the reads afterwards equal dev.4's before.
  P6 gather          one window (its own Xvfb and server, BOLTTY_REQUEST_LOG), its one pane shown. The pane runs
                     `timeout 12 yes` with 79 x's; from 1 s on, for 10 s, the window's request log: window_changes
                     lines at most 2 per snapshot line plus 10, and at least 50 snapshot lines (the pane is drawn).
                     dev.4 asks about 90 times per snapshot.
  P6h hidden-quiet   then a second tab opened with Ctrl+Shift+T (shown), the first pane hidden, and the same flood in
                     the hidden pane: from 1 s on, for 10 s, at most 50 window_changes lines naming the hidden pane
                     (5 a second). dev.4 spins at about 2,000 a second. (gate_cpu's C3b and W9 keep passing.)

  P7 rows-decode     the P2 corpus's tab (24 x 80) on one server. hello lists "rows_formats": ["runs"]. The compact
                     snapshot ("rows_format": "runs"; cells []) decodes, by the format, to exactly the JSON snapshot's
                     cells, and its other members equal the JSON reply's. Then known_rows with every row's
                     boltty_core::row_hash, every third one made wrong: the JSON reply's changed_rows name exactly rows
                     0, 3, ..., 21, and the compact reply (delta true) decodes to the same rows of the screen.
  P8 reply-size      a 24 x 80 tab printing "ESC[31m" "█" "ESC[?25l" (the screen of boltty_core::text_fixture): the
                     compact reply's styles are [[16711680,0,1,-1,0,0],[15066597,0,-1,-1,0,0]], styles and rows are
                     2,373 bytes in serde_json's compact form (46 + 2,327, worked out from the format), and the whole
                     reply line is under 4,000 bytes (JSON cells: about 207,000).
  P9s refused        a snapshot with rows_format "cells", "RUNS", "" or 7: invalid_request "unknown rows_format".
  P9w bad-replies    a window joined to its server through a proxy that, once armed, spoils each compact snapshot
                     reply: runs one cell short of the width, a style index out of range, text one character short,
                     1,001 rows (a window each). After `echo p9` is typed, within 6 s the pane's notice line (control
                     record landmark "pane-notice", index 0) reads "reading the pane: Invalid snapshot", and 1 s later
                     the window still runs.
  P10 mixed          (needs --dev4 with dev.4's boltty, boltty-cli, boltty-server) a new window on a dev.4 server, a
                     dev.4 window on a new server: after `echo p10a` (`p10b`) is typed, within 4 s the window has sent
                     snapshot requests, shows no notice line and still runs. boltty-cli attach, new on a dev.4 server
                     and dev.4 on a new server: what the session prints after the client attached is drawn within 10 s.
                     (The plan's window over `connect HOST` to a dev.4 boltty-server needs the ssh rig: not here yet.)
  P11 per-MiB        (long; run only when named) Boltty's server against tmux's, each with one attached client
                     (boltty-cli attach, tmux attach) in a 24 x 80 pseudo-terminal whose output is thrown away. One
                     pane waits for Enter, then prints 256 MiB of build-log lines (--p11-mib) and an end mark. The
                     server's ticks from the Enter until the client has drawn the end mark, median of 3 (--runs):
                     Boltty's at most tmux's.
  P12 fixed-rate     (long; run only when named) 8 panes each repainting their 80 x 24 screen 30 times a second, one
                     attached client showing the first, 5 s to warm, then 30 s (--p12-seconds): the server's ticks,
                     median of 3, Boltty's at most tmux's.

Planted faults (BOLTTY_CONTROL_FAULT, for the server and the windows), each must fail exactly its checks:
  observer-parse P1       marks-at-chunk-end P2 P3    blocks-raw P3       no-truncated-rule P4
  command-from-screen P2
  state-keeps-mirror P5   gather-asks P6              hidden-asks P6h     style-off-by-one P7
  skip-row-checks P9w     always-runs P10
  (observer-parse also P11 and P12)

Prints one "PASS name" or "FAIL name: why" line per check, then PASS (exit 0) or FAIL (exit 1).
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE.parent / "window-chrome"))
import cpu22_corpus as corpus
from boltty_config_xml import mark_logo_shown
from boltty_gate_app import render_env, start_xvfb, stop_processes, window_servers
from chrome_harness import Conn, Fail, private_folder, until

GOLDEN = HERE / "cpu22-golden"
TMP = Path(os.environ.get("TMPDIR") or "/tmp")
CHUNKS = (1, 7, 4096)
LONG = 2000  # texts longer than this are kept in a golden file as length, hash, first and last lines
FAULTS = {
    "observer-parse": ("P1", "P11", "P12"),  # P11 and P12 only where they run (named in --only)
    "marks-at-chunk-end": ("P2", "P3"),  # P3's blocks are found by their marks too
    "command-from-screen": ("P2",),
    "blocks-raw": ("P3",),
    "no-truncated-rule": ("P4",),
    "state-keeps-mirror": ("P5",),
    "style-off-by-one": ("P7",),
    "skip-row-checks": ("P9w",),
    "always-runs": ("P10",),
    "gather-asks": ("P6",),
    "hidden-asks": ("P6h",),
}
VOLATILE = ("duration_ms", "started_unix_ms", "generation")

ARGS = argparse.Namespace()
RESULTS: list[tuple[str, bool, str]] = []


def check(name: str, ok: bool, why: str = "") -> None:
    """Prints and keeps one check's result."""
    RESULTS.append((name, ok, why))
    print(f"PASS {name}" if ok else f"FAIL {name}: {why}", flush=True)


def wanted(name: str) -> bool:
    return not ARGS.only or name in ARGS.only


# ---------------------------------------------------------------- a private server


class Server:
    """A private session server with no window: its own folder, socket, HOME, XDG folders and config."""

    def __init__(self, extra_env: dict[str, str] | None = None, program: Path | None = None) -> None:
        self.work = Path(tempfile.mkdtemp(prefix="cpu22-", dir=TMP))
        private_folder(self.work)
        # The server runs from a copy of its own, which an update (P5) replaces before asking.
        private_folder(self.work / "bin")
        self.exe = self.work / "bin" / "boltty-server"
        shutil.copy2(program or ARGS.programs / "boltty-server", self.exe)
        self.sock = self.work / "s"
        self.home = self.work / "home"
        for name in ("home", "config/boltty", "data", "state", "cache", "run"):
            private_folder(self.work / name)
        (self.work / "config/boltty/config.xml").write_text(
            '<?xml version="1.0"?>\n<boltty version="1">\n  <post_ai>false</post_ai>\n</boltty>\n', encoding="utf-8"
        )
        mark_logo_shown(str(self.work / "state"))
        env = {
            "HOME": str(self.home),
            "PATH": "/usr/bin:/bin",
            "SHELL": "/bin/bash",
            "LANG": "C.UTF-8",
            "TZ": "UTC",
            "XDG_RUNTIME_DIR": str(self.work / "run"),
            "XDG_CONFIG_HOME": str(self.work / "config"),
            "XDG_DATA_HOME": str(self.work / "data"),
            "XDG_STATE_HOME": str(self.work / "state"),
            "XDG_CACHE_HOME": str(self.work / "cache"),
            **(extra_env or {}),
        }
        if ARGS.fault:
            env["BOLTTY_CONTROL_FAULT"] = ARGS.fault
        self.env = env
        self.errors = (self.work / "server.err").open("wb")
        self.process = subprocess.Popen(
            [str(self.exe), "--server", "--socket", str(self.sock)],
            env=env,
            cwd=self.home,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=self.errors,
            start_new_session=True,
        )
        token = Path(f"{self.sock}.owner")
        until(lambda: self.process.poll() is not None or (self.sock.exists() and token.exists()), "server socket", 20)
        if self.process.poll() is not None:
            raise Fail(f"the server exited {self.process.returncode}")
        self.token = token.read_text().strip()
        self.owner = Conn(self.sock)
        self.owner.call(3, "auth", token=self.token)
        self.pid = int(self.owner.call(3, "hello")["server_pid"])

    def update_to(self, program: Path) -> dict[str, Any]:
        """Puts `program` at the server's own path and asks for an update that keeps the shells. Returns the reply;
        after a success the owner connection is made again to the same pid (within 10 s)."""
        staged = self.exe.with_name("boltty-server.new")
        shutil.copy2(program, staged)
        os.replace(staged, self.exe)
        self.owner.seq += 1
        message = {"v": 3, "id": str(self.owner.seq), "op": "update_server"}
        self.owner.stream.sendall((json.dumps(message) + "\n").encode())
        reply = json.loads(self.owner.reader.readline(4 << 20) or b"{}")
        if reply.get("ok") is True:
            self.owner.stream.close()
            end = time.monotonic() + 10
            while True:
                try:
                    conn = Conn(self.sock)
                    conn.call(3, "auth", token=self.token)
                    if int(conn.call(3, "hello")["server_pid"]) == self.pid:
                        self.owner = conn
                        break
                except (OSError, Fail, ValueError):
                    pass
                if time.monotonic() > end:
                    raise Fail("the server does not serve again within 10 s of the update")
                time.sleep(0.1)
        return reply

    def print_file(self, data: bytes, rows: int = 24, cols: int = 80) -> str:
        """A new tab that prints `data` byte for byte and ends; returns the tab once its output is read to the end."""
        path = self.work / f"corpus-{len(data)}"
        path.write_bytes(data)
        tab = self.owner.call(1, "open_tab", rows=rows, cols=cols, allow_agent=True)["tab_id"]
        argv = ["/bin/sh", "-c", f"stty -opost && exec cat '{path}'"]
        command = self.owner.call(1, "run", tab_id=tab, argv=argv, cwd=str(self.home))["command_id"]
        end = time.monotonic() + 300
        while True:
            done = self.owner.call(1, "wait", tab_id=tab, command_id=command, timeout_ms=10_000)
            if done.get("done"):
                break
            if time.monotonic() > end:
                raise Fail("the corpus did not finish printing in 300 s")
        if done.get("exit_code") != 0:
            raise Fail(f"printing the corpus ended {done}")
        # The masker may still hold back the last letters it has not decided on (the stream goes on at an open
        # prompt) and releases them a moment later: the reads wait until two blocks reads 0.5 s apart agree.
        before = all_blocks(self, tab)
        for _ in range(20):
            time.sleep(0.5)
            now = all_blocks(self, tab)
            if now == before:
                return tab
            before = now
        raise Fail("the blocks did not settle within 10 s of the corpus's end")

    def close(self) -> None:
        self.owner.stream.close()
        try:
            os.killpg(self.process.pid, signal.SIGTERM)
            self.process.wait(timeout=10)
        except ProcessLookupError:
            pass
        except subprocess.TimeoutExpired:
            os.killpg(self.process.pid, signal.SIGKILL)
            self.process.wait()
        self.errors.close()
        sweep(self.work)
        if not ARGS.keep:
            shutil.rmtree(self.work, ignore_errors=True)


def sweep(folder: Path) -> None:
    """Ends any process left whose command line or working folder is inside `folder`: only the gate's own."""
    mark = os.fsencode(str(folder))
    for attempt in range(2):
        left = []
        for entry in Path("/proc").iterdir():
            if not entry.name.isdigit() or int(entry.name) == os.getpid():
                continue
            try:
                hit = mark in (entry / "cmdline").read_bytes() or os.fsencode(os.readlink(entry / "cwd")).startswith(
                    mark
                )
            except OSError:
                continue
            if hit:
                left.append(int(entry.name))
        if not left:
            return
        for pid in left:
            try:
                os.kill(pid, signal.SIGTERM if attempt == 0 else signal.SIGKILL)
            except ProcessLookupError:
                pass
        time.sleep(1)


def with_server(extra_env: dict[str, str] | None, body: Callable[[Server], None], program: Path | None = None) -> None:
    server = Server(extra_env, program)
    try:
        body(server)
    finally:
        server.close()


# ---------------------------------------------------------------- reads, made comparable


def long_text(text: str) -> Any:
    """A text as it is, or, when long, its length, hash and first and last lines."""
    if len(text) <= LONG:
        return text
    lines = text.split("\n")
    return {
        "length": len(text),
        "sha256": hashlib.sha256(text.encode("utf-8")).hexdigest(),
        "lines": len(lines),
        "first": lines[:3],
        "last": lines[-3:],
    }


def clean(value: Any, work: str) -> Any:
    """`value` without run-specific fields, the run's folder written <work>, long texts shortened."""
    if isinstance(value, dict):
        return {k: clean(v, work) for k, v in value.items() if k not in VOLATILE}
    if isinstance(value, list):
        return [clean(v, work) for v in value]
    if isinstance(value, str):
        return long_text(value.replace(work, "<work>"))
    return value


def screen(snapshot: dict[str, Any]) -> dict[str, Any]:
    """The snapshot's cells as rows: each row's text and its runs of one look, the looks listed once."""
    inner = snapshot["snapshot"]
    cols = inner["cols"]
    cells = inner["cells"]
    looks: list[str] = []
    rows = []
    for start in range(0, len(cells), cols):
        text, runs = "", []
        for cell in cells[start : start + cols]:
            text += cell.get("ch", "")
            look = json.dumps({k: v for k, v in cell.items() if k != "ch"}, sort_keys=True)
            if look not in looks:
                looks.append(look)
            index = looks.index(look)
            if runs and runs[-1][1] == index:
                runs[-1][0] += 1
            else:
                runs.append([1, index])
        rows.append([text, runs])
    rest = {k: v for k, v in inner.items() if k != "cells"}
    return {"looks": [json.loads(look) for look in looks], "lines": rows, **rest}


def all_blocks(server: Server, tab: str) -> list[dict[str, Any]]:
    blocks: list[dict[str, Any]] = []
    after = None
    while True:
        args: dict[str, Any] = {"tab_id": tab, "limit": 64}
        if after:
            args["after"] = after
        page = server.owner.call(1, "list_blocks", **args)
        blocks += page["blocks"]
        if not page.get("has_more") or not page["blocks"]:
            return blocks
        after = page["blocks"][-1]["block_id"]


def all_history(server: Server, tab: str) -> str:
    lines: list[str] = []
    offset = 0
    while True:
        page = server.owner.call(3, "history", tab_id=tab, offset=offset, limit=4096)
        lines += page["lines"]
        if page.get("next_offset") is None or page["next_offset"] >= page["total"] or not page["lines"]:
            return "\n".join(lines)
        offset = page["next_offset"]


def states_read(server: Server, tab: str) -> dict[str, Any]:
    """P2's reads of one tab."""
    snapshot = server.owner.call(3, "snapshot", tab_id=tab)
    read = {
        "screen": screen(snapshot),
        "pixels": snapshot.get("pixels"),
        "block_anchors": snapshot.get("block_anchors"),
        "history": all_history(server, tab),
        "blocks": all_blocks(server, tab),
        "block_events": server.owner.call(3, "block_events", tab_id=tab, after=None, limit=64),
        "cwd": server.owner.call(3, "terminal_cwd", tab_id=tab),
        "notices": server.owner.call(3, "notices", after=0),
    }
    return renumber_images(clean(read, str(server.work)))


def renumber_images(value: Any) -> Any:
    """`value` with every image_key renumbered 1, 2, ... in the order the keys first appear: a key is the server's
    handle for a decoded image, numbered as it goes, so only which placement shows which image is compared."""
    keys: dict[Any, int] = {}

    def walk(item: Any) -> Any:
        if isinstance(item, dict):
            return {k: (keys.setdefault(v, len(keys) + 1) if k == "image_key" else walk(v)) for k, v in item.items()}
        if isinstance(item, list):
            return [walk(v) for v in item]
        return item

    return walk(value)


def secrets_read(server: Server, tab: str) -> dict[str, Any]:
    """P3's reads of one tab: its blocks, and each block's whole output through the palette's Copy."""
    blocks = all_blocks(server, tab)
    copies = {}
    for block in blocks:
        size = len(block["output"].encode("utf-8"))
        server.owner.call(2, "select", tab_id=tab, block_id=block["block_id"], start=0, end=size)
        copied = server.owner.call(2, "copy", tab_id=tab, block_id=block["block_id"])
        copies[block["block_id"]] = copied
    return clean({"blocks": blocks, "copies": copies}, str(server.work))


def secret_seen(read: Any) -> list[str]:
    """Which made-up secrets a read shows: the token, the password, a key body line (also inside base64)."""
    text = json.dumps(read)
    decoded = []
    for value in read.get("copies", {}).values():
        for field in value.values() if isinstance(value, dict) else []:
            if isinstance(field, str):
                try:
                    decoded.append(base64.b64decode(field, validate=True).decode("utf-8", "replace"))
                except ValueError:
                    pass
    every = text + "\n".join(decoded)
    found = [name for name, secret in (("token", corpus.TOKEN), ("password", corpus.PASSWORD)) if secret in every]
    if corpus.KEY_BODY[0] in every:
        found.append("key body")
    return found


# ---------------------------------------------------------------- golden files


def golden_path(name: str) -> Path:
    return GOLDEN / f"{name}.json"


def compare(name: str, got: dict[str, Any]) -> str:
    """'' when `got` equals golden file `name`, else the first differences."""
    path = golden_path(name)
    if not path.exists():
        return f"no golden file {path.name}"
    want = json.loads(path.read_text(encoding="utf-8"))
    differences = []
    for key in sorted(set(want) | set(got)):
        if want.get(key) != got.get(key):
            differences.append(f"{key}: {first_difference(want.get(key), got.get(key))}")
    return "; ".join(differences[:4])


def first_difference(want: Any, got: Any, where: str = "") -> str:
    if isinstance(want, dict) and isinstance(got, dict):
        for key in sorted(set(want) | set(got), key=str):
            if want.get(key) != got.get(key):
                return first_difference(want.get(key), got.get(key), f"{where}.{key}")
    if isinstance(want, list) and isinstance(got, list):
        if len(want) != len(got):
            return f"{where or '.'} has {len(got)} items, want {len(want)}"
        for index, (a, b) in enumerate(zip(want, got, strict=True)):
            if a != b:
                return first_difference(a, b, f"{where}[{index}]")
    return f"{where or '.'} is {json.dumps(got)[:160]}, want {json.dumps(want)[:160]}"


def write_golden(name: str, read: dict[str, Any]) -> None:
    GOLDEN.mkdir(exist_ok=True)
    golden_path(name).write_text(
        json.dumps(read, indent=1, ensure_ascii=False, sort_keys=True) + "\n", encoding="utf-8"
    )
    print(f"recorded {golden_path(name)}", flush=True)


# ---------------------------------------------------------------- the checks


def p1_body(server: Server, folder: Path) -> None:
    """P1: the bytes the parsers walked for 1 MiB printed in one tab."""
    server.print_file(corpus.plain(1 << 20))
    path = folder / "parse.count"
    counted = (
        sum(int(line.split()[1]) for line in path.read_text(encoding="ascii").splitlines()) if path.exists() else 0
    )
    print(f"measured P1: {counted} bytes through VT parsers for 1048576 printed", flush=True)
    check("P1", counted == 1 << 20, f"{counted} bytes through VT parsers, want 1048576 (0: no counter file)")


def p2_states(record: bool) -> None:
    """P2: the corpus at each chunk size against the golden file."""
    data = corpus.states()
    reads = {}
    for chunk in CHUNKS:

        def body(server: Server, chunk: int = chunk) -> None:
            reads[chunk] = states_read(server, server.print_file(data))

        with_server({"BOLTTY_GATE_FEED_CHUNK": str(chunk)}, body)
    if record:
        for chunk in CHUNKS:
            write_golden(f"p2-chunk-{chunk}", reads[chunk])
        same = all(reads[chunk] == reads[CHUNKS[0]] for chunk in CHUNKS)
        print(f"recorded P2: the three chunk sizes {'agree' if same else 'DIFFER'}", flush=True)
        return
    wrong = []
    for chunk in CHUNKS:
        difference = compare(f"p2-chunk-{chunk}", reads[chunk])
        if difference:
            wrong.append(f"chunk {chunk}: {difference}")
    check("P2", not wrong, " | ".join(wrong))


def p3_masked_blocks(record: bool) -> None:
    """P3: masked blocks and the palette's Copy against the golden file; no secret anywhere."""
    reads = {}

    def body(server: Server) -> None:
        reads["p3"] = secrets_read(server, server.print_file(corpus.secrets()))

    with_server({corpus.PASSWORD_VARIABLE: corpus.PASSWORD}, body)
    seen = secret_seen(reads["p3"])
    if record:
        if seen:
            raise Fail(f"the build to record from shows {seen}: no golden file written")
        write_golden("p3", reads["p3"])
        return
    difference = compare("p3", reads["p3"])
    why = "; ".join(filter(None, [f"secrets visible: {', '.join(seen)}" if seen else "", difference]))
    check("P3", not seen and not difference, why)


# The state format of the build under test: version 3 came with C1, 4 with C2, 10 is 2.7.0's and later.
STATE_VERSION = 10


def check_state(program: Path, state: Path) -> tuple[int, str]:
    """`program --check-state` with `state` on fd 3: (exit code, its output and errors)."""
    with state.open("rb") as stream:
        fd = stream.fileno()
        done = subprocess.run(
            [str(program), "--check-state"],
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            close_fds=False,
            # The child gets the state on fd 3; when it is 3 already, dup2 would leave it to be closed.
            preexec_fn=lambda: os.dup2(fd, 3) if fd != 3 else os.set_inheritable(3, True),
            timeout=30,
            check=False,
        )
    return done.returncode, (done.stdout + done.stderr).strip()


def p5_handover() -> None:
    """P5: the state across an update, in both directions."""
    if not (ARGS.dev4 and ARGS.release21):
        raise Fail("P5 needs --dev4 and --release21 (folders with those builds' boltty-server)")
    new = ARGS.programs / "boltty-server"
    wrong: list[str] = []
    sample = REPO / "crates/boltty-core/tests/handover/v2.state"
    if not sample.is_file():
        wrong.append(f"no sample state {sample.relative_to(REPO)}")
    else:
        got = check_state(new, sample)
        # The second line names the build that read it.
        if got[0] != 0 or not re.fullmatch(r"ok 2\nbuild \S+", got[1]):
            wrong.append(f"the new build on dev.4's v2 sample: {got}, want (0, 'ok 2' and its build)")
    data = corpus.states()

    def same_build(server: Server) -> None:
        tab = server.print_file(data)
        before = states_read(server, tab)
        reply = server.update_to(new)
        if reply.get("ok") is not True:
            wrong.append(f"an update to the same build: {reply.get('error')}")
            return
        after = states_read(server, tab)
        if after != before:
            wrong.append(f"after an update to the same build: {first_difference(before, after)}")
        for name, older, reads in (("dev.4", ARGS.dev4, 2), ("2.1.0", ARGS.release21, 1)):
            text = (
                f"The new server could not take over: state version {STATE_VERSION} is newer than this build reads "
                f"({reads}) (exit 1). Nothing changed."
            )
            reply = server.update_to(older / "boltty-server")
            error = reply.get("error") or {}
            if (error.get("code"), error.get("message")) != ("update_refused", text):
                wrong.append(f"an update to {name}: {reply}, want update_refused {text!r}")
            if states_read(server, tab) != before:
                wrong.append(f"after the refused update to {name}, the reads changed")

    def from_dev4(server: Server) -> None:
        tab = server.print_file(data)
        before = states_read(server, tab)
        reply = server.update_to(new)
        if reply.get("ok") is not True:
            wrong.append(f"an update from dev.4 to the new build: {reply.get('error')}")
            return
        after = states_read(server, tab)
        # Fields that anchors got later (2.8): dev.4 has none to compare with.
        for block in after["block_anchors"]["blocks"]:
            for field in ("actor", "masked"):
                block.pop(field, None)
        if after != before:
            wrong.append(f"after the update from dev.4: {first_difference(before, after)}")

    with_server(None, same_build)
    with_server(None, from_dev4, program=ARGS.dev4 / "boltty-server")
    check("P5", not wrong, "; ".join(wrong))


def output_length(server: Server, tab: str, block: str) -> int:
    """The length in bytes of a block's whole output. list_blocks gives at most its first 256 KiB; a selection may
    end anywhere up to the end of the whole output and is refused past it, so the end is found by halving."""
    low, high = 0, 4 << 20  # low can be selected, high cannot
    while high - low > 1:
        middle = (low + high) // 2
        try:
            server.owner.call(2, "select", tab_id=tab, block_id=block, start=middle, end=middle)
            low = middle
        except Fail:
            high = middle
    return low


def copy_tail(server: Server, tab: str, block: str, length: int) -> str:
    """The palette's Copy of a block's last 64 KiB (a selection holds at most 64 KiB)."""
    server.owner.call(2, "select", tab_id=tab, block_id=block, start=max(0, length - 65536), end=length)
    copied = server.owner.call(2, "copy", tab_id=tab, block_id=block)
    return base64.b64decode(copied["data"]).decode("utf-8", "replace")


def p4_cut_blocks() -> None:
    """P4: blocks cut at their 1 MiB limit inside a token and inside a private key."""
    wrong: list[str] = []

    def body(server: Server) -> None:
        for name, data, tail in (("token", corpus.cut_token(), 10), ("key", corpus.cut_key(), 64)):
            tab = server.print_file(data)
            blocks = all_blocks(server, tab)
            if len(blocks) != 1:
                wrong.append(f"{name}: {len(blocks)} blocks, want 1")
                continue
            block, kept = blocks[0], corpus.filler(tail)
            length = output_length(server, tab, block["block_id"])
            tail_copy = copy_tail(server, tab, block["block_id"], length)
            head = block["output"]  # list_blocks: the first 256 KiB
            state = (block.get("truncated"), block.get("complete"), block.get("exit_code"))
            print(f"measured P4 {name}: output {length} bytes, ends {tail_copy[-24:]!r}", flush=True)
            if state != (True, True, 0):
                wrong.append(f"{name}: truncated, complete, exit_code {state}, want (True, True, 0)")
            if head != kept[: len(head)] or len(head) != 256 * 1024:
                wrong.append(f"{name}: list_blocks' first {len(head)} characters are not the filler's first 262144")
            if name == "token":
                if length != len(kept) or tail_copy != kept[-65536:]:
                    wrong.append(
                        f"token: the output is {length} bytes and ends {tail_copy[-30:]!r}, want {len(kept)} bytes "
                        f"ending {kept[-30:]!r}: the kept start of the token left out"
                    )
            elif "GATEKEYBODY" in tail_copy or not tail_copy.startswith(kept[length - 65536 :][:1024]):
                wrong.append(
                    f"key: the end of the output shows the key's body or is not the filler: {tail_copy[-80:]!r}"
                )

    with_server(None, body)
    check("P4", not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- compact rows (C4)

SOURCES = {-1: "default", -2: "truecolor"}
# P8: the compact form of the fixture screen, worked out from the format before the C4 build ran here (see P8).
P8_STYLES = [[16711680, 0, 1, -1, 0, 0], [15066597, 0, -1, -1, 0, 0]]
P8_BYTES = (
    2373  # styles 46 + rows 2,327: row 0 "█" and 79 spaces in runs [[1,0],[79,1]], rows 1 to 23 80 spaces in [[80,1]]
)


def member(result: dict[str, Any], name: str) -> Any:
    """A member of a snapshot reply, at its top or inside its `snapshot`."""
    if name in result:
        return result[name]
    return (result.get("snapshot") or {}).get(name)


def decode_rows(styles: list[list[Any]], rows: list[list[Any]], cols: int) -> dict[int, list[dict[str, Any]]]:
    """{row: cells} from compact rows, each cell as today's JSON cell; Fail on anything the format does not allow."""
    cells_of: dict[int, list[dict[str, Any]]] = {}
    for row, text, runs in rows:
        if len(text) != cols or sum(count for count, _ in runs) != cols:
            raise Fail(f"row {row}: {len(text)} characters and runs of {sum(c for c, _ in runs)} cells, want {cols}")
        cells: list[dict[str, Any]] = []
        for count, index in runs:
            fg, bg, fg_source, bg_source, inverse, style = styles[index]
            look: dict[str, Any] = {
                "fg": [fg >> 16, (fg >> 8) & 255, fg & 255],
                "bg": [bg >> 16, (bg >> 8) & 255, bg & 255],
            }
            if fg_source is not None:
                look["color_source"] = {
                    "fg": SOURCES.get(fg_source, {"indexed": fg_source}),
                    "bg": SOURCES.get(bg_source, {"indexed": bg_source}),
                    "inverse": bool(inverse),
                }
            if style:
                look["style"] = style
            for _ in range(count):
                cells.append({"ch": text[len(cells)], **look})
        cells_of[row] = cells
    return cells_of


def row_hash(cells: list[dict[str, Any]]) -> int:
    """boltty_core::row_hash of one row of JSON cells (FNV-1a over each cell's character, colours, source, style)."""
    value = 0xCBF29CE484222325
    out: list[int] = []
    for cell in cells:
        out += list(ord(cell["ch"]).to_bytes(4, "little")) + list(cell["fg"]) + list(cell["bg"])
        source = cell.get("color_source")
        if source is None:
            out.append(0)
        else:
            out.append(1)
            for side in (source["fg"], source["bg"]):
                if side == "default":
                    out.append(0)
                elif side == "truecolor":
                    out.append(2)
                else:
                    out += [1, side["indexed"]]
            out.append(int(source["inverse"]))
        out.append(cell.get("style", 0))
    for byte in out:
        value = ((value ^ byte) * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return value


def p7_rows_decode() -> None:
    """P7: compact rows decode to the JSON cells, whole and as row deltas, for the P2 corpus."""
    wrong: list[str] = []

    def body(server: Server) -> None:
        if "runs" not in (server.owner.call(3, "hello").get("rows_formats") or []):
            wrong.append('hello has no "rows_formats": ["runs"]')
            return
        tab = server.print_file(corpus.states())
        plain = server.owner.call(3, "snapshot", tab_id=tab)
        runs = server.owner.call(3, "snapshot", tab_id=tab, rows_format="runs")
        inner, cols = plain["snapshot"], plain["snapshot"]["cols"]
        full = [inner["cells"][i : i + cols] for i in range(0, len(inner["cells"]), cols)]
        if member(runs, "cells"):
            wrong.append("the compact reply's cells are not []")
        try:
            got = decode_rows(member(runs, "styles"), member(runs, "rows"), cols)
        except (Fail, TypeError, ValueError, IndexError) as error:
            wrong.append(f"whole screen: {error}")
            return
        for row, cells in enumerate(full):
            if got.get(row) != cells:
                wrong.append(f"whole screen, row {row}: {first_difference(cells, got.get(row))}")
                break
        rest = {k: v for k, v in runs["snapshot"].items() if k != "cells"}
        if rest != {k: v for k, v in inner.items() if k != "cells"}:
            wrong.append(f"the compact reply's other members differ: {first_difference(inner, runs['snapshot'])}")
        # Deltas: every third row's hash is wrong, so exactly those rows come back, in both forms.
        known = [row_hash(cells) ^ (1 if row % 3 == 0 else 0) for row, cells in enumerate(full)]
        asked = {"tab_id": tab, "known_rows": known, "known_cols": cols}
        plain_delta = server.owner.call(3, "snapshot", **asked)
        runs_delta = server.owner.call(3, "snapshot", **asked, rows_format="runs")
        want_rows = [row for row in range(len(full)) if row % 3 == 0]
        changed = {row: cells for row, cells in member(plain_delta, "changed_rows") or []}
        if sorted(changed) != want_rows:
            wrong.append(f"the JSON delta names rows {sorted(changed)}, want {want_rows}")
        if member(runs_delta, "delta") is not True:
            wrong.append("the compact delta reply has no delta: true")
        try:
            got_delta = decode_rows(member(runs_delta, "styles"), member(runs_delta, "rows"), cols)
        except (Fail, TypeError, ValueError, IndexError) as error:
            wrong.append(f"delta: {error}")
            return
        if sorted(got_delta) != want_rows or any(got_delta[row] != full[row] for row in want_rows):
            wrong.append(f"the compact delta gives rows {sorted(got_delta)}, not the screen's rows {want_rows}")

    with_server(None, body)
    check("P7", not wrong, "; ".join(wrong))


def compact(value: Any) -> int:
    """Bytes of `value` as serde_json's compact form writes it (UTF-8, no spaces)."""
    return len(json.dumps(value, separators=(",", ":"), ensure_ascii=False).encode("utf-8"))


def p8_reply_size() -> None:
    """P8: the fixture screen's compact rows, byte for byte."""
    wrong: list[str] = []

    def body(server: Server) -> None:
        tab = server.print_file("\x1b[31m█\x1b[?25l".encode())
        conn = server.owner
        conn.seq += 1
        message = {"v": 3, "id": str(conn.seq), "op": "snapshot", "tab_id": tab, "rows_format": "runs"}
        conn.stream.sendall((json.dumps(message) + "\n").encode())
        line = conn.reader.readline(4 << 20)
        reply = json.loads(line)["result"]
        styles, rows = member(reply, "styles"), member(reply, "rows")
        size = compact(styles) + compact(rows)
        print(f"measured P8: styles and rows {size} bytes, the whole reply line {len(line)} bytes", flush=True)
        if styles != P8_STYLES:
            wrong.append(f"styles {styles}, want {P8_STYLES}")
        if size != P8_BYTES:
            wrong.append(f"styles and rows {size} bytes, want {P8_BYTES}")
        if len(line) >= 4000:
            wrong.append(f"the whole reply line is {len(line)} bytes, want under 4000")

    with_server(None, body)
    check("P8", not wrong, "; ".join(wrong))


def p9_server_refuses() -> None:
    """P9's server half: an unknown rows_format is refused."""
    wrong: list[str] = []

    def body(server: Server) -> None:
        tab = server.print_file(b"x")
        # null is not a value: an optional argument given as null is absent, as everywhere in the API.
        for value in ("cells", "RUNS", "", 7):
            conn = server.owner
            conn.seq += 1
            message = {"v": 3, "id": str(conn.seq), "op": "snapshot", "tab_id": tab, "rows_format": value}
            conn.stream.sendall((json.dumps(message) + "\n").encode())
            reply = json.loads(conn.reader.readline(4 << 20))
            error = reply.get("error") or {}
            # invalid_request: the API's code for every bad argument (the plan first said invalid_argument, a code
            # the API does not have; corrected 2026-12-07).
            if (error.get("code"), error.get("message")) != ("invalid_request", "unknown rows_format"):
                wrong.append(f"rows_format {value!r}: {reply.get('error') or 'answered'}")

    with_server(None, body)
    check("P9s", not wrong, "; ".join(wrong))


# ---------------------------------------------------------------- CPU against tmux (long runs)

TICK = os.sysconf("SC_CLK_TCK")
TMUX = shutil.which("tmux") or "/usr/bin/tmux"
END_MARK = b"P11-END"


def ticks(pid: int) -> int:
    """utime + stime of process `pid`, in clock ticks."""
    fields = Path(f"/proc/{pid}/stat").read_text(encoding="ascii").rsplit(")", 1)[1].split()
    return int(fields[11]) + int(fields[12])


class Sink:
    """A client program in a pseudo-terminal of 24 x 80 whose output is read and thrown away; it notes when the end
    mark has been drawn."""

    def __init__(self, argv: list[str], env: dict[str, str]) -> None:
        import fcntl
        import pty
        import struct
        import termios
        import threading

        self.master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 80, 0, 0))
        self.process = subprocess.Popen(
            argv, stdin=slave, stdout=slave, stderr=slave, env=env, start_new_session=True, close_fds=True
        )
        os.close(slave)
        self.seen = threading.Event()
        self.reader = threading.Thread(target=self._read, daemon=True)
        self.reader.start()

    def _read(self) -> None:
        tail = b""
        while True:
            try:
                data = os.read(self.master, 65536)
            except OSError:
                return
            if not data:
                return
            tail = (tail + data)[-4096:]
            if END_MARK in tail:
                self.seen.set()
                tail = b""

    def close(self) -> None:
        if self.process.poll() is None:
            self.process.terminate()
            try:
                self.process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait()
        os.close(self.master)


def waiting_script(path: Path) -> str:
    """A pane's program that waits for one Enter, prints `path` byte for byte, then the end mark, then waits."""
    return f"stty -opost; read _; cat '{path}'; printf '\\r\\nP11%sEND\\r\\n' -; exec sleep 3600"


def boltty_p11(data: Path) -> int:
    """The Boltty server's ticks for printing `data` in one pane with one attached client."""
    result = {}

    def body(server: Server) -> None:
        tab = server.owner.call(
            3,
            "session_new",
            name="p11",
            argv=["/bin/sh", "-c", waiting_script(data)],
            cwd=str(server.home),
            rows=24,
            cols=80,
        )["tab_id"]
        sink = Sink([str(ARGS.programs / "boltty-cli"), "attach", "p11", "--socket", str(server.sock)], server.env)
        try:
            time.sleep(3)
            start = ticks(server.pid)
            server.owner.call(3, "input", tab_id=tab, data=base64.b64encode(b"\r").decode())
            if not sink.seen.wait(1800):
                raise Fail("P11: the attached client never drew the end mark")
            result["ticks"] = ticks(server.pid) - start
        finally:
            sink.close()

    with_server(None, body)
    return result["ticks"]


def tmux_env(work: Path) -> dict[str, str]:
    return {
        "HOME": str(work),
        "PATH": "/usr/bin:/bin",
        "LANG": "C.UTF-8",
        "TERM": "xterm-256color",
        "TMUX_TMPDIR": str(work),
    }


def tmux_p11(data: Path) -> int:
    """The tmux server's ticks for printing `data` in one pane with one attached client."""
    work = Path(tempfile.mkdtemp(prefix="cpu22-tmux-", dir=TMP))
    sock, env = work / "t", tmux_env(work)
    tmux = [TMUX, "-S", str(sock), "-f", "/dev/null"]
    try:
        subprocess.run(
            [*tmux, "new-session", "-d", "-s", "p11", "-x", "80", "-y", "24", f'/bin/sh -c "{waiting_script(data)}"'],
            env=env,
            check=True,
        )
        sink = Sink([*tmux, "attach", "-t", "p11"], env)
        try:
            time.sleep(3)
            pid = int(
                subprocess.run(
                    [*tmux, "display-message", "-p", "#{pid}"], env=env, check=True, capture_output=True, text=True
                ).stdout
            )
            start = ticks(pid)
            subprocess.run([*tmux, "send-keys", "-t", "p11", "Enter"], env=env, check=True)
            if not sink.seen.wait(1800):
                raise Fail("P11: the tmux client never drew the end mark")
            return ticks(pid) - start
        finally:
            sink.close()
    finally:
        subprocess.run([*tmux, "kill-server"], env=env, check=False, capture_output=True)
        sweep(work)
        shutil.rmtree(work, ignore_errors=True)


def p11_per_mib() -> None:
    """P11: the server's CPU for a fixed amount of output, against tmux's."""
    data = ARGS.run / "p11.log"
    data.write_bytes(corpus.build_log(ARGS.p11_mib << 20))
    boltty, tmux = [], []
    for _ in range(ARGS.runs):
        boltty.append(boltty_p11(data))
        tmux.append(tmux_p11(data))
    data.unlink()
    b, t = sorted(boltty)[len(boltty) // 2], sorted(tmux)[len(tmux) // 2]
    print(
        f"measured P11: {ARGS.p11_mib} MiB, Boltty server ticks {boltty} (median {b}), tmux server {tmux} "
        f"(median {t}); {TICK} ticks a second",
        flush=True,
    )
    check("P11", b <= t, f"Boltty's server took {b} ticks (median), tmux's {t}: want at most tmux's")


def p12_fixed_rate() -> None:
    """P12: K = 8 panes repainting 30 times a second, Boltty's server against tmux's."""
    program = ARGS.run / "redraw.py"
    program.write_text(corpus.REDRAW, encoding="utf-8")
    command = f"exec python3 '{program}' 30"
    boltty, tmux = [], []
    for _ in range(ARGS.runs):

        def body(server: Server) -> None:
            for n in range(8):
                server.owner.call(
                    3,
                    "session_new",
                    name=f"r{n}",
                    argv=["/bin/sh", "-c", command],
                    cwd=str(server.home),
                    rows=24,
                    cols=80,
                )
            sink = Sink([str(ARGS.programs / "boltty-cli"), "attach", "r0", "--socket", str(server.sock)], server.env)
            try:
                time.sleep(5)
                start = ticks(server.pid)
                time.sleep(ARGS.p12_seconds)
                boltty.append(ticks(server.pid) - start)
            finally:
                sink.close()

        with_server(None, body)
        work = Path(tempfile.mkdtemp(prefix="cpu22-tmux-", dir=TMP))
        sock, env = work / "t", tmux_env(work)
        tmux_cmd = [TMUX, "-S", str(sock), "-f", "/dev/null"]
        try:
            for n in range(8):
                subprocess.run(
                    [*tmux_cmd, "new-session", "-d", "-s", f"r{n}", "-x", "80", "-y", "24", command],
                    env=env,
                    check=True,
                )
            sink = Sink([*tmux_cmd, "attach", "-t", "r0"], env)
            try:
                time.sleep(5)
                pid = int(
                    subprocess.run(
                        [*tmux_cmd, "display-message", "-p", "#{pid}"],
                        env=env,
                        check=True,
                        capture_output=True,
                        text=True,
                    ).stdout
                )
                start = ticks(pid)
                time.sleep(ARGS.p12_seconds)
                tmux.append(ticks(pid) - start)
            finally:
                sink.close()
        finally:
            subprocess.run([*tmux_cmd, "kill-server"], env=env, check=False, capture_output=True)
            sweep(work)
            shutil.rmtree(work, ignore_errors=True)
    b, t = sorted(boltty)[len(boltty) // 2], sorted(tmux)[len(tmux) // 2]
    print(
        f"measured P12: {ARGS.p12_seconds:g} s, Boltty server ticks {boltty} (median {b}), tmux server {tmux} "
        f"(median {t}); {TICK} ticks a second",
        flush=True,
    )
    check("P12", b <= t, f"Boltty's server took {b} ticks (median), tmux's {t}: want at most tmux's")


# ---------------------------------------------------------------- a window

WINDOW_CONFIG = """<?xml version="1.0"?>
<boltty version="1">
  <new_window_panes>1</new_window_panes>
  <restore_layout>false</restore_layout>
  <tab_style>vertical</tab_style>
  <tab_groups>none</tab_groups>
  <tools_panel>off</tools_panel>
  <cursor_blink>off</cursor_blink>
  <animations>false</animations>
  <post_ai>false</post_ai>
</boltty>
"""
FLOOD = "timeout 12 yes " + "x" * 79  # a program that prints without pause for 12 s
MEASURE_SECONDS = 10.0


class Window:
    """One boltty window on its own Xvfb, which starts its own session server on a private socket. The window writes
    every request it sends to the server into BOLTTY_REQUEST_LOG, one line "<op>" or "<op> <tab_id>"."""

    def __init__(self, programs: Path | None = None, sock: Path | None = None) -> None:
        """A window of the programs in `programs` (default --bin's). With `sock` it joins the server at that socket,
        which the gate started; without it the window starts its own server."""
        self.work = Path(tempfile.mkdtemp(prefix="cpu22-w-", dir=TMP))
        private_folder(self.work)
        self.procs: list[subprocess.Popen[bytes]] = []
        self.programs = programs or ARGS.programs
        self.own_server = sock is None
        self.sock = sock or self.work / "s"
        self.log = self.work / "requests.log"
        self.record = self.work / "record.jsonl"
        try:
            self._start()
        except BaseException:
            self.close()
            raise

    def _start(self) -> None:
        for name in ("home", "config", "data", "state", "cache", "run"):
            private_folder(self.work / name)
        (self.work / "home/.bashrc").write_text("unset PROMPT_COMMAND\nPS1='$ '\n", encoding="utf-8")
        mark_logo_shown(str(self.work / "state"))
        config = self.work / "config.xml"
        config.write_text(WINDOW_CONFIG, encoding="utf-8")
        xvfb, display = start_xvfb("1280x800x24")
        self.procs.append(xvfb)
        self.env = render_env(
            {
                "HOME": str(self.work / "home"),
                "PATH": "/usr/bin:/bin",
                "SHELL": "/bin/bash",
                "LANG": "C.UTF-8",
                "TZ": "UTC",
                "DISPLAY": display,
                "XDG_RUNTIME_DIR": str(self.work / "run"),
                "XDG_CONFIG_HOME": str(self.work / "config"),
                "XDG_DATA_HOME": str(self.work / "data"),
                "XDG_STATE_HOME": str(self.work / "state"),
                "XDG_CACHE_HOME": str(self.work / "cache"),
                "GSETTINGS_BACKEND": "memory",
                "GPUI_X11_SCALE_FACTOR": "1",
                "LP_NUM_THREADS": "4",
                "BOLTTY_REQUEST_LOG": str(self.log),
                "BOLTTY_CONTROL_RECORD": str(self.record),
                **({"BOLTTY_CONTROL_FAULT": ARGS.fault} if ARGS.fault else {}),
            }
        )
        errors = (self.work / "window.err").open("wb")
        window = subprocess.Popen(
            [str(self.programs / "boltty"), "--socket", str(self.sock), "--config", str(config), "--size", "1200x760"],
            env=self.env,
            cwd=self.work / "home",
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=errors,
        )
        self.procs.append(window)
        token = Path(f"{self.sock}.owner")
        until(lambda: window.poll() is not None or (self.sock.exists() and token.exists()), "window socket", 40)
        if window.poll() is not None:
            raise Fail(f"the window exited {window.returncode}")
        self.owner = Conn(self.sock)
        self.owner.call(3, "auth", token=token.read_text().strip())
        self.wid = until(
            lambda: subprocess.run(
                ["xdotool", "search", "--pid", str(window.pid)],
                env=self.env,
                capture_output=True,
                text=True,
                check=False,
            ).stdout.split(),
            "window id",
            40,
        )[0]
        self.first = until(self.panes, "the window's first pane", 20)[0]
        time.sleep(2)  # the shell's prompt

    def panes(self) -> list[str]:
        return [
            str(t.get("tab_id", t.get("id")) if isinstance(t, dict) else t)
            for t in self.owner.call(1, "list_tabs")["tabs"]
        ]

    def type(self, tab: str, text: str) -> None:
        self.owner.call(3, "input", tab_id=tab, data=base64.b64encode(text.encode()).decode())

    def new_tab(self) -> str:
        """Ctrl+Shift+T in the window: a new tab, shown; returns its pane."""
        known = set(self.panes())
        subprocess.run(["xdotool", "windowfocus", "--sync", self.wid], env=self.env, check=True)
        subprocess.run(["xdotool", "key", "ctrl+shift+t"], env=self.env, check=True)
        pane = until(lambda: [p for p in self.panes() if p not in known], "a new tab opens", 20)[0]
        time.sleep(2)
        return pane

    def requests(self, seconds: float) -> list[str]:
        """The window's request lines over the next `seconds`."""
        start = self.log.stat().st_size if self.log.exists() else 0
        time.sleep(seconds)
        with self.log.open("rb") as stream:
            stream.seek(start)
            return stream.read().decode("utf-8", "replace").splitlines()

    def alive(self) -> bool:
        return len(self.procs) > 1 and self.procs[1].poll() is None

    def notice(self) -> str | None:
        """The text of the pane's notice line (control record landmark "pane-notice", index 0), if one is shown."""
        text = None
        if self.record.exists():
            for line in self.record.read_text(encoding="utf-8", errors="replace").splitlines():
                try:
                    item = json.loads(line)
                except ValueError:
                    continue
                if item.get("record") == "landmark" and item.get("name") == "pane-notice" and item.get("index", 0) == 0:
                    drawn = item.get("box") not in (None, [0, 0, 0, 0])
                    text = item.get("text") if drawn else None
        return text

    def close(self) -> None:
        if hasattr(self, "owner"):
            self.owner.stream.close()
        for process in reversed(self.procs):
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait()
        if self.own_server:
            stop_processes(window_servers(self.sock))
        sweep(self.work)
        if not ARGS.keep:
            shutil.rmtree(self.work, ignore_errors=True)


def gate_lock() -> None:
    """Takes the window-gate lock for the rest of the run, unless the caller holds it."""
    if os.environ.get("BOLTTY_GATE_LOCK_HELD") == "1":
        return
    import fcntl

    path = os.environ.get("BOLTTY_GATE_LOCK") or str(TMP / "boltty-gate.lock")
    stream = open(path, "a")  # noqa: SIM115 - held open until the process ends
    fcntl.flock(stream, fcntl.LOCK_EX)
    os.environ["BOLTTY_GATE_LOCK_HELD"] = "1"
    globals()["_LOCK"] = stream


def ops(lines: list[str], op: str, tab: str | None = None) -> int:
    """How many request lines are `op` (for tab `tab`, when given)."""
    return sum(1 for line in lines if line.split(" ")[0] == op and (tab is None or line.split(" ")[1:2] == [tab]))


class Proxy:
    """A socket between a window and its server that passes every line through, and, once armed with a case, spoils
    each compact snapshot reply (one asked with rows_format) the way the case says. The server's owner token is put
    beside the proxy's socket, where the window looks for it."""

    def __init__(self, upstream: Path, path: Path) -> None:
        import socket
        import threading

        self.upstream, self.path, self.case = upstream, path, ""
        for suffix in (".owner", ".owner.lock"):  # the token, and the lock a client takes to read it
            shutil.copy2(f"{upstream}{suffix}", f"{path}{suffix}")
            os.chmod(f"{path}{suffix}", 0o600)
        self.listener = socket.socket(socket.AF_UNIX)
        self.listener.bind(str(path))
        os.chmod(path, 0o600)
        self.listener.listen(64)
        self.threading = threading
        self.accepting = threading.Thread(target=self._accept, daemon=True)
        self.accepting.start()

    def _accept(self) -> None:
        import socket

        while True:
            try:
                client, _ = self.listener.accept()
            except OSError:
                return
            server = socket.socket(socket.AF_UNIX)
            server.connect(str(self.upstream))
            asked: set[str] = set()
            self.threading.Thread(target=self._up, args=(client, server, asked), daemon=True).start()
            self.threading.Thread(target=self._down, args=(server, client, asked), daemon=True).start()

    def _up(self, client: Any, server: Any, asked: set[str]) -> None:
        for line in lines_of(client):
            try:
                message = json.loads(line)
                if message.get("op") == "snapshot" and message.get("rows_format") == "runs":
                    asked.add(str(message.get("id")))
            except ValueError:
                pass
            try:
                server.sendall(line)
            except OSError:
                return
        server.close()

    def _down(self, server: Any, client: Any, asked: set[str]) -> None:
        for line in lines_of(server):
            if self.case:
                try:
                    reply = json.loads(line)
                    if str(reply.get("id")) in asked and reply.get("ok"):
                        spoil(reply["result"], self.case)
                        line = (json.dumps(reply, separators=(",", ":"), ensure_ascii=False) + "\n").encode()
                except ValueError:
                    pass
            try:
                client.sendall(line)
            except OSError:
                return
        client.close()

    def close(self) -> None:
        """Ends the accept before the socket: closed under it, its thread would go on with the number the next proxy's
        socket gets and take that one's first connection."""
        import socket

        self.listener.shutdown(socket.SHUT_RDWR)
        self.accepting.join(5)
        self.listener.close()


def lines_of(stream: Any) -> Any:
    """The lines read from socket `stream` as they come; ends quietly when the socket is closed under it."""
    reader = stream.makefile("rb")
    while True:
        try:
            line = reader.readline()
        except OSError:
            return
        if not line:
            return
        yield line


P9_CASES = ("runs-short", "style-out-of-range", "text-short", "too-many-rows")


def spoil(result: dict[str, Any], case: str) -> None:
    """Breaks a compact snapshot reply the way `case` says (every reply keeps valid JSON)."""
    holder = result if "rows" in result else result.get("snapshot", {})
    rows, styles = holder.get("rows") or [], holder.get("styles") or []
    if not rows:
        return
    if case == "runs-short":  # the runs cover one cell less than the row
        runs = rows[0][2]
        runs[-1][0] -= 1
        if runs[-1][0] == 0:
            runs.pop()
    elif case == "style-out-of-range":
        rows[0][2][0][1] = len(styles)
    elif case == "text-short":
        rows[0][1] = rows[0][1][:-1]
    elif case == "too-many-rows":
        holder["rows"] = [[n, rows[0][1], rows[0][2]] for n in range(1001)]


def wait_for(condition: Callable[[], Any], seconds: float) -> Any:
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        value = condition()
        if value:
            return value
        time.sleep(0.1)
    return condition()


def p9_window() -> None:
    """P9w: a window given a bad compact reply shows the lost pane's line and goes on running."""
    gate_lock()
    wrong: list[str] = []
    want = "reading the pane: Invalid snapshot"
    for case in P9_CASES:

        def body(server: Server, case: str = case) -> None:
            proxy = Proxy(server.sock, server.work / "p")
            window = None
            try:
                window = Window(sock=server.work / "p")
                time.sleep(2)
                proxy.case = case
                window.type(window.first, "echo p9\r")
                seen = wait_for(window.notice, 6)
                time.sleep(1)
                print(f"measured P9w {case}: notice {seen!r}, window running {window.alive()}", flush=True)
                if seen != want:
                    wrong.append(f"{case}: the pane's notice is {seen!r}, want {want!r}")
                if not window.alive():
                    wrong.append(f"{case}: the window ended")
            finally:
                if window:
                    window.close()
                proxy.close()

        with_server(None, body)
    check("P9w", not wrong, "; ".join(wrong))


def drawn_on(window: Window, mark: str) -> str:
    """'' when the window keeps drawing its pane after `mark` is typed (snapshot requests, no lost-pane line), else
    what went wrong."""
    start = window.log.stat().st_size if window.log.exists() else 0
    window.type(window.first, f"echo {mark}\r")
    time.sleep(4)
    with window.log.open("rb") as stream:
        stream.seek(start)
        snapshots = ops(stream.read().decode("utf-8", "replace").splitlines(), "snapshot")
    notice = window.notice()
    problems = []
    if snapshots == 0:
        problems.append("no snapshot request after the typing")
    if notice:
        problems.append(f"the pane shows {notice!r}")
    if not window.alive():
        problems.append("the window ended")
    return ", ".join(problems)


def attach_draws(cli: Path, server: Server, name: str) -> str:
    """'' when `cli attach` draws what a session prints after it attached, else what went wrong."""
    tab = server.owner.call(
        3,
        "session_new",
        name=name,
        argv=["/bin/sh", "-c", "read _; printf 'P11%sEND' -; exec sleep 3600"],
        cwd=str(server.home),
        rows=24,
        cols=80,
    )["tab_id"]
    sink = Sink([str(cli), "attach", name, "--socket", str(server.sock)], server.env)
    try:
        time.sleep(3)
        server.owner.call(3, "input", tab_id=tab, data=base64.b64encode(b"\r").decode())
        return "" if sink.seen.wait(10) else "the client did not draw what the session printed"
    finally:
        sink.close()


def p10_mixed() -> None:
    """P10: windows and attach clients across a dev.4 and a new build."""
    if not ARGS.dev4 or not (ARGS.dev4 / "boltty").is_file() or not (ARGS.dev4 / "boltty-cli").is_file():
        raise Fail("P10 needs --dev4 with dev.4's boltty, boltty-cli and boltty-server")
    gate_lock()
    wrong: list[str] = []

    def new_window(server: Server) -> None:
        window = Window(sock=server.sock)
        try:
            problem = drawn_on(window, "p10a")
            if problem:
                wrong.append(f"new window, dev.4 server: {problem}")
        finally:
            window.close()

    def old_window(server: Server) -> None:
        window = Window(programs=ARGS.dev4, sock=server.sock)
        try:
            problem = drawn_on(window, "p10b")
            if problem:
                wrong.append(f"dev.4 window, new server: {problem}")
        finally:
            window.close()

    def new_attach(server: Server) -> None:
        problem = attach_draws(ARGS.programs / "boltty-cli", server, "p10c")
        if problem:
            wrong.append(f"new boltty-cli attach, dev.4 server: {problem}")

    def old_attach(server: Server) -> None:
        problem = attach_draws(ARGS.dev4 / "boltty-cli", server, "p10d")
        if problem:
            wrong.append(f"dev.4 boltty-cli attach, new server: {problem}")

    dev4_server = ARGS.dev4 / "boltty-server"
    with_server(None, new_window, program=dev4_server)
    with_server(None, old_window)
    with_server(None, new_attach, program=dev4_server)
    with_server(None, old_attach)
    check("P10", not wrong, "; ".join(wrong))


def p6_gather() -> None:
    """P6 and P6h, one window."""
    gate_lock()
    window = Window()
    try:
        if wanted("P6"):
            window.type(window.first, FLOOD + "\r")
            time.sleep(1.0)
            lines = window.requests(MEASURE_SECONDS)
            asks, snapshots = ops(lines, "window_changes"), ops(lines, "snapshot")
            print(f"measured P6: {asks} window_changes, {snapshots} snapshots in {MEASURE_SECONDS:g} s", flush=True)
            check(
                "P6",
                asks <= 2 * snapshots + 10 and snapshots >= 50,
                f"{asks} window_changes against {snapshots} snapshots, want at most 2 per snapshot plus 10 "
                f"(and at least 50 snapshots: the shown pane is drawn)",
            )
            time.sleep(3.0)  # the flood ends (12 s)
        if wanted("P6h"):
            hidden = window.first
            window.new_tab()
            window.type(hidden, FLOOD + "\r")
            time.sleep(1.0)
            lines = window.requests(MEASURE_SECONDS)
            asks = ops(lines, "window_changes", hidden)
            print(f"measured P6h: {asks} window_changes for the hidden pane in {MEASURE_SECONDS:g} s", flush=True)
            check("P6h", asks <= 50, f"{asks} window_changes for the hidden flooding pane, want at most 50")
    finally:
        window.close()


# ---------------------------------------------------------------- main


def main() -> int:
    parser = argparse.ArgumentParser(description=(__doc__ or "").split("\n", 1)[0])
    parser.add_argument("--bin", required=True, type=Path, help="folder with boltty-server, boltty-cli (and boltty)")
    parser.add_argument("--only", default="", help="checks to run, comma separated")
    parser.add_argument("--fault", default="", help="planted fault, set for the server and the windows")
    parser.add_argument("--record", default="", help="write golden files for these checks (P2, P3) instead")
    parser.add_argument("--keep", action="store_true", help="keep the run's folders")
    parser.add_argument("--p11-mib", type=int, default=256, help="P11's output in MiB (default 256)")
    parser.add_argument("--p12-seconds", type=float, default=30.0, help="P12's measured seconds (default 30)")
    parser.add_argument("--runs", type=int, default=3, help="P11 and P12 runs of each side (default 3)")
    parser.add_argument("--dev4", type=Path, help="folder with a v2.2.0-dev.4 boltty-server (P5)")
    parser.add_argument("--release21", type=Path, help="folder with a 2.1.0 boltty-server (P5)")
    parser.parse_args(namespace=ARGS)
    ARGS.only = {name for name in ARGS.only.split(",") if name}
    if unknown := ARGS.only - {*(f"P{number}" for number in range(1, 13)), "P6h", "P9s", "P9w"}:
        parser.error(f"unknown checks: {', '.join(sorted(unknown))}")
    record = {name for name in ARGS.record.split(",") if name}
    if ARGS.fault and ARGS.fault not in FAULTS:
        parser.error(f"unknown fault {ARGS.fault}; known: {', '.join(FAULTS)}")
    if record - {"P2", "P3"}:
        parser.error("--record takes P2 and P3")
    run = Path(tempfile.mkdtemp(prefix="cpu22-run-", dir=TMP))
    try:
        ARGS.run = run
        ARGS.programs = run / "bin"
        ARGS.programs.mkdir()
        for name in ("boltty-server", "boltty-cli", "boltty"):
            if (ARGS.bin / name).is_file():
                shutil.copy2(ARGS.bin / name, ARGS.programs / name)
        if not (ARGS.programs / "boltty-server").is_file():
            parser.error(f"no boltty-server in {ARGS.bin}")
        if record:
            if "P2" in record:
                p2_states(record=True)
            if "P3" in record:
                p3_masked_blocks(record=True)
            return 0
        checks: list[tuple[str, Callable[[], None]]] = [
            ("P1", lambda: p1_body_run()),
            ("P2", lambda: p2_states(record=False)),
            ("P3", lambda: p3_masked_blocks(record=False)),
            ("P4", p4_cut_blocks),
            ("P5", p5_handover),
            ("P7", p7_rows_decode),
            ("P8", p8_reply_size),
            ("P9s", p9_server_refuses),
        ]
        # The long runs, against tmux: only when asked for by name (they wait for a quiet, strong machine).
        checks += [(name, run) for name, run in (("P11", p11_per_mib), ("P12", p12_fixed_rate)) if name in ARGS.only]
        if wanted("P6") or wanted("P6h"):
            checks.append(("P6", p6_gather))
        checks += [("P9w", p9_window), ("P10", p10_mixed)]
        for name, run_check in checks:
            if wanted(name) or (name == "P6" and wanted("P6h")):
                try:
                    run_check()
                except Fail as error:
                    check(name, False, str(error))
    finally:
        shutil.rmtree(run, ignore_errors=True)
    ok = bool(RESULTS) and all(result for _, result, _ in RESULTS)
    print("PASS" if ok else "FAIL")
    return 0 if ok else 1


def p1_body_run() -> None:
    folder = Path(tempfile.mkdtemp(prefix="cpu22-count-", dir=TMP))
    try:
        with_server({"BOLTTY_PARSE_COUNT": str(folder / "parse.count")}, lambda server: p1_body(server, folder))
    finally:
        shutil.rmtree(folder, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
