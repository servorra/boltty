#!/usr/bin/env python3
"""Agents and chosen programs after a restart: what a session server starts again in a restored pane, and what never.

Usage: gate_restore_agents.py --server SERVER [--old-server SERVER] [--fault NAME] [--only R1,R2] [--keep]

The rig is gate_restore.py's: a private server with its own HOME, XDG folders and socket, a reboot being SIGKILL of the
server and of everything in its panes. The agents and programs are restore_stand_in.py under neutral names; each start
appends its arguments, folder and conversation to a log, so a check compares the exact list of starts after a reboot.
Every server also runs `gate-prog canary`, which is on restore_programs: a check that expects nothing else waits until
the canary runs again, so "nothing" is never seen before the starts were due.

Checks (expected values fixed before the build). "Agent" is gate-agent, resumed with `gate-agent --continue`.
  R1   agents typed into a shell (plain, with quoted arguments, by full path), nothing set but their resume_command:
       each resumed once, in its own folder
  R2   not an agent: its name as an argument, in a shell script or after `cd . &&`; a program whose name only starts
       with it: nothing starts
  R2b  an agent started by a longer command (after `cd . &&`, in a loop, by `sh -c`, env or a script): the pane says
       once that it was, by the agent's name, without the command's words, and starts nothing. Nothing is said without an
       agent, with restore_agents or AI features off, or on a state file of 2.7, which does not hold the name
  R3   a wrapper that runs the agent: without an entry of its own nothing starts and the pane names the wrapper, never
       its arguments; with an entry, that entry's resume_command, once
  R4   restore_agents off: neither agent starts; boltty: only the one started from Boltty; typed: both
  R4b  AI features off: neither agent starts
  R5   no resume_command: a typed agent and one started from Boltty come back as shells that answer; no start
  R6   three agents in one folder with resume_conversation_command: each pane gets the conversation it had open last,
       also after its agent switched to a new one; the folder of the session files may be a link
  R6b  one conversation open in two panes: resumed in one, and the other says so
  R6c  how the conversation gets there, in bash, zsh and fish: the typed line holds "$BOLTTY_CONVERSATION" and the pane
       never shows the id; no other pane has the variable, also when the server itself was started with one; in another
       shell nothing is typed and the pane says why
  R7   the conversation is unknown: resume_command, once, and the pane says so; without a resume_command nothing starts,
       and the pane says so; the placeholder is never typed
  R7b  two agents in one folder, conversations unknown: only the pane used last is resumed, the other says why
  R7c  a session file older than the agent's process: unknown
  R8   what the pane menu asks: the running command as it can go on restore_programs, byte for byte; on the list it
       starts again in every pane that ran it, off the list in none
  R8b  what the menu refuses, with its reason: nothing running, an agent, several lines, 257 bytes, a masked secret, a
       full list; without shell integration, arguments a shell would read differently
  R9   a listed program that ended before the reboot, another one running: nothing starts
  R10  the folder is gone: a typed agent and a listed program do not start; the pane says `Not started here: COMMAND`
  R11  a state file written before this feature: tabs, texts, the listed program and the agent started from Boltty come
       back; an unlisted program does not
  R11b (with --old-server) a state file of this build read by the older server: tabs and the listed program back
  R12  a listed command with quotes, spaces, `$`, `;` and `*`: the same arguments again; 256 bytes too
  R12b a state file whose command continues a listed one (`; touch PWNED`, a newline, an escape, 300 bytes) starts nothing
  R12c a state file edited to hold hostile conversations in agent_run: resume_command instead, no PWNED, no tab lost
  R13  hostile session files (a link, 8 MiB, one byte over 64 KiB, a FIFO, a folder, another user's file, half a file, a
       list, the field one level down, 30,000 nested lists, bytes that are not UTF-8, a number, no text, an id with shell
       characters, an option, 129 characters, a newline): resume_command each time, no PWNED, the server answers within
       1 s
  R13b a session file of exactly 64 KiB: its conversation; the file and its folder are as the agent left them, and
       nothing else it holds is in any file of the server or in the pane
  R13c a session file caught half written and completed later: the conversation it names in the end
  R14  an interrupted restore starts nothing and says so
  R14b killed as soon as its programs start, three times over: at most one start a pane each time, one alive at the end
  R14c only the server killed, a listed program that ignores the hangup still running: not started again, and the pane
       says so
  R14d the same for a typed agent: not resumed
  R14f the same for an agent started from Boltty: not resumed
  R14e a program that outlived its server, its state file naming another boot, another start time, a process of another
       user, or no process: each starts normally
  R15  two reboots in a row: an agent started from Boltty comes back both times
  R15b the same for a typed agent
  R15c two reboots with nobody connected, then a client: agent and listed program start, once
  R15d the same with one reboot (the control for R15c)
  R16  agents quit before the reboot, typed or started from Boltty: nothing starts
  R16b a file with prompt marks shown while an agent started from Boltty or a listed program runs (command ended, new
       prompt; also another command line started): each still runs, and comes back after the reboot
  R16c the same for a typed agent whose conversation is known: that conversation again
  R17  an agent whose line is also on restore_programs, two clients connecting: its resume_command, once; with
       restore_agents off nothing, since an agent's pane follows that setting and not the list
  R18  an update of the server that keeps the shells starts nothing; a reboot after it resumes a typed agent
  R19  an orderly shutdown: an agent started from Boltty and a listed program end by SIGTERM, 2 s later the server gets
       SIGTERM too: both come back
  R19b an agent quit by its user, 2 s later the server is asked to stop (server_stop): it stays quit
  R19c an agent quit 9 s before the server gets SIGTERM: it stays quit
  With a system keyring that holds a stored sign-in and does not answer (private_keyring.py), a pane's command line cannot
  be checked for secrets; that is not the same as nothing running:
  R20  saved while the keyring was open, a reboot with it silent: a typed agent and one started from Boltty come back with
       their own conversations, a listed program too
  R20b 30 s later, the keyring still silent, a second reboot: the same three again
  R20d the keyring silent, eight reboots one after another: the same three after each
  R20c an agent typed while the keyring is silent, a reboot, still silent: it comes back with its conversation; no file of
       the saved tabs holds the words typed with it at any moment
  R21  a value that becomes a secret later: an agent runs with a word in its command line that no pattern knows, and
       state.json holds it. The word is stored in the keyring as a model's key and the server is told of the model: within
       6 s state.json holds the same command with a star for each of its bytes, and the word nowhere

Prints "PASS Rn name" or "FAIL Rn name: why" per check, then "gate-restore-agents: PASS" (exit 0) or
"gate-restore-agents: FAIL Rn ..." (exit 1). FAULTS lists each planted fault and the checks it must fail.
"""

from __future__ import annotations

import argparse
import fcntl
import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
from collections.abc import Callable, Iterator
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager, suppress
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "window-chrome"))
sys.path.insert(0, str(HERE))
from gate_processes import end_processes_under
from gate_restore import FRESH, INTERRUPTED, TOKEN_ROW, Server, processes_of, restored_lines, running, saved
from gate_restore import Suite as RestoreSuite
from pane_gate_kit import Conn, Expect, Fail, need, take_lock, until, wait
from private_keyring import Keyring

GATE = "gate-restore-agents"
AGENT = "Gate agent"
CONTINUE = ["--continue"]
CANARY = "gate-prog canary"
STAYS = "gate-prog stays --ignore-hangup"
# The contract with the build: the setting, the agent's command that names a conversation and where its id is read, the
# state file's keys (a pane's process is its pid, start time and boot id), the owner operation behind the pane menu's
# item, whose reason is a code, null when it can be added, and the variable that hands a conversation to its shell.
MODE = "restore_agents"
RESUME_OWN = "gate-agent --resume {conversation}"
SESSION_FILE = "~/.gate-agent/sessions/{pid}.json"
SESSION_FIELD = "sessionId"
RUN_KEY = "agent_run"
PROCESS_KEY = "process"
CHECK = "restore_program_check"
VARIABLE = "BOLTTY_CONVERSATION"
UNKNOWN = "Which conversation this pane had is not known: resuming the latest in this folder."
NOT_KNOWN = f"Not started here: Boltty could not tell which {AGENT} conversation was open."
ANOTHER = "Not resumed: another pane here takes this folder's latest conversation."
SAME = "Not resumed: this conversation came back in another pane."
NO_COMMAND = f"{AGENT} was running here. It has no Resume command, so it was not started (Settings > Agents)."
OTHER_SHELL = f"Not started here: {AGENT}'s conversation can be resumed only in bash, zsh or fish."
COMPOSED = f"Not started here: {AGENT} was started as part of a longer command."
WRAPPER = "Not started here: gate-wrap is not in Settings > Agents."
# How long before a restart an agent was quit, for the checks that expect it to stay quit.
QUIT_FOR = 9
# A running agent's conversation is read again at most this many seconds after it changed.
REREAD = 6
NAMES = ("gate-agent", "gate-agent-old", "gate-prog", "gate-wrap")

