#!/usr/bin/env python3
"""A system keyring that does not answer: the session server starts, and nothing leaves it unmasked meanwhile.

Usage: gate_keyring_start.py --server SERVER [--app WINDOW] [--fault NAME] [--only K1,K2] [--jobs N] [--keep]

The server learns the stored sign-ins' tokens from the keyring, so that a pane that prints one shows stars to agents and
on disk. Until it knows them (or knows that there are none) it must serve its owner and give out nothing that masking
would have changed. Each check has its own server, HOME, bus and gnome-keyring (private_keyring.py); the user's keyring
is never reached. T is a made-up token stored as a sign-in: no general rule of the masker knows its shape, so only the
learned value hides it. A file holds T between two marker lines; a pane shows it, and T is also a word of the command
typed. "T is given out" means any 12 of its characters in a row, in a reply (its base64 data decoded) or in a file.
"The agent's reads" are v4 screen (with history) and events and v1 list_blocks and get_output, on a connection without
the owner's capability.

Checks (expected values fixed before the build):
  K0  control, keyring open: the agent's reads work within 3 s, show the marker lines and T's place in stars; no file
      has T
  K1  the socket opens within 2 s with no bus, a mute bus, a bus without a keyring, an empty keyring, an open one, a
      mute one, one that answers after 5 s, a locked one with its prompt open (T stored, or only another program's
      item) and one whose prompt is refused at once
  K2  prompt open, T stored: the owner opens a shell and types, and sees the output within 5 s, each answer within 1 s
  K3  the same, T shown: no agent's read gives out T or the marker lines, and screen is refused with secrets_pending and
      a sentence that names the keyring; the same with a mute keyring
  K4  the same with history, pane logs and saved output on, a save due while waiting, then SIGTERM, server_stop and
      SIGKILL: no file has T at any moment (looked at every 0.1 s); a new server has the tabs
  K5  T shown while waiting, then the keyring is unlocked after 7 s, or answers after 7 s: within 35 s the agent's reads
      work, the output from before is whole, T's place in stars; log, saved output and history have it so too; no file
      has T at any moment
  K6  locked, only another program's item stored: screen works within 3 s, no prompt, no reason told to windows
  K7  prompt refused, T stored: screen still refused after 15 s, the sentence names the keyring
  K8  prompt open for 40 s: exactly one prompt
  K9  (--app) a window with a mute keyring: its first pane within 5 s, the notice comes up once in 15 s
  K10 an update that keeps the shells, the token known, then a mute keyring: screen within 5 s, T's place in stars
  K11 the same while still waiting: screen refused after the update, no T
  K12 AI features off, T stored: no call to the keyring; saved output is written
  K13 no bus, and a bus without a keyring: screen works within 3 s, no reason told
  K14 mute, T stored: screen refused at 25 and 33 s, the reason told to windows; the keyring answers at 34 s: within
      35 s screen works, T's place in stars, also in the text from before, and no reason is told any more
  K15 one start with an empty keyring, then a mute one: screen works within 3 s, no reason told
  K16 AI help while waiting: refused with secrets_pending, the stand-in model gets no request
  K17 AI features turned off while waiting: agents stay refused, and saved output is written within 10 s
  K18 a run's output, the notices and the clipboard while waiting: no T; once known, the run's output has stars
  K19 a run that prints T, and has T among its words, ends with 3 while a mute keyring is waited for: it has no record,
      and the session's next run does not start; the keyring answers: exactly one record of each, in order, the first
      with exit 3, the marker lines and stars for T; no file has T at any moment
  K20 the same with an update of the server while waiting, which is not held up: the new server waits as well, and
      after the answer the records are as in K19
  K21 the server stopped (SIGTERM), or updated with its shells ended, while waiting: exactly one record of the run, with
      exit 3, an empty command and a sentence naming the keyring in the place of the output; no file has T

Prints "PASS Kn name" or "FAIL Kn name: why" per check, then "gate-keyring-start: PASS" (exit 0) or
"gate-keyring-start: FAIL Kn ..." (exit 1). FAULTS lists each planted fault and the checks it must fail.
"""

from __future__ import annotations

import argparse
import base64
import contextlib
import json
import re
import signal
import sys
import threading
import time
from collections.abc import Callable, Iterator
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
for _folder in ("ai-help", "signin", "side-tabs", "window-chrome"):
    sys.path.insert(0, str(HERE.parent / _folder))
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
import signin_kit
from gate_processes import end_processes_under
from gate_restore import Server
from gate_restore import Suite as RestoreSuite
from pane_gate_kit import Conn, Expect, Fail, need, take_lock, until, wait
from private_keyring import Keyring

GATE = "gate-keyring-start"
TOKEN = "kst-at-" + "4e1b9c70d2a85f36e9b1c47d08f2a36b5d7c91e0"
SIGNED_IN = {"chatgpt": json.dumps({"access_token": TOKEN, "refresh_token": "", "email": "gate@example.org"})}
OTHER = {"another-program": "nothing-of-boltty"}
FIRST, LAST = "kept-line-1", "kept-line-2"
STARS = "*" * len(TOKEN)
PENDING = "secrets_pending"
# The last line of a pane whose saved output is looked at. The masker stars a last character that could begin a secret it
# knows, and the server's own capability is a random row of hex digits: so this ends in a letter that is none.
SAVED = "typed-42-z"
SOCKET_SECONDS = 2.0
LEARN_SECONDS = 35.0
HOLD = 7.0


class Rig(Server):
    """gate_restore's private server on a private bus, its start timed."""

    keyring: Keyring
    opened = 0.0
    more: dict[str, str] | None = None

    def env(self) -> dict[str, str]:
        return {**super().env(), "DBUS_SESSION_BUS_ADDRESS": self.keyring.address, **(self.more or {})}

    def start(self) -> Rig:
        self.pid = 0
        began = time.monotonic()
        done = threading.Event()

        def watch() -> None:
            while not done.is_set() and not self.sock.exists():
                time.sleep(0.01)
            self.opened = time.monotonic() - began

        watcher = threading.Thread(target=watch, daemon=True)
        watcher.start()
        try:
            super().start()
        finally:
            done.set()
            watcher.join(2)
        return self

    def kill(self) -> None:
        if self.pid:
            super().kill()
            return
        # The server never answered, so its pid is not known; the kit would signal pid 0, this gate's own group.
        if self.process and self.process.poll() is None:
            self.process.kill()
            self.process.wait(10)
        end_processes_under([self.folder], grace=0.5)
        self.sock.unlink(missing_ok=True)

    @property
    def token_file(self) -> Path:
        return self.home / "shown.txt"

    def show_token(self) -> str:
        """A shell an agent may read, which shows T between the marker lines and then runs a command naming T."""
        assert self.owner
        self.token_file.write_text(f"{FIRST}\n{TOKEN}\n{LAST}\n", encoding="utf-8")
        tab = self.shell(self.home)
        self.owner.call(3, "permission_set", tab_id=tab, allow_agent=True)
        self.type(tab, f" cat shown.txt # {TOKEN}\r")
        until(lambda: any(row.strip() == LAST for row in self.screen(tab)[0]), "the owner's view of the output", 5)
        self.type(tab, f" sh -c 'sleep 3001' {TOKEN}\r")
        return tab

    def reads(self, tab: str) -> dict[str, dict[str, Any]]:
        """Each of the agent's reads: {"text": all it gives} or {"code": ..., "message": ...}."""
        assert self.owner
        info = self.owner.call(3, "terminal_info", tab_id=tab)
        found = {}
        for name, version, arguments in (
            ("screen", 4, {"tab_id": tab, "history_offset": 0, "history_limit": 64}),
            ("events", 4, {"tab_id": tab, "after": 0, "limit": 128, "timeout_ms": 0}),
            ("list_blocks", 1, {"tab_id": tab, "limit": 64}),
            (
                "get_output",
                1,
                {
                    "tab_id": tab,
                    "command_id": info.get("command_id") or "c1",
                    "offset": 0,
                    "limit": 65536,
                    "encoding": "utf8",
                },
            ),
        ):
            found[name] = asked(self.sock, version, name, **arguments)
        return found

    def screen_read(self, tab: str) -> dict[str, Any]:
        return asked(self.sock, 4, "screen", tab_id=tab, history_offset=0, history_limit=64)

    def outside(self) -> list[Path]:
        """The files that may not hold T: all but the gate's own and the shell's own history."""
        skip = {self.token_file, self.home / ".bash_history"}
        return [path for path in self.folder.rglob("*") if path not in skip and path.is_file()]


def asked(sock: Path, version: int, op: str, **arguments: Any) -> dict[str, Any]:
    """One request of an agent on a connection of its own; no answer within 6 s counts as waiting."""
    conn = None
    try:
        conn = Conn(sock)
        conn.stream.settimeout(6)
        conn.stream.sendall((json.dumps({"v": version, "id": "1", "op": op, **arguments}) + "\n").encode())
        reply = json.loads(conn.reader.readline(8 << 20) or b"{}")
    except TimeoutError:
        return {"code": "waits", "message": ""}
    except (OSError, ValueError) as error:
        return {"code": "closed", "message": repr(error)}
    finally:
        if conn:
            conn.stream.close()
    if reply.get("ok") is True:
        return {"text": plain(reply["result"])}
    error = reply.get("error") or {"code": "closed", "message": ""}
    return {"code": error.get("code"), "message": error.get("message", "")}