# What a file can hold to look like the end of a command and a new prompt, and like another command started there.
FAKE_PROMPT = b"\x1b]133;D;0\x07\x1b]133;A\x07gate$ \x1b]133;B\x07"
FAKE_COMMAND = FAKE_PROMPT + b"gate-prog other\x1b]133;C;cmdline_url=gate-prog%20other\x07\r\n"

Start = tuple[str, tuple[str, ...], str]


def agent(resume: str | None = "gate-agent --continue", name: str = AGENT, command: str = "gate-agent") -> dict:
    entry = {"name": name, "command": command}
    return {**entry, "resume_command": resume} if resume else entry


def own(resume: str | None = "gate-agent --continue") -> dict:
    """The agent with a command for a pane's own conversation, its id read from the stand-in's session file."""
    return {
        **agent(resume),
        "resume_conversation_command": RESUME_OWN,
        "conversation_file": SESSION_FILE,
        "conversation_field": SESSION_FIELD,
    }


def resumed(folder: str) -> Start:
    """The log's entry of an agent resumed by its resume_command in ~/`folder`."""
    return ("gate-agent", tuple(CONTINUE), folder)


def settings(**changed: Any) -> dict[str, Any]:
    return {
        "restore_save_seconds": 5,
        "restore_when": "start",
        "restore_programs": [CANARY],
        "agents": [agent()],
        **changed,
    }


class Rig(Server):
    """gate_restore's private server with the stand-ins, their log and their session files."""

    environment: dict[str, str] | None = None

    def env(self) -> dict[str, str]:
        return {
            **super().env(),
            "GATE_START_LOG": str(self.folder / "starts.log"),
            "GATE_SESSIONS": str(self.sessions),
            **(self.environment or {}),
        }

    @property
    def sessions(self) -> Path:
        return self.home / ".gate-agent/sessions"

    def log(self) -> list[dict[str, Any]]:
        path = self.folder / "starts.log"
        return [json.loads(line) for line in path.read_text().splitlines()] if path.exists() else []

    def starts(self, since: int) -> list[Start]:
        """The starts after the first `since` ones, sorted, the canary's left out: name, arguments, folder."""
        found = [(e["name"], tuple(e["argv"]), Path(e["cwd"]).name) for e in self.log()[since:]]
        return sorted(e for e in found if e[1] != ("canary",))

    def alive(self, *argv: str) -> list[int]:
        return [e["pid"] for e in self.log() if tuple(e["argv"]) == argv and running(e["pid"])]

    def pane(self, folder: str, command: str | None = None, from_boltty: str | None = None) -> str:
        """A new tab in ~/`folder`, with `command` typed and its stand-in running; `from_boltty` names the agent tool
        first, as the window does when it starts an agent."""
        path = self.home / folder
        path.mkdir(exist_ok=True)
        tab = self.shell(path)
        if from_boltty:
            assert self.owner
            self.owner.call(3, "agent_tool_set", tab_id=tab, name=from_boltty)
        if command:
            self.run_in(tab, command)
        return tab

    def live(self, tab: str, timeout: float = 15) -> int:
        """The rig's probe, in fish's own arithmetic where the shell is fish."""
        if not self.env()["SHELL"].endswith("/fish"):
            return super().live(tab, timeout)
        self.probes = getattr(self, "probes", 0) + 1
        mark = f"live-{self.probes}-{self.probes * 7}"
        self.type(tab, f"echo live-{self.probes}-(math {self.probes} x 7)\r")
        until(lambda: any(row.strip() == mark for row in self.screen(tab)[0]), f"fish answering in {tab}", timeout)
        return next(i for i, row in enumerate(self.screen(tab)[0]) if row.strip() == mark)

    def run_in(self, tab: str, command: str) -> None:
        mark = len(self.log())
        self.type(tab, command + "\r")
        until(lambda: len(self.log()) > mark, f"{command[:40]!r} started", 10)

    def direct(self, folder: str, arguments: list[str]) -> str:
        """A new tab whose program is gate-prog itself, with no shell and so no shell integration."""
        assert self.owner
        path = self.home / folder
        path.mkdir(exist_ok=True)
        tab = self.owner.call(1, "open_tab", rows=24, cols=80, allow_agent=False)["tab_id"]
        mark = len(self.log())
        self.owner.call(1, "run", tab_id=tab, argv=[f"{self.folder}/bin/gate-prog", *arguments], cwd=str(path))
        until(lambda: len(self.log()) > mark, f"{arguments} started", 10)
        return tab

    def quit(self, tab: str) -> None:
        self.type(tab, "quit\r")
        self.live(tab)

    def check(self, tab: str) -> dict[str, Any]:
        """What the pane menu's item asks: the running command as the list would hold it, and why not."""
        assert self.owner
        return self.owner.call(3, CHECK, tab_id=tab)

    def says(self, pane: str) -> str:
        """A pane's text with its rows joined, so that a line wrapped by the screen is found whole."""
        rows = [row.ljust(80) if len(row) > 70 else row + "\n" for row in self.text(pane)]
        return "".join(rows)

    def settle(self) -> None:
        """Long enough for the state file to follow what runs now (a second after a change, looked at every 250 ms)."""
        time.sleep(2.5)
        saved(self)

    def back(self, mark: int, canaries: int = 1) -> None:
        """Waits until `canaries` canaries started after log line `mark`, then for any later start."""
        until(
            lambda: sum(e["argv"] == ["canary"] for e in self.log()[mark:]) >= canaries, "the listed program back", 25
        )
        time.sleep(2)

    def reboot_and_wait(self) -> int:
        """A reboot, and the log's length before it."""
        self.settle()
        mark = len(self.log())
        self.reboot()
        self.back(mark)
        return mark

    def crash(self) -> None:
        """SIGKILL of the server alone: what runs in its panes is left to what the system does with it."""
        os.kill(self.pid, signal.SIGKILL)
        need(wait(lambda: not running(self.pid), 10), "the server outlived SIGKILL")
        # Its last threads may still hold the server's lock for a moment after it counts as ended.
        need(wait(lambda: lock_free(Path(f"{self.sock}.lock")), 10), "the killed server's lock stayed held")
        self.sock.unlink(missing_ok=True)

    def pwned(self) -> list[str]:
        return [str(path) for path in self.folder.rglob("PWNED")]