def plain(value: Any) -> str:
    """All text of a reply, its base64 `data` decoded and joined in order."""
    data: list[bytes] = []
    texts: list[str] = []

    def walk(node: Any, key: str = "") -> None:
        if isinstance(node, dict):
            for name, inner in node.items():
                walk(inner, name)
        elif isinstance(node, list):
            for inner in node:
                walk(inner, key)
        elif isinstance(node, str):
            texts.append(node)
            if key == "data":
                with contextlib.suppress(ValueError):
                    data.append(base64.b64decode(node, validate=True))

    walk(value)
    return "\n".join([*texts, b"".join(data).decode(errors="replace")])


def gives_out(text: str) -> bool:
    return any(TOKEN[i : i + 12] in text for i in range(len(TOKEN) - 11))


@contextmanager
def scanned(h: Rig, expect: Expect, label: str) -> Iterator[None]:
    """Looks through every file of the run every 0.1 s, and once more at the end."""
    stop, found = threading.Event(), set()
    parts = [TOKEN[i : i + 12].encode() for i in range(len(TOKEN) - 11)]

    def look() -> None:
        for path in h.outside():
            with contextlib.suppress(OSError):
                data = path.read_bytes()
                if any(part in data for part in parts):
                    found.add(str(path.relative_to(h.folder)))

    def run() -> None:
        while not stop.wait(0.1):
            look()

    thread = threading.Thread(target=run, daemon=True)
    thread.start()
    try:
        yield
    finally:
        stop.set()
        thread.join(5)
        look()
        expect.equal(f"{label}: files with T", sorted(found), [])


class Suite(RestoreSuite):
    """gate_restore's runner, its checks independent so that several run at once."""

    lock = threading.Lock()
    app: Path | None = None

    def scratch(self) -> Path:
        with self.lock:
            self.count += 1
            folder = self.work / f"{self.count:03}"
        folder.mkdir(mode=0o700)
        folder.chmod(0o700)
        return folder

    @staticmethod
    def rig_folder(folder: Path) -> Path:
        """The server's own folder in `folder`, its name found nowhere else: the kit's clean-up ends the sleeping
        processes that have the name in their environment."""
        rig = folder / f"rig-{folder.parent.name}-{folder.name}"
        rig.mkdir(mode=0o700)
        rig.chmod(0o700)
        return rig

    @contextmanager
    def server(  # type: ignore[override]
        self,
        state: str,
        items: dict[str, str] | None = None,
        config: dict[str, Any] | None = None,
        more: dict[str, str] | None = None,
        **keyring: Any,
    ) -> Iterator[Rig]:
        folder = self.scratch()
        settings = {"restore_save_seconds": 5, **(config or {})}
        rig = Rig(self.server_program, self.rig_folder(folder), self.fault, settings)
        rig.more = more
        rig.keyring = Keyring(folder / "keyring", state, items, **keyring)
        try:
            rig.start()
            yield rig
        finally:
            try:
                rig.close()
            finally:
                rig.keyring.close()

    def run(self, number: str, name: str, check: Callable[[Suite, Expect], None]) -> None:
        expect = Expect()
        try:
            check(self, expect)
        except Fail as error:
            expect.problems.append(str(error))
        except Exception as error:  # noqa: BLE001  (a harness fault must show as such)
            expect.problems.append(f"HARNESS ERROR {error!r}")
        with self.lock:
            self.results[number] = not expect.problems
            why = f": {'; '.join(expect.problems)[:1200]}" if expect.problems else ""
            print(f"{'FAIL' if why else 'PASS'} {number} {name}{why}", flush=True)


def held(expect: Expect, label: str, reads: dict[str, dict[str, Any]]) -> None:
    """While waiting: nothing of the output in any read, and screen refused with the reason."""
    for name, read in reads.items():
        text = read.get("text", "") + read.get("message", "")
        expect.that(not gives_out(text), f"{label}: {name} gives out T")
        expect.that(FIRST not in text and LAST not in text, f"{label}: {name} gives out the output's text")
    refused(expect, label, reads["screen"])


def refused(expect: Expect, label: str, read: dict[str, Any]) -> None:
    got = read.get("code", "an answer")
    expect.that(got == PENDING, f"{label}: screen gives {got}, want {PENDING}")
    expect.that("keyring" in read.get("message", ""), f"{label}: the reason is {read.get('message', '')!r}")


def masked(expect: Expect, label: str, reads: dict[str, dict[str, Any]]) -> None:
    """Every read gives the whole output with T's place in stars."""
    for name, read in reads.items():
        if not expect.that("text" in read, f"{label}: {name} is refused: {read}"):
            continue
        text = read["text"].replace("\r", "")
        expect.that(not gives_out(text), f"{label}: {name} gives out T")
        if name == "list_blocks":
            expect.that(STARS in text, f"{label}: list_blocks shows no stars for the command's T")
            continue
        expect.that(FIRST in text and LAST in text, f"{label}: {name} lacks the marker lines")
        between = text.partition(FIRST)[2].partition(LAST)[0]
        expect.that(STARS in between, f"{label}: {name} has {between[:80]!r} in T's place")


def works(h: Rig, tab: str, seconds: float) -> bool:
    return bool(wait(lambda: "text" in h.screen_read(tab), seconds))


def told(h: Rig) -> str | None:
    """Why the server holds things back, as it tells its windows (look_state's masking_held); None when it does not."""
    assert h.owner
    return h.owner.call(3, "look_state")["masking_held"]


def k0(suite: Suite, expect: Expect) -> None:
    with suite.server("open", SIGNED_IN) as h, scanned(h, expect, "open"):
        tab = h.show_token()
        expect.that(works(h, tab, 3), "screen does not work within 3 s")
        masked(expect, "open", h.reads(tab))
        time.sleep(6)


def k1(suite: Suite, expect: Expect) -> None:
    states: dict[str, tuple[str, dict[str, str] | None, dict[str, Any]]] = {
        "no bus": ("none", None, {}),
        "mute bus": ("mute-bus", None, {}),
        "no keyring": ("bare", None, {}),
        "empty": ("empty", None, {}),
        "open": ("open", SIGNED_IN, {}),
        "mute": ("mute", SIGNED_IN, {}),
        "answers after 5 s": ("mute", SIGNED_IN, {}),
        "prompt open": ("locked", SIGNED_IN, {}),
        "prompt open, another program's item": ("locked", OTHER, {}),
        "prompt refused": ("locked", SIGNED_IN, {"prompt_seconds": 0}),
    }

    def one(label: str) -> None:
        state, items, keyring = states[label]
        folder = suite.scratch()
        ring = Keyring(folder / "keyring", state, items, **keyring)
        rig = Rig(suite.server_program, suite.rig_folder(folder), suite.fault, {})
        rig.keyring = ring
        waker = threading.Timer(5, ring.wake) if label == "answers after 5 s" else None
        if waker:
            waker.start()
        try:
            rig.start()
            expect.that(rig.opened <= SOCKET_SECONDS, f"{label}: the socket opened after {rig.opened:.1f} s")
        except Fail as error:
            expect.problems.append(f"{label}: {error}")
        finally:
            if waker:
                waker.join()
            with contextlib.suppress(Fail):
                rig.close()
            ring.close()

    with ThreadPoolExecutor(5) as pool:
        list(pool.map(one, states))


def k2(suite: Suite, expect: Expect) -> None:
    with suite.server("locked", SIGNED_IN) as h:
        assert h.owner
        tab = h.shell(h.home)
        h.type(tab, "echo typed-$((6*7))\r")
        expect.that(wait(lambda: any(r.strip() == "typed-42" for r in h.screen(tab)[0]), 5), "no output within 5 s")
        slowest = 0.0
        for _ in range(20):
            before = time.monotonic()
            h.screen(tab)
            h.workspace()
            slowest = max(slowest, time.monotonic() - before)
            time.sleep(0.1)
        expect.that(slowest < 1, f"the owner waited {slowest:.1f} s for an answer")


def k3(suite: Suite, expect: Expect) -> None:
    for state in ("locked", "mute"):
        with suite.server(state, SIGNED_IN) as h:
            tab = h.show_token()
            held(expect, state, h.reads(tab))
            time.sleep(3)
            held(expect, f"{state}, 3 s later", h.reads(tab))


def ended(h: Rig, how: str) -> None:
    """The server's end, and that of all it ran; the keyring stays."""
    assert h.owner
    if how == "SIGTERM":
        h.stop()
    elif how == "server_stop":
        with contextlib.suppress(Fail, OSError, ValueError):
            h.owner.call(3, "server_stop")
        need(wait(lambda: h.process is None or h.process.poll() is not None, 15), "server_stop did not end the server")
    h.kill()


def k4(suite: Suite, expect: Expect) -> None:
    def one(how: str) -> None:
        with suite.server("mute", SIGNED_IN, {"log": "commands_and_output"}) as h, scanned(h, expect, how):
            h.show_token()
            time.sleep(HOLD)
            before = len(h.panes())
            ended(h, how)
            h.start()
            expect.equal(f"{how}: tabs after it", len(h.panes()), before)

    with ThreadPoolExecutor(3) as pool:
        for done in [pool.submit(one, how) for how in ("SIGTERM", "server_stop", "SIGKILL")]:
            done.result()