def lock_free(path: Path) -> bool:
    """Whether nobody holds the lock on the file at `path`."""
    with path.open("rb") as file:
        try:
            fcntl.flock(file, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            return False
    return True


class Suite(RestoreSuite):
    """gate_restore's runner, its checks independent of each other so that several can run at once."""

    old: Path | None = None
    rig: type[Rig] = Rig
    lock = threading.Lock()

    @contextmanager
    def server(
        self, config: dict[str, Any] | None = None, environment: dict[str, str] | None = None, **options: Any
    ) -> Iterator[Rig]:
        with self.lock:
            self.count += 1
            # Of one length: a reboot ends what runs below its folder by looking for the path in the text, and ".../1"
            # is in ".../10/home" too.
            folder = self.work / f"{self.count:03}"
        folder.mkdir(mode=0o700)
        folder.chmod(0o700)
        rig = self.rig(self.server_program, folder, self.fault, settings() if config is None else config, **options)
        rig.environment = environment
        (folder / "bin").mkdir()
        for name in NAMES:
            shutil.copy2(HERE / "restore_stand_in.py", folder / "bin" / name)
            (folder / "bin" / name).chmod(0o755)
        try:
            yield rig.start()
        finally:
            rig.close()

    def run(self, number: str, name: str, check: Callable[[Suite, Expect], None]) -> None:
        """One check and its line. Each server ends its own processes, so nothing here touches another check's."""
        expect = Expect()
        try:
            check(self, expect)
        except Fail as error:
            expect.problems.append(str(error))
        except Exception as error:  # noqa: BLE001  (a harness fault must show as such)
            expect.problems.append(f"HARNESS ERROR {error!r}")
        with self.lock:
            if expect.open and not expect.problems:
                print(f"OPEN {number} {name}: {expect.open}", flush=True)
                return
            self.results[number] = not expect.problems
            why = f": {'; '.join(expect.problems)[:1200]}" if expect.problems else ""
            print(f"{'FAIL' if why else 'PASS'} {number} {name}{why}", flush=True)

    def finish(self) -> int:
        end_processes_under([self.work])
        if not self.keep:
            shutil.rmtree(self.work, ignore_errors=True)
        failed = [number for number in CHECKS if self.results.get(number) is False]
        print(f"{GATE}: " + (f"FAIL {' '.join(failed)}" if failed else "PASS"))
        return 1 if failed else 0


def r1(suite: Suite, expect: Expect) -> None:
    with suite.server() as h:
        h.pane("c0", CANARY)
        h.pane("p1", "gate-agent first")
        h.pane("p2", 'gate-agent --flag "two words"')
        h.pane("p3", f"{h.folder}/bin/gate-agent third")
        mark = h.reboot_and_wait()
        expect.equal("started", h.starts(mark), [resumed(folder) for folder in ("p1", "p2", "p3")])


def r2(suite: Suite, expect: Expect) -> None:
    with suite.server() as h:
        h.pane("c0", CANARY)
        h.pane("p1", "gate-prog gate-agent")
        h.pane("p2", "sh -c 'gate-prog script; : gate-agent'")
        h.pane("p3", "gate-agent-old first")
        h.pane("p4", "cd . && gate-agent first")
        mark = h.reboot_and_wait()
        expect.equal("started", h.starts(mark), [])


def r2b(suite: Suite, expect: Expect) -> None:
    lines = {
        "and": "cd . && gate-agent private-task",
        "loop": "for word in private-task; do gate-agent $word; done",
        "words": "sh -c 'gate-agent private-task; true'",
        "variable": "env GATE_WORD=1 gate-agent private-task",
        "script": "bash ~/private-task.sh",
        "no-agent": "cd . && gate-prog private-task",
    }
    with suite.server() as h:
        (h.home / "private-task.sh").write_text("gate-agent private-task\ntrue\n", encoding="utf-8")
        h.pane("c0", CANARY)
        for folder, line in lines.items():
            h.pane(folder, line)
        mark = h.reboot_and_wait()
        expect.equal("started", h.starts(mark), [])
        for folder, pane in zip(lines, h.panes()[1:], strict=True):
            said = h.says(pane)
            after = said[said.find("Restored after restart") :]
            expect.equal(f"{folder}: times the pane says it", after.count(COMPOSED), int(folder != "no-agent"))
            expect.that("private-task" not in after, f"{folder}: the pane's line repeats the command's words")
            h.live(pane)
    for label, changed in (("off", {MODE: "off"}), ("AI features off", {"post_ai": True})):
        with suite.server(settings(**changed)) as h:
            h.pane("c0", CANARY)
            h.pane("p1", lines["and"])
            h.reboot_and_wait()
            expect.that(COMPOSED not in h.says(h.panes()[1]), f"{label}: the pane speaks of the agent")
    with suite.server() as h:
        h.pane("c0", CANARY)
        h.pane("p1", lines["and"])
        h.settle()
        h.kill()
        # As 2.7 leaves it: that an agent ran inside is known, its name is not.
        file = h.restore_folder / "state.json"
        state = json.loads(file.read_text())
        named = [pane.pop("agent_behind", None) for pane in state["terminals"].values()]
        expect.equal("the names saved", [name for name in named if name], [AGENT])
        file.write_text(json.dumps(state), encoding="utf-8")
        mark = len(h.log())
        h.start()
        h.back(mark)
        expect.equal("a 2.7 state: started", h.starts(mark), [])
        expect.that(COMPOSED not in h.says(h.panes()[1]), "a 2.7 state: the pane speaks of the agent")


def r3(suite: Suite, expect: Expect) -> None:
    with suite.server() as h:
        h.pane("c0", CANARY)
        h.pane("p1", "gate-wrap private-task")
        mark = h.reboot_and_wait()
        expect.equal("without an entry: started", h.starts(mark), [])
        said = h.says(h.panes()[1])
        expect.that(WRAPPER in said, f"without an entry: the pane does not say so: {said[-200:]!r}")
        after = said[said.find("Restored after restart") :]
        expect.that("private-task" not in after, "the pane's line repeats the wrapper's arguments")
    agents = [agent(), agent("gate-wrap --continue --wrapped", "Gate wrap", "gate-wrap")]
    with suite.server(settings(agents=agents)) as h:
        h.pane("c0", CANARY)
        h.pane("p1", "gate-wrap first")
        mark = h.reboot_and_wait()
        # The wrapper hands its arguments on, so the inner agent's log line shows whose resume command was typed.
        expect.equal("with an entry: started", h.starts(mark), [("gate-agent", ("--continue", "--wrapped"), "p1")])


def two_agents(suite: Suite, expect: Expect, label: str, changed: dict[str, Any], want: list[Start]) -> None:
    """An agent started from Boltty and a typed one, and which of them a reboot brings back."""
    with suite.server(settings(**changed)) as h:
        h.pane("c0", CANARY)
        h.pane("ours", "gate-agent first", from_boltty=AGENT)
        h.pane("typed", "gate-agent first")
        mark = h.reboot_and_wait()
        expect.equal(f"{label}: started", h.starts(mark), want)
        for pane in h.panes()[1:] if not want else []:
            h.live(pane)


def r4(suite: Suite, expect: Expect) -> None:
    two_agents(suite, expect, "off", {MODE: "off"}, [])
    two_agents(suite, expect, "boltty", {MODE: "boltty"}, [resumed("ours")])
    two_agents(suite, expect, "typed", {MODE: "typed"}, [resumed("ours"), resumed("typed")])


def r4b(suite: Suite, expect: Expect) -> None:
    two_agents(suite, expect, "AI features off", {"post_ai": True}, [])


def r5(suite: Suite, expect: Expect) -> None:
    two_agents(suite, expect, "no resume command", {"agents": [agent(None)]}, [])


def r6(suite: Suite, expect: Expect) -> None:
    with suite.server(settings(agents=[own()])) as h:
        # The session files' folder is a link, as a user with two accounts may have it.
        (h.home / "elsewhere").mkdir(mode=0o700)
        h.sessions.parent.mkdir()
        h.sessions.symlink_to(h.home / "elsewhere")
        h.pane("c0", CANARY)
        texts = ("one", "two", "three")
        for text in texts:
            tab = h.pane("same", f"gate-agent {text}")
        files = [h.sessions / f"{h.alive(text)[0]}.json" for text in texts]
        # The third agent moves on to another conversation, announced as the first was.
        first = files[2].read_text()
        h.type(tab, "new\r")
        until(lambda: files[2].read_text() != first, "the agent's new conversation", 5)
        time.sleep(REREAD)
        want = [json.loads(file.read_text())[SESSION_FIELD] for file in files]
        need(len(set(want)) == 3, f"the stand-ins share a conversation: {want}")
        mark = h.reboot_and_wait()
        expect.equal("started", h.starts(mark), sorted(("gate-agent", ("--resume", c), "same") for c in want))
        # Each in its own pane, not merely each once: quitting the agent in a pane ends the one with its conversation.
        for pane, conversation in zip(h.panes()[1:], want, strict=True):
            need(h.alive("--resume", conversation), f"{conversation[:8]} is not running")
            h.quit(pane)
            expect.equal(f"{pane}: agents left with {conversation[:8]}", h.alive("--resume", conversation), [])


def with_variable(h: Rig) -> dict[str, str]:
    """The folders of the panes' processes that have VARIABLE in their environment, and its value there."""
    prefix, found = f"{VARIABLE}=".encode(), {}
    for pid in processes_of(h.home):
        try:
            entries = Path(f"/proc/{pid}/environ").read_bytes().split(b"\0")
            folder = Path(os.readlink(f"/proc/{pid}/cwd"))
        except OSError:
            continue
        # The server runs in the home folder itself, each pane in a folder of its own.
        if folder != h.home:
            for entry in entries:
                if entry.startswith(prefix):
                    found[folder.name] = entry[len(prefix) :].decode()
    return found


def r6c(suite: Suite, expect: Expect) -> None:
    for name in ("bash", "zsh", "fish", "gate-shell"):
        # A shell Boltty does not know, whose own settings mark its prompt and commands: bash under another name.
        shell = shutil.which("bash" if name == "gate-shell" else name)
        need(shell, f"{name} is not installed")
        other = suite.work / "gate-shell"
        if name == "gate-shell":
            other.symlink_to(str(shell))
            shell = str(other)
        environment = {"SHELL": str(shell), VARIABLE: "inherited-1"}
        with suite.server(settings(agents=[own()]), environment=environment) as h:
            (h.home / ".zshrc").write_text("PS1='gate$ '\n", encoding="utf-8")
            if name == "gate-shell":
                marks = r"""PS1='\[\e]133;D\a\e]133;A\a\]gate$ \[\e]133;B\a\]'; PS0='\e]133;C\a'"""
                (h.home / ".bashrc").write_text(marks + "\n", encoding="utf-8")
            h.pane("c0", CANARY)
            h.pane("known", "gate-agent first", from_boltty=AGENT)
            h.pane("plain")
            time.sleep(REREAD)
            conversation = h.log()[-1]["conversation"]
            mark = h.reboot_and_wait()
            h.pane("later")
            said, found = h.says(h.panes()[1]), with_variable(h)
            expect.that(conversation not in said, f"{name}: the pane shows the conversation's id")
            if name == "gate-shell":
                expect.equal(f"{name}: started", h.starts(mark), [])
                expect.that(OTHER_SHELL in said, f"{name}: the pane does not say {OTHER_SHELL!r}")
                expect.equal(f"{name}: panes with the variable", sorted(set(found) - {"known"}), [])
                continue
            expect.equal(f"{name}: started", h.starts(mark), [("gate-agent", ("--resume", conversation), "known")])
            line = f'gate-agent --resume "${VARIABLE}"'
            expect.that(line in said, f"{name}: the pane does not show {line!r}")
            expect.equal(f"{name}: panes with the variable", found, {"known": conversation})


def r6b(suite: Suite, expect: Expect) -> None:
    with suite.server(settings(agents=[own()])) as h:
        h.pane("c0", CANARY)
        for _ in range(2):
            h.pane("same", "gate-agent --resume shared-1")
        time.sleep(REREAD)
        mark = h.reboot_and_wait()
        expect.equal("started", h.starts(mark), [("gate-agent", ("--resume", "shared-1"), "same")])
        said = [SAME in h.says(pane) for pane in h.panes()[1:]]
        expect.equal("panes that say the conversation is in another one", sum(said), 1)


def r7(suite: Suite, expect: Expect) -> None:
    for resume, want, line in (("gate-agent --continue", [resumed("p1")], UNKNOWN), (None, [], NOT_KNOWN)):
        with suite.server(settings(agents=[own(resume)])) as h:
            h.pane("c0", CANARY)
            h.pane("p1", "gate-agent first --unannounced")
            mark = h.reboot_and_wait()
            expect.equal(f"resume_command {resume}: started", h.starts(mark), want)
            said = h.says(h.panes()[1])
            expect.that(line in said, f"resume_command {resume}: the pane does not say {line!r}")
            expect.that("{conversation}" not in said, "the placeholder was typed")


def r7b(suite: Suite, expect: Expect) -> None:
    with suite.server(settings(agents=[own()])) as h:
        h.pane("c0", CANARY)
        first = h.pane("same", "gate-agent one --unannounced")
        h.pane("same", "gate-agent two --unannounced")
        # The first pane is used last.
        time.sleep(1)
        h.type(first, "hello\r")
        mark = h.reboot_and_wait()
        expect.equal("started", h.starts(mark), [resumed("same")])
        used, other = (h.says(pane) for pane in h.panes()[1:])
        expect.that("gate-agent --continue" in used, "the pane used last was not resumed")
        expect.that(ANOTHER in other, "the other pane does not say why it was not resumed")


def r7c(suite: Suite, expect: Expect) -> None:
    with suite.server(settings(agents=[own()])) as h:
        h.pane("c0", CANARY)
        h.pane("p1", "gate-agent first --unannounced")
        [pid] = h.alive("first", "--unannounced")
        h.sessions.mkdir(mode=0o700, parents=True)
        file = h.sessions / f"{pid}.json"
        # Moved into place with its old time, so the server never sees it fresh.
        old = h.folder / "old.json"
        old.write_text(json.dumps({"pid": pid, SESSION_FIELD: "left-behind-1"}), encoding="utf-8")
        os.utime(old, (time.time() - 3600,) * 2)
        old.rename(file)
        time.sleep(REREAD)
        mark = h.reboot_and_wait()
        expect.equal("started", h.starts(mark), [resumed("p1")])


def r8(suite: Suite, expect: Expect) -> None:
    line = 'gate-prog "a  b" work'
    with suite.server() as h:
        h.pane("c0", CANARY)
        tab = h.pane("p1", line)
        h.pane("p2", line)
        h.pane("p3", "gate-prog else")
        expect.equal("the menu's answer", h.check(tab), {"command": line, "reason": None})
        h.write_settings(settings(restore_programs=[CANARY, line]))
        mark = h.reboot_and_wait()
        again = [("gate-prog", ("a  b", "work"), folder) for folder in ("p1", "p2")]
        expect.equal("on the list: started", h.starts(mark), again)
        h.write_settings(settings())
        mark = h.reboot_and_wait()
        expect.equal("off the list: started", h.starts(mark), [])


def r8b(suite: Suite, expect: Expect) -> None:
    longest = "gate-prog " + "x" * 246
    need(len(longest) == 256, "the gate's own 256 bytes")
    with suite.server() as h:
        expect.equal("a shell at its prompt", h.check(h.pane("idle"))["reason"], "nothing_running")
        for reason, command in (
            (None, longest),
            ("too_long", longest + "x"),
            # 253 characters, 257 bytes: the limit counts bytes.
            ("too_long", "gate-prog " + "x" * 241 + "\u20ac" * 2),
            ("several_lines", "for i in 1; do\ngate-prog lines\ndone"),
            ("secret", f"gate-prog {TOKEN_ROW}"),
            ("agent", "gate-agent first"),
        ):
            tab = h.pane("typed", command.replace("\n", "\r"))
            expect.equal(f"{command[:24]!r}, {len(command.encode())} bytes", h.check(tab)["reason"], reason)
        # Started without a shell, so only the arguments are known: joined with spaces some would be another command.
        for reason, arguments in (
            (None, ["plain", "--flag=1"]),
            ("line_unknown", ["a b", ";touch", "PWNED"]),
            ("line_unknown", ["$HOME"]),
            ("line_unknown", ["it's"]),
            ("line_unknown", [str(n) for n in range(9)]),
        ):
            expect.equal(f"no shell, {arguments}", h.check(h.direct("typed", arguments))["reason"], reason)
        full = [CANARY, *(f"gate-prog {n}" for n in range(31))]
        tab = h.pane("typed", "gate-prog one-more")
        h.write_settings(settings(restore_programs=full))
        expect.that(wait(lambda: h.check(tab)["reason"] == "list_full", 3), f"32 on the list: {h.check(tab)['reason']}")
        # What is on the list can always be taken off it.
        h.write_settings(settings(restore_programs=[*full[:-1], "gate-prog one-more"]))
        expect.that(wait(lambda: h.check(tab)["reason"] is None, 3), "a listed program is refused on a full list")


def r9(suite: Suite, expect: Expect) -> None:
    with suite.server(settings(restore_programs=[CANARY, "gate-prog work"])) as h:
        h.pane("c0", CANARY)
        h.quit(h.pane("ended", "gate-prog work"))
        followed = h.pane("followed", "gate-prog work")
        h.quit(followed)
        h.run_in(followed, "gate-prog else")
        time.sleep(QUIT_FOR)
        mark = h.reboot_and_wait()
        expect.equal("started", h.starts(mark), [])


def gone(suite: Suite, expect: Expect, command: str, line: str) -> None:
    with suite.server(settings(restore_programs=[CANARY, "gate-prog work"])) as h:
        h.pane("c0", CANARY)
        h.pane("proj", command)
        h.settle()
        h.kill()
        (h.home / "proj").rmdir()
        mark = len(h.log())
        h.start()
        h.back(mark)
        said = h.says(h.panes()[1])
        expect.equal(f"{command}: started", h.starts(mark), [])
        expect.that("~/proj is gone: this pane opened in your home folder." in said, f"{command}: no gone line")
        expect.that(f"Not started here: {line}" in said, f"{command}: no Not started here line")


def r10(suite: Suite, expect: Expect) -> None:
    gone(suite, expect, "gate-prog work", "gate-prog work")
    gone(suite, expect, "gate-agent first", "gate-agent --continue")


def r11(suite: Suite, expect: Expect) -> None:
    with suite.server() as h:
        for folder in ("a", "b", "c"):
            (h.home / folder).mkdir()
        h.kill()
        size = {"rows": 24, "cols": 80}
        # As 2.6 writes it: version 2, no mark for a choice, an agent only when Boltty started it.
        state = {
            "version": 2,
            "saved_at": int(time.time()),
            "active": 0,
            "groups": [
                {"layout": {"Leaf": t}, "focus": t, "name": n} for t, n in (("t1", "old"), ("t2", None), ("t3", None))
            ],
            "terminals": {
                "t1": {"cwd": str(h.home / "a"), **size, "command": CANARY},
                "t2": {"cwd": str(h.home / "b"), **size, "command": "gate-agent first", "agent": AGENT},
                "t3": {"cwd": str(h.home / "c"), **size, "command": "gate-prog work"},
            },
            "windows": [],
        }
        h.restore_folder.mkdir(mode=0o700, parents=True, exist_ok=True)
        for name, text in (("state.json", json.dumps(state)), ("t3.scrollback", "kept-text")):
            (h.restore_folder / name).write_text(text, encoding="utf-8")
            (h.restore_folder / name).chmod(0o600)
        mark = len(h.log())
        h.start()
        h.back(mark)
        expect.equal("tabs", [g.get("name") for g in h.workspace()["groups"]], ["old", None, None])
        expect.equal("started", h.starts(mark), [("gate-agent", tuple(CONTINUE), "b")])
        expect.that(any("kept-text" in row for row in h.text(h.panes()[2])), "the saved text is not back")


def r11b(suite: Suite, expect: Expect) -> None:
    old = need(suite.old, "needs an older server (--old-server)")
    with suite.server(settings(agents=[own()])) as h:
        h.pane("c0", CANARY)
        h.pane("p1", "gate-agent first")
        time.sleep(REREAD)
        h.settle()
        h.kill()
        state = json.loads((h.restore_folder / "state.json").read_text())
        expect.that(any(RUN_KEY in pane for pane in state["terminals"].values()), "the state file has no new key")
        h.program, mark = old, len(h.log())
        h.start()
        h.back(mark)
        expect.equal("panes in the older server", len(h.panes()), 2)
        expect.that(FRESH not in h.notices(), "the older server could not read the state file")


def r12(suite: Suite, expect: Expect) -> None:
    quoted = """gate-prog "a  b" 'c$HOME' 'd;e' "f\\"g" 'h*'"""
    longest = "gate-prog " + "x" * 246
    with suite.server(settings(restore_programs=[CANARY, quoted, longest])) as h:
        h.pane("c0", CANARY)
        h.pane("quoted", quoted)
        h.pane("longest", longest)
        mark = h.reboot_and_wait()
        want = [("gate-prog", ("a  b", "c$HOME", "d;e", 'f"g', "h*"), "quoted"), ("gate-prog", ("x" * 246,), "longest")]
        expect.equal("started", h.starts(mark), sorted(want))


def edited_state(suite: Suite, expect: Expect, config: dict, command: str, changes: list[dict], want: list) -> None:
    """Panes running `command`, their entries in the state file changed while the server is down, and what starts."""
    with suite.server(config) as h:
        h.pane("c0", CANARY)
        tabs = [h.pane(f"p{i}", command) for i in range(len(changes))]
        h.settle()
        h.kill()
        path = h.restore_folder / "state.json"
        state = json.loads(path.read_text())
        for tab, change in zip(tabs, changes, strict=True):
            state["terminals"][tab].update(change)
        path.write_text(json.dumps(state), encoding="utf-8")
        mark = len(h.log())
        h.start()
        h.back(mark)
        expect.equal("panes", len(h.panes()), 1 + len(changes))
        expect.equal("started", h.starts(mark), want)
        expect.equal("PWNED files", h.pwned(), [])


def r12b(suite: Suite, expect: Expect) -> None:
    lines = [
        "gate-prog work; touch PWNED",
        "gate-prog work\ntouch PWNED",
        "gate-prog work\x1b[201~\rtouch PWNED",
        "gate-prog work " + "z" * 290,
    ]
    config = settings(restore_programs=[CANARY, "gate-prog work"])
    edited_state(suite, expect, config, "gate-prog work", [{"command": line} for line in lines], [])


HOSTILE_IDS = {
    "shell": "x; touch PWNED",
    "substitution": "$(touch PWNED)",
    "option": "--dangerous",
    "long": "i" * 129,
    "newline": "x\ntouch PWNED",
    "number": 7,
    "empty": "",
}
# The most of a session file that is read, and the files that hold no conversation although nothing is wrong with an id.
FILE_LIMIT = 64 << 10
MALFORMED = {
    "half": b'{"pid": 1, "sessionId": "planted-1"',
    "list": b'[{"sessionId": "planted-1"}]',
    "nested": b'{"session": {"sessionId": "planted-1"}}',
    "deep": b'{"sessionId": "planted-1", "x": ' + b"[" * 30_000 + b"]" * 30_000 + b"}",
    "not-utf8": b'{"sessionId": "planted-1", "x": "\xff\xfe"}',
}


def r12c(suite: Suite, expect: Expect) -> None:
    runs: list[Any] = [{"name": AGENT, "from": "typed", "conversation": bad} for bad in HOSTILE_IDS.values()]
    want = [resumed(f"p{i}") for i in range(len(runs))]
    edited_state(suite, expect, settings(agents=[own()]), "gate-agent first", [{RUN_KEY: run} for run in runs], want)


def padded(session: dict[str, Any], size: int) -> str:
    """`session` as JSON of exactly `size` bytes, filled up with a key nobody reads."""
    bare = len(json.dumps({**session, "pad": ""}))
    return json.dumps({**session, "pad": "p" * (size - bare)})


def give_away(file: Path) -> None:
    """Makes `file` another user's, still readable: the first of the ids /etc/subuid lends this one."""
    file.chmod(0o644)
    command = ["unshare", "--map-root-user", "--map-auto", "chown", "1:1", str(file)]
    done = subprocess.run(command, capture_output=True, text=True, check=False)
    need(done.returncode == 0 and file.stat().st_uid != os.getuid(), f"no file of another user: {done.stderr.strip()}")


def plant_session(kind: str, file: Path, spare: Path) -> None:
    """One hostile session file for an agent that announced nothing."""
    good = json.dumps({SESSION_FIELD: "planted-1"})
    if kind == "link":
        spare.write_text(good, encoding="utf-8")
        file.symlink_to(spare)
    elif kind == "huge":
        file.write_text(padded({SESSION_FIELD: "planted-1"}, 8 << 20), encoding="utf-8")
    elif kind == "over":
        file.write_text(padded({SESSION_FIELD: "planted-1"}, FILE_LIMIT + 1), encoding="utf-8")
    elif kind == "foreign":
        # Given away before it gets its name, so the server never sees it as this user's.
        owned = file.with_name(f".{file.name}.tmp")
        owned.write_text(good, encoding="utf-8")
        give_away(owned)
        owned.rename(file)
    elif kind in MALFORMED:
        file.write_bytes(MALFORMED[kind])
    elif kind == "fifo":
        os.mkfifo(file, 0o600)
    elif kind == "folder":
        file.mkdir()
    else:
        file.write_text(json.dumps({SESSION_FIELD: HOSTILE_IDS[kind]}), encoding="utf-8")


def r13(suite: Suite, expect: Expect) -> None:
    kinds = ["link", "huge", "over", "fifo", "folder", "foreign", *MALFORMED, *HOSTILE_IDS]
    with suite.server(settings(agents=[own()])) as h:
        h.pane("c0", CANARY)
        h.sessions.mkdir(mode=0o700, parents=True)
        for kind in kinds:
            h.pane(kind, f"gate-agent {kind} --unannounced")
            plant_session(kind, h.sessions / f"{h.alive(kind, '--unannounced')[0]}.json", h.folder / "spare.json")
        slowest = 0.0
        for _ in range(REREAD * 5):
            before = time.monotonic()
            h.workspace()
            slowest = max(slowest, time.monotonic() - before)
            time.sleep(0.2)
        expect.that(slowest < 1, f"the server took {slowest:.1f} s to answer")
        mark = h.reboot_and_wait()
        expect.equal("started", h.starts(mark), sorted(resumed(kind) for kind in kinds))
        expect.equal("PWNED files", h.pwned(), [])


def r13b(suite: Suite, expect: Expect) -> None:
    private = "private-text-of-the-session-file"
    with suite.server(settings(agents=[own()], log="commands_and_output")) as h:
        h.pane("c0", CANARY)
        h.pane("p1", "gate-agent first --unannounced")
        h.sessions.mkdir(mode=0o700, parents=True)
        file = h.sessions / f"{h.alive('first', '--unannounced')[0]}.json"
        text = padded({SESSION_FIELD: "filed-1", "name": private}, FILE_LIMIT)
        need(len(text) == FILE_LIMIT, f"the gate's own file has {len(text)} bytes")
        file.write_text(text, encoding="utf-8")

        def left() -> tuple[Any, ...]:
            now, folder = file.stat(), h.sessions.stat()
            names = sorted(path.name for path in h.sessions.iterdir())
            return file.read_text(), now.st_ino, now.st_mode, now.st_mtime_ns, folder.st_mtime_ns, names

        before = left()
        time.sleep(REREAD)
        h.settle()
        expect.that(left() == before, "the session file or its folder was changed")
        mark = h.reboot_and_wait()
        expect.equal("started", h.starts(mark), [("gate-agent", ("--resume", "filed-1"), "p1")])
        holds = [
            str(path.relative_to(h.folder))
            for path in h.folder.rglob("*")
            if path.is_file() and path != file and private.encode() in path.read_bytes()
        ]
        expect.equal("files that hold its other text", holds, [])
        expect.that(private not in h.says(h.panes()[1]), "the pane shows its other text")


def r13c(suite: Suite, expect: Expect) -> None:
    with suite.server(settings(agents=[own()])) as h:
        h.pane("c0", CANARY)
        h.pane("p1", "gate-agent first --unannounced")
        h.sessions.mkdir(mode=0o700, parents=True)
        file = h.sessions / f"{h.alive('first', '--unannounced')[0]}.json"
        text = json.dumps({"pid": 1, SESSION_FIELD: "filed-1", "state": "idle"})
        with file.open("w", encoding="utf-8") as half:
            half.write(text[:-10])
            half.flush()
            time.sleep(REREAD)
            half.write(text[-10:])
        time.sleep(REREAD)
        mark = h.reboot_and_wait()
        expect.equal("started", h.starts(mark), [("gate-agent", ("--resume", "filed-1"), "p1")])


def r14(suite: Suite, expect: Expect) -> None:
    with suite.server() as h:
        h.pane("c0", CANARY)
        h.pane("typed", "gate-agent first")
        h.pane("ours", "gate-agent first", from_boltty=AGENT)
        h.settle()
        h.kill()
        marker = h.restore_folder / "restoring"
        marker.write_text("", encoding="utf-8")
        marker.chmod(0o600)
        mark = len(h.log())
        h.start()
        time.sleep(8)
        expect.equal("panes", len(h.panes()), 3)
        expect.equal("started", h.log()[mark:], [])
        expect.that(INTERRUPTED in h.notices(), f"notices {h.notices()}")


def r14b(suite: Suite, expect: Expect) -> None:
    with suite.server() as h:
        h.pane("c0", CANARY)
        h.pane("typed", "gate-agent first")
        h.pane("ours", "gate-agent first", from_boltty=AGENT)
        h.settle()
        for turn in range(3):
            mark = len(h.log())
            h.reboot()
            wait(lambda mark=mark: len(h.log()) > mark, 8)
            time.sleep(0.2)
            folders = [Path(e["cwd"]).name for e in h.log()[mark:]]
            expect.equal(f"turn {turn}: panes started twice", sorted({f for f in folders if folders.count(f) > 1}), [])
        time.sleep(5)
        alive = [Path(e["cwd"]).name for e in h.log() if running(e["pid"])]
        expect.equal("alive twice", sorted({f for f in alive if alive.count(f) > 1}), [])


def survivor(
    suite: Suite, expect: Expect, command: str, name: str, config: dict[str, Any], from_boltty: str | None = None
) -> None:
    """`command` outlives its server, which alone was killed: it is not started again and its pane says why."""
    arguments = tuple(command.split()[1:])
    with suite.server(config) as h:
        h.pane("c0", CANARY)
        h.pane("p1", command, from_boltty)
        h.settle()
        mark = len(h.log())
        h.crash()
        need(h.alive(*arguments), "the program did not outlive its server, so nothing is tested")
        h.start()
        h.back(mark)
        expect.equal("started", h.starts(mark), [])
        expect.equal("alive", len(h.alive(*arguments)), 1)
        line = f"Not started here: {name} is still running from before."
        expect.that(line in h.says(h.panes()[1]), f"the pane does not say {line!r}")


def r14c(suite: Suite, expect: Expect) -> None:
    survivor(suite, expect, STAYS, "gate-prog", settings(restore_programs=[CANARY, STAYS]))


def r14d(suite: Suite, expect: Expect) -> None:
    survivor(suite, expect, "gate-agent first --ignore-hangup", AGENT, settings())


def r14f(suite: Suite, expect: Expect) -> None:
    survivor(suite, expect, "gate-agent first --ignore-hangup", AGENT, settings(), from_boltty=AGENT)


def r14e(suite: Suite, expect: Expect) -> None:
    with suite.server(settings(restore_programs=[CANARY, STAYS])) as h:
        h.pane("c0", CANARY)
        folders = ("other-boot", "other-start", "other-user", "unknown")
        tabs = [h.pane(folder, STAYS) for folder in folders]
        h.settle()
        mark = len(h.log())
        h.crash()
        need(len(h.alive(*STAYS.split()[1:])) == len(folders), "a program did not outlive its server")
        path = h.restore_folder / "state.json"
        state = json.loads(path.read_text())
        kept = [state["terminals"][tab] for tab in tabs]
        need(all(PROCESS_KEY in pane for pane in kept), f"the state file has no {PROCESS_KEY}")
        kept[0][PROCESS_KEY]["boot_id"] = "00000000-0000-4000-8000-000000000000"
        # As if the pid had been given to a later process.
        kept[1][PROCESS_KEY]["start"] += 1
        # The first process of the system: alive, all three values true, but not this user's.
        first = int(Path("/proc/1/stat").read_text().rsplit(")", 1)[1].split()[19])
        kept[2][PROCESS_KEY].update({"pid": 1, "start": first})
        del kept[3][PROCESS_KEY]
        path.write_text(json.dumps(state), encoding="utf-8")
        h.start()
        h.back(mark)
        want = [("gate-prog", tuple(STAYS.split()[1:]), folder) for folder in folders]
        expect.equal("started", h.starts(mark), want)


def twice(suite: Suite, expect: Expect, fill: Callable[[Rig], None], want: list[Start]) -> None:
    with suite.server() as h:
        h.pane("c0", CANARY)
        fill(h)
        for turn in ("first", "second"):
            mark = h.reboot_and_wait()
            expect.equal(f"{turn} reboot: started", h.starts(mark), want)


def r15(suite: Suite, expect: Expect) -> None:
    twice(
        suite,
        expect,
        lambda h: void(h.pane("ours", "gate-agent first", from_boltty=AGENT)),
        [("gate-agent", tuple(CONTINUE), "ours")],
    )


def void(_: Any) -> None:
    """Takes a value and gives none, for a lambda whose result is not wanted."""


def r15b(suite: Suite, expect: Expect) -> None:
    twice(suite, expect, lambda h: void(h.pane("typed", "gate-agent first")), [resumed("typed")])


def before_connect(suite: Suite, expect: Expect, reboots: int) -> None:
    """`reboots` reboots with nobody connected, then a client: what waited for it starts, once."""
    with suite.server(settings(restore_when="connect", restore_programs=[CANARY, "gate-prog work"])) as h:
        h.pane("ours", "gate-agent first", from_boltty=AGENT)
        h.pane("listed", "gate-prog work")
        h.settle()
        mark = len(h.log())
        for _ in range(reboots):
            h.reboot()
            h.settle()
        expect.equal("started with nobody connected", h.log()[mark:], [])
        client = h.attach("gate-one")
        wait(lambda: len(h.log()) >= mark + 2, 20)
        time.sleep(2)
        want = [("gate-agent", tuple(CONTINUE), "ours"), ("gate-prog", ("work",), "listed")]
        expect.equal("started once connected", h.starts(mark), want)
        del client


def r15c(suite: Suite, expect: Expect) -> None:
    before_connect(suite, expect, 2)


def r15d(suite: Suite, expect: Expect) -> None:
    before_connect(suite, expect, 1)


def r16(suite: Suite, expect: Expect) -> None:
    with suite.server() as h:
        h.pane("c0", CANARY)
        h.quit(h.pane("typed", "gate-agent first"))
        h.quit(h.pane("ours", "gate-agent first", from_boltty=AGENT))
        moved = h.pane("moved", "gate-agent first", from_boltty=AGENT)
        h.quit(moved)
        h.run_in(moved, "gate-prog else")
        # Longer than a build may hold an ended agent for an orderly shutdown (R19).
        time.sleep(QUIT_FOR)
        mark = h.reboot_and_wait()
        expect.equal("started after the reboot", h.starts(mark), [])


def show_in(h: Rig, folder: str, data: bytes) -> None:
    """`data` written to the terminal of the stand-in running in ~/`folder`, as a program showing a file does."""
    pid = next(e["pid"] for e in reversed(h.log()) if Path(e["cwd"]).name == folder)
    with Path(os.readlink(f"/proc/{pid}/fd/1")).open("wb", buffering=0) as terminal:
        terminal.write(data)


def r16b(suite: Suite, expect: Expect) -> None:
    with suite.server(settings(restore_programs=[CANARY, "gate-prog work"])) as h:
        h.pane("c0", CANARY)
        for kind, shown in (("prompt", FAKE_PROMPT), ("command", FAKE_COMMAND)):
            h.pane(f"ours-{kind}", "gate-agent first", from_boltty=AGENT)
            h.pane(f"listed-{kind}", "gate-prog work")
            h.settle()
            for folder in (f"ours-{kind}", f"listed-{kind}"):
                show_in(h, folder, shown)
        # Longer than a build may hold an ended agent for an orderly shutdown (R19).
        time.sleep(QUIT_FOR)
        need(len(h.alive("first")) == 2 and len(h.alive("work")) == 2, "a stand-in ended by itself")
        mark = h.reboot_and_wait()
        want = [resumed("ours-command"), resumed("ours-prompt")]
        want += [("gate-prog", ("work",), "listed-command"), ("gate-prog", ("work",), "listed-prompt")]
        expect.equal("started", h.starts(mark), want)


def r16c(suite: Suite, expect: Expect) -> None:
    with suite.server(settings(agents=[own()])) as h:
        h.pane("c0", CANARY)
        want = []
        for folder, shown in (("command", FAKE_COMMAND), ("prompt", FAKE_PROMPT)):
            h.pane(folder, "gate-agent first")
            want.append(("gate-agent", ("--resume", h.log()[-1]["conversation"]), folder))
            h.settle()
            show_in(h, folder, shown)
        time.sleep(QUIT_FOR)
        need(len(h.alive("first")) == 2, "a stand-in ended by itself")
        mark = h.reboot_and_wait()
        expect.equal("started", h.starts(mark), sorted(want))


def stop_and_start(h: Rig, stop: Callable[[], None]) -> int:
    """Stops the server in an orderly way, ends what is left of its panes, starts it again; the log's length before."""
    mark = len(h.log())
    stop()
    assert h.process
    h.process.wait(15)
    h.reboot()
    h.back(mark)
    return mark


def r19(suite: Suite, expect: Expect) -> None:
    with suite.server(settings(restore_programs=[CANARY, "gate-prog work"])) as h:
        h.pane("c0", CANARY)
        h.pane("ours", "gate-agent first", from_boltty=AGENT)
        h.pane("listed", "gate-prog work")
        h.settle()
        # As a logout does it: the panes' programs first, the server last. The canary is left to die with the server.
        for pid in h.alive("first") + h.alive("work"):
            os.kill(pid, signal.SIGTERM)
        need(wait(lambda: not h.alive("first") and not h.alive("work"), 2), "a stand-in outlived SIGTERM")
        time.sleep(2)
        mark = stop_and_start(h, h.stop)
        want = [("gate-agent", tuple(CONTINUE), "ours"), ("gate-prog", ("work",), "listed")]
        expect.equal("started after the shutdown", h.starts(mark), want)


def r19b(suite: Suite, expect: Expect) -> None:
    with suite.server() as h:
        h.pane("c0", CANARY)
        tab = h.pane("ours", "gate-agent first", from_boltty=AGENT)
        h.settle()
        h.quit(tab)
        time.sleep(2)
        assert h.owner
        owner = h.owner
        mark = stop_and_start(h, lambda: void(owner.call(3, "server_stop")))
        expect.equal("started after the stop", h.starts(mark), [])


def r19c(suite: Suite, expect: Expect) -> None:
    with suite.server() as h:
        h.pane("c0", CANARY)
        tab = h.pane("ours", "gate-agent first", from_boltty=AGENT)
        h.settle()
        h.quit(tab)
        time.sleep(QUIT_FOR)
        mark = stop_and_start(h, h.stop)
        expect.equal("started after the shutdown", h.starts(mark), [])


def r17(suite: Suite, expect: Expect) -> None:
    listed = {"restore_programs": [CANARY, "gate-agent first"], "restore_when": "connect"}
    for mode, want in (("typed", [resumed("p1")]), ("off", [])):
        with suite.server(settings(**listed, **{MODE: mode})) as h:
            h.pane("c0", CANARY)
            h.pane("p1", "gate-agent first")
            h.settle()
            mark = len(h.log())
            h.reboot()
            clients = [h.attach("gate-one"), h.attach("gate-two")]
            h.back(mark)
            expect.equal(f"restore_agents {mode}: started", h.starts(mark), want)
            del clients


def r18(suite: Suite, expect: Expect) -> None:
    with suite.server() as h:
        h.pane("c0", CANARY)
        h.pane("p2", "gate-agent first")
        h.settle()
        mark = len(h.log())
        assert h.owner
        # A new build at the server's path (a fresh copy, a new inode), as a package upgrade leaves it.
        staged = h.program.with_name(".staged")
        shutil.copy2(h.program, staged)
        os.replace(staged, h.program)
        reply = h.owner.call(3, "update_server")
        need(reply.get("updating") is True, f"update_server: {reply}")
        time.sleep(3)
        h.owner = Conn(h.sock)
        h.owner.call(3, "auth", token=Path(str(h.sock) + ".owner").read_text().strip())
        h.pid = int(h.owner.call(3, "hello")["server_pid"])
        time.sleep(5)
        expect.equal("started by the update", h.log()[mark:], [])
        expect.equal("restored lines", [x for p in h.panes() for x in restored_lines(h.text(p))], [])
        mark = h.reboot_and_wait()
        expect.equal("started after the reboot", h.starts(mark), [resumed("p2")])


def own_conversations(h: Rig, folders: tuple[str, ...]) -> list[Start]:
    """The agents in `folders` resumed with the conversation each of them opened last."""
    last = {Path(entry["cwd"]).name: entry["conversation"] for entry in h.log() if entry["name"] == "gate-agent"}
    return [("gate-agent", ("--resume", last[folder]), folder) for folder in folders]


@contextmanager
def keyring_server(suite: Suite) -> Iterator[tuple[Rig, Keyring]]:
    """A server whose private keyring is open and holds a sign-in, with the canary running."""
    with tempfile.TemporaryDirectory(prefix="rk-") as folder:
        keyring = Keyring(
            Path(folder) / "keyring", "open", {"chatgpt": json.dumps({"access_token": "kst-" + "4e1b9c70" * 5})}
        )
        try:
            changed = settings(agents=[own()], restore_programs=[CANARY, "gate-prog work"])
            with suite.server(changed, {"DBUS_SESSION_BUS_ADDRESS": keyring.address}) as h:
                h.pane("c0", CANARY)
                yield h, keyring
        finally:
            keyring.close()


def three_kinds(h: Rig) -> None:
    h.pane("typed", "gate-agent first")
    h.pane("ours", "gate-agent first", from_boltty=AGENT)
    h.pane("listed", "gate-prog work")
    time.sleep(REREAD)


def three_back(h: Rig, expect: Expect, label: str) -> None:
    """A reboot, and the three programs of `three_kinds` started again as they were."""
    want = sorted([*own_conversations(h, ("typed", "ours")), ("gate-prog", ("work",), "listed")])
    h.settle()
    saved_panes = {
        Path(pane["cwd"]).name: {key: pane.get(key) for key in ("command", RUN_KEY)}
        for pane in json.loads((h.restore_folder / "state.json").read_text())["terminals"].values()
    }
    mark = len(h.log())
    h.reboot()
    # The canary may be what is missing here, so it is looked at like the others, once they had time to start.
    canary_back = wait(lambda: any(e["argv"] == ["canary"] for e in h.log()[mark:]), 25)
    time.sleep(2)
    expect.equal(f"{label}: started", h.starts(mark), want)
    expect.that(canary_back, f"{label}: the canary is not back; the tabs were saved as {saved_panes}")


def r20(suite: Suite, expect: Expect) -> None:
    with keyring_server(suite) as (h, keyring):
        three_kinds(h)
        h.settle()
        keyring.sleep()
        three_back(h, expect, "the first reboot")


def r20b(suite: Suite, expect: Expect) -> None:
    with keyring_server(suite) as (h, keyring):
        three_kinds(h)
        h.settle()
        keyring.sleep()
        three_back(h, expect, "the first reboot")
        time.sleep(30)
        three_back(h, expect, "the second reboot")


def r20d(suite: Suite, expect: Expect) -> None:
    with keyring_server(suite) as (h, keyring):
        three_kinds(h)
        h.settle()
        keyring.sleep()
        for turn in range(1, 9):
            three_back(h, expect, f"reboot {turn}")
            if expect.problems:
                return


def r20c(suite: Suite, expect: Expect) -> None:
    words = "words-nobody-checked"
    with keyring_server(suite) as (h, keyring):
        h.settle()
        keyring.sleep()
        h.reboot_and_wait()
        h.pane("typed", f"gate-agent {words}")
        found: set[str] = set()
        end = time.monotonic() + REREAD + 4
        while time.monotonic() < end:
            for path in h.restore_folder.glob("*"):
                with suppress(OSError):
                    if words.encode() in path.read_bytes():
                        found.add(path.name)
            time.sleep(0.05)
        expect.equal("saved files with the typed words", sorted(found), [])
        want = own_conversations(h, ("typed",))
        mark = h.reboot_and_wait()
        expect.equal("started", h.starts(mark), want)


def r21(suite: Suite, expect: Expect) -> None:
    word, host = "plum-orchard-lantern-meadow", "127.0.0.1:9"
    address = f"http://{host}/v1"
    with keyring_server(suite) as (h, keyring):
        h.pane("typed", f"gate-agent --label {word}")
        file = h.restore_folder / "state.json"

        def command() -> str | None:
            panes = json.loads(file.read_text())["terminals"].values()
            return next((pane.get("command") for pane in panes if Path(pane["cwd"]).name == "typed"), None)

        # Without this the check would pass on a line that was never saved, or was masked from the start.
        wait(lambda: command() is not None, REREAD + 6)
        if not expect.equal("the command saved before", command(), f"gate-agent --label {word}"):
            return
        keyring.store_key(host, address, word)
        model = {"name": "gate-model", "kind": "local", "server": "lmstudio", "protocol": "openai", "url": address}
        assert h.owner
        h.owner.call(4, "ai_models_set", ai_models=[{**model, "model": "gate"}], ai_default="gate-model")
        wait(lambda: word not in file.read_text(), 6)
        expect.equal("the command saved 6 s after the word was stored", command(), f"gate-agent --label {'*' * len(word)}")
        expect.that(word not in file.read_text(), "state.json still holds the word")


CHECKS: dict[str, tuple[str, Callable[[Suite, Expect], None]]] = {
    "R1": ("typed-agent-back", r1),
    "R2": ("not-an-agent", r2),
    "R2b": ("agent-in-a-longer-command", r2b),
    "R3": ("wrapper-entry", r3),
    "R4": ("three-modes", r4),
    "R4b": ("ai-features-off", r4b),
    "R5": ("no-resume-command", r5),
    "R6": ("own-conversation", r6),
    "R6b": ("one-pane-per-conversation", r6b),
    "R6c": ("id-never-typed", r6c),
    "R7": ("conversation-unknown", r7),
    "R7b": ("one-latest-per-folder", r7b),
    "R7c": ("stale-session-file", r7c),
    "R8": ("menu-command", r8),
    "R8b": ("menu-refusals", r8b),
    "R9": ("ended-program", r9),
    "R10": ("folder-gone", r10),
    "R11": ("old-state-file", r11),
    "R11b": ("older-server-reads-it", r11b),
    "R12": ("quoted-command", r12),
    "R12b": ("hostile-state-file", r12b),
    "R12c": ("hostile-agent-run", r12c),
    "R13": ("hostile-session-files", r13),
    "R13b": ("session-file-only-read", r13b),
    "R13c": ("half-written-session-file", r13c),
    "R14": ("interrupted", r14),
    "R14b": ("crash-loop", r14b),
    "R14c": ("server-alone-killed", r14c),
    "R14d": ("surviving-agent", r14d),
    "R14e": ("not-the-same-process", r14e),
    "R14f": ("surviving-agent-from-boltty", r14f),
    "R15": ("two-reboots", r15),
    "R15b": ("two-reboots-typed", r15b),
    "R15c": ("reboot-before-connect", r15c),
    "R15d": ("one-reboot-then-connect", r15d),
    "R16": ("quit-before", r16),
    "R16b": ("fake-prompt-marks", r16b),
    "R16c": ("fake-marks-typed-agent", r16c),
    "R19": ("orderly-shutdown", r19),
    "R19b": ("quit-then-stopped", r19b),
    "R19c": ("quit-then-shutdown", r19c),
    "R17": ("one-start", r17),
    "R18": ("update-then-reboot", r18),
    "R20": ("silent-keyring", r20),
    "R20b": ("silent-keyring-twice", r20b),
    "R20c": ("typed-while-silent", r20c),
    "R20d": ("silent-keyring-eight-times", r20d),
    "R21": ("secret-known-later", r21),
}
# Each planted fault (BOLTTY_CONTROL_FAULT on the server) and the checks it must fail; every other check passes.
FAULTS: dict[str, list[str]] = {
    "typed-agent-ignored": [
        *(
            "R1",
            "R3",
            "R4",
            "R6",
            "R6b",
            "R7",
            "R7b",
            "R7c",
            "R10",
            "R11b",
            "R12c",
            "R13",
            "R13b",
            "R13c",
            "R14d",
            "R15b",
            "R16c",
            "R17",
            "R18",
            "R20",
            "R20b",
            "R20c",
            "R20d",
        )
    ],
    "agent-by-any-word": ["R2"],
    "wrapper-as-agent": ["R2", "R3"],
    "longer-command-unsaid": ["R2b"],
    "longer-command-started": ["R2b", "R2"],
    "agent-mode-ignored": ["R4", "R17"],
    "agent-resumed-without-ai": ["R4b"],
    "resume-guessed": ["R5"],
    "conversation-from-folder": ["R6", "R16c"],
    "conversation-in-every-pane": ["R6b"],
    "conversation-in-typed-line": ["R6c"],
    "conversation-in-every-environment": ["R6c"],
    "conversation-typed-in-any-shell": ["R6c"],
    "prompt-mark-ends-agent": ["R16b", "R16c"],
    "placeholder-typed": ["R7", "R7b", "R7c", "R12c", "R13"],
    "latest-in-every-pane": ["R7b"],
    "stale-conversation-file": ["R7c"],
    "unsafe-program-added": ["R8b"],
    "unlisted-program-started": ["R2", "R3", "R8", "R9", "R11", "R12b", "R16"],
    "gone-folder-started": ["R10"],
    "old-state-refused": ["R11"],
    "state-version-raised": ["R11b"],
    "entry-respaced": ["R8", "R12"],
    "state-line-typed": ["R12b"],
    "conversation-unchecked": ["R12c", "R13"],
    "session-file-any-owner": ["R13"],
    "session-file-link-followed": ["R13"],
    "session-file-unbounded": ["R13"],
    "session-file-limit-too-low": ["R13b"],
    "session-file-rewritten": ["R13b"],
    "session-file-kept": ["R13b"],
    "half-file-final": ["R13c"],
    "programs-restarted": ["R14"],
    "started-twice": ["R14b", "R15c", "R15d", "R17"],
    "survivor-ignored": ["R14c", "R14d", "R14f"],
    "survivor-by-pid-alone": ["R14e"],
    "agent-lost-on-second-restart": ["R15", "R15b"],
    "waiting-start-forgotten": ["R15c"],
    "ended-agent-resumed": ["R16", "R19b", "R19c"],
    "agent-lost-on-update": ["R18"],
    "stopping-agent-forgotten": ["R19"],
    "masked-line-kept": ["R21"],
    # Not R20d: its reboots follow within the 25 s in which a start counts as what was typed.
    "held-line-is-nothing": ["R20b", "R20c"],
}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--server", required=True, help="the boltty-server program")
    parser.add_argument("--old-server", help="a boltty-server from before this feature (R11b)")
    parser.add_argument("--fault", choices=FAULTS)
    parser.add_argument("--only", help="comma-separated check numbers")
    parser.add_argument("--jobs", type=int, default=6, help="checks run at once, each with its own server")
    parser.add_argument("--keep", action="store_true")
    arguments = parser.parse_args()
    wanted = arguments.only.split(",") if arguments.only else [n for n in CHECKS if n != "R11b" or arguments.old_server]
    if unknown := [number for number in wanted if number not in CHECKS]:
        parser.error(f"unknown checks: {unknown}")
    take_lock(Path(__file__).resolve(), sys.argv[1:])
    suite = Suite(Path(arguments.server).resolve(), None, arguments.fault, arguments.keep, False)
    suite.old = Path(arguments.old_server).resolve() if arguments.old_server else None
    with ThreadPoolExecutor(arguments.jobs) as pool:
        for number in wanted:
            pool.submit(suite.run, number, *CHECKS[number])
    return suite.finish()


if __name__ == "__main__":
    sys.exit(main())