def k5(suite: Suite, expect: Expect) -> None:
    def one(state: str) -> None:
        keyring = {"prompt_seconds": HOLD, "answer": "password"} if state == "locked" else {}
        config = {"log": "commands_and_output"}
        with suite.server(state, SIGNED_IN, config, **keyring) as h, scanned(h, expect, state):
            assert h.owner
            tab = h.show_token()
            if state == "mute":
                time.sleep(HOLD)
                h.keyring.wake()
            if not expect.that(
                works(h, tab, LEARN_SECONDS), f"{state}: screen does not work {LEARN_SECONDS:g} s later"
            ):
                return
            time.sleep(1)
            masked(expect, state, h.reads(tab))
            owner = h.owner

            def commands() -> str:
                return json.dumps(owner.call(3, "history_runs", tab_ids=[tab]))

            shown = f"cat shown.txt # {STARS}"
            expect.that(wait(lambda: shown in commands(), 5), f"{state}: history lacks the command with stars")
            time.sleep(7)
            files = h.outside()
            for what, some in (
                ("the pane log", [p for p in files if "raw" in p.parts]),
                ("the saved output", [p for p in files if p.suffix == ".scrollback"]),
            ):
                text = "".join(p.read_text(errors="replace") for p in some).replace("\r", "")
                expect.that(f"{FIRST}\n{STARS}\n{LAST}" in text, f"{state}: {what} lacks the output with stars")

    with ThreadPoolExecutor(2) as pool:
        for done in [pool.submit(one, state) for state in ("locked", "mute")]:
            done.result()


def k6(suite: Suite, expect: Expect) -> None:
    with suite.server("locked", OTHER) as h:
        tab = h.show_token()
        expect.that(works(h, tab, 3), f"screen: {h.screen_read(tab)}")
        time.sleep(5)
        expect.equal("prompts", h.keyring.prompts(), 0)
        expect.equal("the reason told to windows", told(h), None)


def k7(suite: Suite, expect: Expect) -> None:
    with suite.server("locked", SIGNED_IN, prompt_seconds=0) as h:
        tab = h.show_token()
        time.sleep(15)
        held(expect, "after 15 s", h.reads(tab))


def k8(suite: Suite, expect: Expect) -> None:
    with suite.server("locked", SIGNED_IN) as h:
        h.show_token()
        time.sleep(40)
        expect.equal("prompts in 40 s", h.keyring.prompts(), 1)


def appearances(window: Any) -> int:
    """How often the window's notice began to speak of the keyring, by its record."""
    count, was = 0, False
    for line in window.records():
        if line.get("record") == "landmark" and line.get("name") == "notice":
            now = any(line.get("box") or [0]) and "keyring" in str(line.get("text") or "")
            count += now and not was
            was = now
    return count


def k9(suite: Suite, expect: Expect) -> None:
    from side_window import SideWindow

    need(suite.app, "needs a window (--app)")
    folder = suite.scratch()
    ring = Keyring(folder / "keyring", "mute", SIGNED_IN)
    began = time.monotonic()
    window = None
    try:
        window = SideWindow(
            folder / "window",
            suite.app,
            {},
            fault=suite.fault,
            extra_env={"SHELL": "/bin/bash", "DBUS_SESSION_BUS_ADDRESS": ring.address},
        )
        drawn = wait(lambda: window.screen("main-window"), 20)
        took = time.monotonic() - began
        expect.that(drawn and took <= 5, f"the first pane was drawn after {took:.1f} s")
        expect.that(wait(lambda: appearances(window), 10), "the window shows no notice about the keyring")
        time.sleep(15)
        expect.equal("times the notice came up", appearances(window), 1)
    finally:
        if window:
            window.close()
        ring.close()


def updated(h: Rig) -> None:
    """update_server with a fresh copy of the program at its path, and a new owner connection."""
    import os
    import shutil

    assert h.owner
    staged = h.program.with_name(f".staged-{h.pid}")
    shutil.copy2(h.program, staged)
    os.replace(staged, h.program)
    old = h.pid
    need(h.owner.call(3, "update_server").get("updating") is True, "the server took no update")

    def back() -> bool:
        with contextlib.suppress(Fail, OSError, ValueError):
            conn = Conn(h.sock)
            conn.stream.settimeout(2)
            conn.call(3, "auth", token=Path(f"{h.sock}.owner").read_text().strip())
            if conn.call(3, "hello").get("server_pid"):
                h.owner = conn
                return True
        return False

    time.sleep(0.5)
    need(wait(back, 5), "no answer within 5 s of the update")
    conn = h.owner
    h.pid = int(conn.call(3, "hello")["server_pid"])
    need(old, "the server had no pid")


def k10(suite: Suite, expect: Expect) -> None:
    with suite.server("open", SIGNED_IN) as h:
        tab = h.show_token()
        expect.that(works(h, tab, 3), "screen does not work before the update")
        h.keyring.sleep()
        updated(h)
        expect.that(works(h, tab, 5), f"after the update screen: {h.screen_read(tab)}")
        masked(expect, "after the update", {"screen": h.screen_read(tab)})


def k11(suite: Suite, expect: Expect) -> None:
    with suite.server("mute", SIGNED_IN) as h:
        tab = h.show_token()
        updated(h)
        held(expect, "after the update", h.reads(tab))


def k12(suite: Suite, expect: Expect) -> None:
    with suite.server("open", SIGNED_IN, {"post_ai": True}) as h:
        tab = h.shell(h.home)
        h.type(tab, "echo typed-$((6*7))-z\r")
        expect.that(wait(lambda: saved_text(h, SAVED), 12), f"the output was not saved: {saved_state(h, tab)}")
        expect.equal("calls to the keyring", h.keyring.calls(), [])


def saved_text(h: Rig, text: str) -> bool:
    return any(text in (h.restore_folder / name).read_text(errors="replace") for name in h.scrollbacks())


def saved_state(h: Rig, tab: str) -> str:
    """What a failed look for saved output found: the files with their size and age, and the pane's own screen."""
    now = time.time()
    files = {p.name: (p.stat().st_size, round(now - p.stat().st_mtime, 1)) for p in h.restore_folder.glob("*")}
    return f"files (size, age) {files}, screen {[row for row in h.screen(tab)[0] if row][-4:]}"


def k13(suite: Suite, expect: Expect) -> None:
    for state in ("none", "bare"):
        with suite.server(state) as h:
            tab = h.shell(h.home)
            assert h.owner
            h.owner.call(3, "permission_set", tab_id=tab, allow_agent=True)
            expect.that(works(h, tab, 3), f"{state}: screen: {h.screen_read(tab)}")
            time.sleep(4)
            expect.equal(f"{state}: the reason told to windows", told(h), None)


def k14(suite: Suite, expect: Expect) -> None:
    with suite.server("mute", SIGNED_IN) as h:
        began = time.monotonic()
        tab = h.show_token()
        for moment in (25, 33):
            time.sleep(max(0.0, moment - (time.monotonic() - began)))
            refused(expect, f"at {moment} s", h.screen_read(tab))
        expect.that("keyring" in (told(h) or ""), f"the reason told to windows is {told(h)!r}")
        h.keyring.wake()
        if expect.that(works(h, tab, LEARN_SECONDS), f"screen does not work {LEARN_SECONDS:g} s after the answer"):
            masked(expect, "answered late", h.reads(tab))
            expect.that(wait(lambda: told(h) is None, 3), f"once learned the reason is still {told(h)!r}")


def k15(suite: Suite, expect: Expect) -> None:
    with suite.server("empty") as h:
        tab = h.show_token()
        expect.that(works(h, tab, 3), "screen does not work with an empty keyring")
        time.sleep(1)
        h.kill()
        h.keyring.sleep()
        h.start()
        tab = h.show_token()
        expect.that(works(h, tab, 3), f"with the mute keyring screen: {h.screen_read(tab)}")
        time.sleep(4)
        expect.equal("the reason told to windows", told(h), None)


def k16(suite: Suite, expect: Expect) -> None:
    folder = suite.scratch()
    with signin_kit.Fake(folder / "fake") as fake, suite.server("mute", SIGNED_IN) as h:
        assert h.owner
        tab = h.show_token()
        signin_kit.models_set(h.owner, [signin_kit.local_entry("gate-model", fake)], "local/gate-model")
        said = ""
        try:
            signin_kit.ask_start(h.owner, tab, "what does this pane show", "local/gate-model")
            time.sleep(3)
            said = json.dumps(signin_kit.conversation(h.owner, tab))
        except Fail as error:
            said = str(error)
        expect.that(PENDING in said or "keyring" in said, f"the ask is not refused with the reason: {said[:200]!r}")
        expect.equal("requests at the model", len(fake.requests()), 0)


def k17(suite: Suite, expect: Expect) -> None:
    with suite.server("mute", SIGNED_IN) as h:
        assert h.owner
        tab = h.shell(h.home)
        h.owner.call(3, "permission_set", tab_id=tab, allow_agent=True)
        h.type(tab, "echo typed-$((6*7))-z\r")
        refused(expect, "before", h.screen_read(tab))
        h.owner.call(4, "post_ai", enabled=True)
        expect.that(wait(lambda: saved_text(h, SAVED), 10), f"not saved within 10 s: {saved_state(h, tab)}")
        expect.that("text" not in h.screen_read(tab), "an agent reads the screen with AI features off")


def k18(suite: Suite, expect: Expect) -> None:
    with suite.server("mute", SIGNED_IN) as h:
        assert h.owner
        owner = h.owner
        clip = base64.b64encode(TOKEN.encode()).decode()
        h.token_file.write_text(f"\x1b]9;{TOKEN}\x07\x1b]52;c;{clip}\x07{FIRST}\n{TOKEN}\n{LAST}\n", encoding="utf-8")
        started = owner.call(3, "run_start", session="gate", argv=["cat", str(h.token_file)], cwd=str(h.home), new=True)
        need(wait(lambda: owner.call(3, "run_wait", session="gate", run=started["run"]).get("done"), 10), "no run")

        def said(version: int, op: str, **arguments: Any) -> str:
            try:
                return plain(owner.call(version, op, **arguments))
            except Fail as error:
                return str(error)

        run = {"session": "gate", "run": started["run"], "offset": 0, "limit": 65536}
        for op, arguments in (("run_output", run), ("notices", {"after": 0})):
            expect.that(not gives_out(said(3, op, **arguments)), f"{op} gives out T while waiting")
        clipboard = asked(h.sock, 3, "clipboard_events", tab_id=started["tab_id"], write=True, read=True)
        expect.that("text" not in clipboard, "a connection that is not the owner's gets the clipboard")
        h.keyring.wake()
        known = lambda: STARS in said(3, "run_output", **run)
        expect.that(wait(known, LEARN_SECONDS, 0.5), f"run_output, once known: {said(3, 'run_output', **run)[:200]!r}")
        for op, arguments in (("run_output", run), ("notices", {"after": 0})):
            expect.that(not gives_out(said(3, op, **arguments)), f"{op} gives out T once it is known")


def run_records(h: Rig) -> list[str]:
    """The records in the commands.log files of the session `gate`, oldest first."""
    logs = sorted((h.state / "boltty/logs/main").glob("*-gate/commands.log"))
    text = "".join(path.read_text(errors="replace") for path in logs).replace("\r", "")
    return [record for record in re.split(r"(?m)^(?=== 20\d\d-)", text) if record]


def ended_run(h: Rig) -> Path:
    """The session `gate` with a run that showed T and ended with 3, and one behind it; the file that one makes."""
    assert h.owner
    h.token_file.write_text(f"{FIRST}\n{TOKEN}\n{LAST}\n", encoding="utf-8")
    ran, second = h.home / "first-ran", h.home / "second-ran"
    first = ["sh", "-c", f"cat shown.txt; touch {ran}; exit 3", TOKEN]
    h.owner.call(3, "run_start", session="gate", argv=first, cwd=str(h.home), new=True)
    h.owner.call(3, "run_start", session="gate", argv=["touch", str(second)], cwd=str(h.home))
    until(ran.exists, "the first run", 10)
    time.sleep(2)
    return second


def still_waits(h: Rig, expect: Expect, label: str, second: Path) -> None:
    expect.equal(f"{label}: records", run_records(h), [])
    expect.that(not second.exists(), f"{label}: the session's next run did not wait")


def recorded(h: Rig, expect: Expect, label: str, second: Path) -> None:
    """Once the keyring answered: a record of each run, and the first one's as it should be."""
    if not expect.that(wait(second.exists, LEARN_SECONDS), f"{label}: the waiting run did not start"):
        return
    wait(lambda: len(run_records(h)) >= 2, 5)
    time.sleep(1)
    records = run_records(h)
    ends = [re.findall(r"(?m)^== exit (\d+) in", record) for record in records]
    expect.equal(f"{label}: the records' exits, in order", ends, [["3"], ["0"]])
    first = records[0] if records else ""
    expect.that(f"{FIRST}\n{STARS}\n{LAST}\n" in first, f"{label}: the first record's output: {first[-200:]!r}")
    expect.that(STARS in first.partition("\n$ ")[2].partition("\n")[0], f"{label}: no stars in the first command")


def k19(suite: Suite, expect: Expect) -> None:
    with suite.server("mute", SIGNED_IN, {"log": "commands_and_output"}) as h, scanned(h, expect, "no update"):
        second = ended_run(h)
        still_waits(h, expect, "waiting", second)
        h.keyring.wake()
        recorded(h, expect, "answered", second)


def k20(suite: Suite, expect: Expect) -> None:
    with suite.server("mute", SIGNED_IN, {"log": "commands_and_output"}) as h, scanned(h, expect, "update"):
        second = ended_run(h)
        updated(h)
        time.sleep(2)
        still_waits(h, expect, "after the update", second)
        h.keyring.wake()
        recorded(h, expect, "answered", second)


def k21(suite: Suite, expect: Expect) -> None:
    def one(how: str) -> None:
        with suite.server("mute", SIGNED_IN, {"log": "commands_and_output"}) as h, scanned(h, expect, how):
            assert h.owner
            ended_run(h)
            if how == "SIGTERM":
                h.stop()
            else:
                reply = h.owner.call(3, "update_server", end_shells=True)
                need(reply.get("updating") is True, f"{how}: {reply}")
            wait(lambda: run_records(h), 10)
            time.sleep(1)
            records = [record for record in run_records(h) if "== exit 3 in" in record]
            logs = [str(path.relative_to(h.state)) for path in (h.state / "boltty/logs").rglob("*")]
            expect.that(len(records) == 1, f"{how}: {len(records)} records of the run, want 1; {run_records(h)}, {logs}")
            for record in records:
                command, _, rest = record.partition("\n$ ")[2].partition("\n")
                expect.equal(f"{how}: the command", command.strip(), "")
                expect.that("keyring" in rest, f"{how}: the output's place says {rest[:200]!r}")
                expect.that(FIRST not in record and LAST not in record, f"{how}: the record holds the output")

    with ThreadPoolExecutor(2) as pool:
        for done in [pool.submit(one, how) for how in ("SIGTERM", "end-shells")]:
            done.result()


CHECKS: dict[str, tuple[str, Callable[[Suite, Expect], None]]] = {
    "K14": ("mute-then-late", k14),
    "K8": ("one-prompt", k8),
    "K5": ("learned-late", k5),
    "K4": ("stopped-while-waiting", k4),
    "K0": ("control", k0),
    "K1": ("socket-first", k1),
    "K2": ("owner-works", k2),
    "K3": ("agents-wait", k3),
    "K6": ("nothing-of-ours-stored", k6),
    "K7": ("prompt-refused", k7),
    "K9": ("window", k9),
    "K10": ("update-token-known", k10),
    "K11": ("update-while-waiting", k11),
    "K12": ("ai-features-off", k12),
    "K13": ("no-keyring", k13),
    "K15": ("nothing-stored-before", k15),
    "K16": ("ai-help-waits", k16),
    "K17": ("ai-turned-off-meanwhile", k17),
    "K18": ("run-notice-clipboard", k18),
    "K19": ("run-ends-while-waiting", k19),
    "K20": ("run-handed-over-waiting", k20),
    "K21": ("run-record-at-the-end", k21),
}
# Each planted fault (BOLTTY_CONTROL_FAULT on the server) and the checks it must fail; every other check passes.
FAULTS: dict[str, list[str]] = {
    "keyring-before-socket": [k for k in CHECKS if k not in ("K0", "K6", "K10", "K12", "K13", "K15")],
    "keyring-no-hold": ["K3", "K4", "K5", "K7", "K11", "K14", "K16", "K17", "K18", "K19", "K20", "K21"],
    "reads-before-secrets": ["K3", "K4", "K5", "K7", "K11", "K14", "K16", "K17", "K18"],
    "saves-before-secrets": ["K4", "K5", "K20", "K21"],
    "keyring-stream-early": ["K3", "K4", "K5", "K7", "K11", "K14", "K18"],
    "keyring-always-unlock": ["K6"],
    "keyring-refused-is-ready": ["K5", "K7"],
    "keyring-prompt-again": ["K8"],
    "keyring-update-forgets": ["K11", "K20"],
    "keyring-time-lifts": ["K14"],
    "record-ignored": ["K15"],
    "runs-not-followed": ["K20"],
    "run-record-twice": ["K20"],
    "held-run-record-dropped": ["K21"],
}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--server", required=True, help="the boltty-server program")
    parser.add_argument("--app", help="the boltty window program (K9)")
    parser.add_argument("--fault", choices=FAULTS)
    parser.add_argument("--only", help="comma-separated check numbers")
    parser.add_argument("--jobs", type=int, default=8, help="checks run at once, each with its own server")
    parser.add_argument("--keep", action="store_true")
    arguments = parser.parse_args()
    wanted = arguments.only.split(",") if arguments.only else [n for n in CHECKS if n != "K9" or arguments.app]
    if unknown := [number for number in wanted if number not in CHECKS]:
        parser.error(f"unknown checks: {unknown}")
    take_lock(Path(__file__).resolve(), sys.argv[1:])
    suite = Suite(Path(arguments.server).resolve(), None, arguments.fault, arguments.keep, False)
    suite.app = Path(arguments.app).resolve() if arguments.app else None
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
    with ThreadPoolExecutor(arguments.jobs) as pool:
        for number in sorted(wanted, key=list(CHECKS).index):
            pool.submit(suite.run, number, *CHECKS[number])
    status = suite.finish().bit_count()
    failed = sorted((n for n in wanted if not suite.results.get(n)), key=lambda n: int(n[1:]))
    print(f"{GATE}: " + (f"FAIL {' '.join(failed)}" if failed else "PASS"))
    return 1 if failed or status else 0


if __name__ == "__main__":
    sys.exit(main())
