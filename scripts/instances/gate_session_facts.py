#!/usr/bin/env python3
"""Gate: what `ls --json` says about a session, and values kept on it with `value NAME KEY [VALUE]` (F1 to F11).

Usage:
  gate_session_facts.py [--app WINDOW] [--bin DIR] [--old-bin DIR] [--only F1,F3] [--fault NAME]
                        [--manual-ok] [--keep]

Each session in `ls --json` keeps `tab_id` and `name` and gains, for the owner and for an instance that may drive this
one:
  attached    how many terminals are attached to it now (`attach` and `connect HOST SESSION`), a number
  program     the name of the program in the foreground of its focused pane, null when none runs
  cwd         that pane's folder, null when none runs
  log_folder  the folder its log goes to, null while logging is off or nothing was logged yet
  values      its values, an object of strings, {} when it has none

`value NAME KEY VALUE` keeps VALUE under KEY on session NAME and prints nothing; `value NAME KEY` prints it and a line
end; `value NAME KEY ""` takes it away. A VALUE that starts with a dash goes after `--`. The limits: a key has 1 to 64
characters, letters, digits, `.`, `_` and `-`, the first a letter or digit; a value has at most 4,096 bytes and no
control characters (line ends included); a session holds 32 values. Values are data: never typed, never run, never
given to a program, never logged. Every check runs inside a private sandbox (HOME, XDG folders, runtime folder) and
never touches the user's own server.

Checks, expected results fixed before the build:
  F1  fields             a session running `sleep` in a folder, once it printed a line: attached 0, program sleep,
                         that folder, the folder under logs/agents that ends with its name, values {}.
  F2  attached           0, then 2 with two attached terminals, 1 after one detaches, 0 after the other is killed.
  F3  program-and-cwd    a shell session: bash, then sleep while a sleep runs, then bash; cwd follows `cd`. A runner
                         session with nothing running and a session whose program ended: program and cwd null.
  F4  log-folder         null with the log off; after a rename the folder that ends with the new name.
  F5  old-fields-stay    `ls` prints the same lines; `tab_id` and `name` are as before; a program in a pane of the
                         server still gets `tab_id` and `name` alone from the server itself, and may not use
                         values: its `value` fails with a message and keeps nothing.
  F6  value              set, read, replaced, taken away; one never set, or taken away: exit 1, `boltty-cli: no value
                         KEY in session NAME`; no such session: `boltty-cli: no session named NAME`; `values` in `ls
                         --json` holds them all; the text comes back exactly, quotes and other scripts included.
  F7  limits             bad keys and bad values: exit 2, nothing kept; 64 characters and 4,096 bytes are taken; the
                         33rd key: exit 1, naming 32, while the 32 can still be replaced.
  F8  kept               values stay through `rename` and `update-server`; a new session with the name of an ended one
                         has none.
  F9  only-data          a value made of shell commands changes nothing on the session's screen, runs nothing, also
                         not after an update, and is in no log file.
  F10 driver             from a pane of an instance listed under driven_from: `ls --json` has the fields and values
                         can be set and read; from one that is not listed: refused, nothing kept.
  F11 old-and-new        (--old-bin DIR, an earlier release; MANUAL without it) that release's `ls --json` works on
                         this server; on that server this client's `ls --json` gives tab_id and name, and `value`
                         fails with a message.

Planted faults (BOLTTY_CONTROL_FAULT), each failing the checks named:
  facts-attached-stays   F2 (a terminal that went away still counts)
  facts-to-panes         F5 (programs in panes get the new fields)
  value-unlimited        F7 (no limits)
  value-lost-on-update   F8, F9
  value-typed            F9 (a value set is also typed into the session)
  value-any-driver       F10 (an instance that is not listed may set values)

Prints "PASS Fn name", "FAIL Fn name: why" or "MANUAL Fn name: why" per check, then "gate-session-facts: PASS"
(exit 0) or "gate-session-facts: FAIL ..." (exit 1).
"""

from __future__ import annotations

import argparse
import json
import shlex
import subprocess
import sys
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
for _folder in (HERE, HERE.parent, HERE.parent / "sessions"):
    if str(_folder) not in sys.path:
        sys.path.insert(0, str(_folder))

import instance_kit as kit
from gate_sessions_p2b import Attached
from instance_kit import Bins, Fail, Manual, Sandbox, run_python_in_pane, until

FIELDS = ("attached", "program", "cwd", "log_folder", "values")
BAD_KEYS = ("", "a b", "a=b", "a/b", ".a", "_a", "k\u00e9y", "a\n", "k" * 65)
BAD_VALUES = ("two\nlines", "a\tb", "\x1b[31mred", "bell\x07", "c1\u009b", "del\x7f", "v" * 4097, "\u00e9" * 2049)
# Runs each command given as JSON in argv[2] and writes [exit, stdout, stderr] of each to argv[1].
IN_PANE = r"""
import json, os, subprocess, sys
done = []
for words in json.loads(sys.argv[2]):
    got = subprocess.run(words, capture_output=True, text=True, stdin=subprocess.DEVNULL)
    done.append([got.returncode, got.stdout, got.stderr])
with open(sys.argv[1] + ".part", "w") as out:
    json.dump(done, out)
os.rename(sys.argv[1] + ".part", sys.argv[1])
"""
# Asks the server at argv[2] for the sessions as a program in one of its panes and writes the reply to argv[1].
LIST_IN_PANE = r"""
import json, os, socket, sys
with socket.socket(socket.AF_UNIX) as link:
    link.connect(sys.argv[2])
    link.sendall(b'{"v":4,"id":"1","op":"session_list"}\n')
    reply = link.makefile().readline()
with open(sys.argv[1] + ".part", "w") as out:
    out.write(reply)
os.rename(sys.argv[1] + ".part", sys.argv[1])
"""


def same(label: str, got: object, want: object) -> None:
    if got != want:
        raise Fail(f"{label}: got {got!r}, want {want!r}")


class Rig:
    """Private Light instances: `agents`, which `main` may drive, and `other`, which it may not."""

    def __init__(self, sb: Sandbox, log: str = "commands_and_output") -> None:
        self.sb = sb
        agents = {"name": "agents", "profile": "light", "log": log, "driven_from": ["main"]}
        sb.write_config({}, instances=[agents, {"name": "other", "profile": "light"}])

    def cli(self, *args: str, **options: Any) -> subprocess.CompletedProcess[str]:
        return self.sb.cli("--instance", "agents", *args, **options)

    def ok(self, *args: str) -> str:
        got = self.cli(*args)
        if got.returncode != 0:
            raise Fail(f"{shlex.join(args)[:80]}: exit {got.returncode}, {got.stderr.strip()[:160]!r}")
        return got.stdout

    def facts(self, name: str) -> dict[str, Any]:
        found = [entry for entry in json.loads(self.ok("ls", "--json"))["sessions"] if entry["name"] == name]
        if len(found) != 1:
            raise Fail(f"ls --json has {len(found)} sessions named {name}")
        missing = [field for field in FIELDS if field not in found[0]]
        if missing:
            raise Fail(f"ls --json has no {', '.join(missing)}: {found[0]}")
        return found[0]

    def becomes(self, name: str, field: str, want: object) -> None:
        got: list[object] = [None]

        def there() -> bool:
            got[0] = self.facts(name)[field]
            return got[0] == want and type(got[0]) is type(want)

        try:
            until(there, "", 5)
        except Fail as late:
            if str(late):
                raise
            raise Fail(f"{name}'s {field}: got {got[0]!r}, want {want!r}") from None

    def log_folder(self, name: str) -> str:
        """The session's log folder as it is on disk."""
        base = self.sb.logs_folder("agents")
        found = until(lambda: list(base.glob(f"*-{name}")), f"no log folder of {name}", 5)
        same(f"log folders of {name}", len(found), 1)
        return str(found[0])

    def value(self, name: str, key: str, want: str) -> None:
        got = self.cli("value", name, key)
        same(f"value {name} {key[:20]}", (got.returncode, got.stdout, got.stderr), (0, f"{want}\n", ""))

    def no_value(self, name: str, key: str) -> None:
        got = self.cli("value", name, key)
        want = (1, "", f"boltty-cli: no value {key} in session {name}\n")
        same(f"value {name} {key[:20]}", (got.returncode, got.stdout, got.stderr), want)


def check_f1(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        folder = kit.private_dir(sb.work / "some folder")
        rig.ok("new", "-d", "-s", "work", "-c", str(folder), "--", "sh", "-c", "echo hello; exec sleep 50")
        rig.becomes("work", "program", "sleep")
        rig.becomes("work", "log_folder", rig.log_folder("work"))
        facts = rig.facts("work")
        same("attached, cwd, values", [facts[f] for f in ("attached", "cwd", "values")], [0, str(folder), {}])


def check_f2(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        for name in ("work", "quiet"):
            rig.ok("new", "-d", "-s", name, "--", "sleep", "50")
        rig.becomes("work", "attached", 0)
        env = {**sb.env(), "TERM": "xterm-256color"}
        clients = [Attached(bins.cli, ["--instance", "agents", "attach", "work"], env) for _ in range(2)]
        try:
            rig.becomes("work", "attached", 2)
            same("the other session's attached", rig.facts("quiet")["attached"], 0)
            clients[0].write(b"\x00d")
            same("the client's exit", clients[0].exited(5), 0)
            rig.becomes("work", "attached", 1)
            clients[1].process.kill()
            rig.becomes("work", "attached", 0)
        finally:
            for client in clients:
                client.close()


def check_f3(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        folder, go = kit.private_dir(sb.work / "there"), sb.work / "go"
        rig.ok("new", "-d", "-s", "shell")
        rig.becomes("shell", "program", "bash")
        rig.ok("send", "shell", "--text", f"cd {shlex.quote(str(folder))}", "--keys", "Enter")
        rig.becomes("shell", "cwd", str(folder))
        rig.ok("send", "shell", "--text", "sleep 50", "--keys", "Enter")
        rig.becomes("shell", "program", "sleep")
        rig.ok("send", "shell", "--keys", "C-c")
        rig.becomes("shell", "program", "bash")
        rig.ok("run", "job", "--new", "--", "true")
        rig.becomes("job", "program", None)
        same("an idle runner's cwd", rig.facts("job")["cwd"], None)
        rig.ok("run", "job", "--no-wait", "--", "sleep", "50")
        rig.becomes("job", "program", "sleep")
        rig.ok("new", "-d", "-s", "over", "--", "sh", "-c", f"while [ ! -e {shlex.quote(str(go))} ]; do sleep 0.05; done")
        go.touch()
        rig.becomes("over", "program", None)
        same("an ended session's cwd", rig.facts("over")["cwd"], None)


def check_f4(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work / "on", bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        rig.ok("run", "early", "--new", "--", "echo", "one")
        rig.becomes("early", "log_folder", rig.log_folder("early"))
        rig.ok("rename", "early", "late")
        rig.ok("run", "late", "--", "echo", "two")
        folder = rig.log_folder("late")
        rig.becomes("late", "log_folder", folder)
        same("the folder is there", Path(folder).is_dir(), True)
    with Sandbox(work / "off", bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb, log="off")
        rig.ok("run", "job", "--new", "--", "echo", "one")
        same("log_folder with the log off", rig.facts("job")["log_folder"], None)


def check_f5(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        ids = {name: rig.ok("new", "-d", "-s", name, "--", "sleep", "50").strip() for name in ("one", "two")}
        same("ls", rig.ok("ls"), "one\ntwo\n")
        listed = json.loads(rig.ok("ls", "--json"))["sessions"]
        want = [{"tab_id": ids[name], "name": name} for name in ids]
        same("tab_id and name", [{key: entry[key] for key in ("tab_id", "name")} for entry in listed], want)
        sock = sb.socket_path("agents")
        reply, _ = run_python_in_pane(sock, LIST_IN_PANE, sb.work / "listed.json", args=[str(sock)])
        same("the list a pane's program gets", reply.get("result", reply), {"sessions": want})
        command = [str(bins.cli), "value", "one", "key", "planted", "--socket", str(sock)]
        done, _ = run_python_in_pane(sock, IN_PANE, sb.work / "tried.json", args=[json.dumps([command])])
        if done[0][0] == 0 or done[0][1] or not done[0][2].startswith("boltty-cli: "):
            raise Fail(f"value from a pane of the server: exit {done[0][0]}, {done[0][2]!r}")
        same("values after it", rig.facts("one")["values"], {})


def check_f6(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        for name in ("work", "spare"):
            rig.ok("new", "-d", "-s", name, "--", "sleep", "50")
        rig.no_value("work", "chat")
        same("setting prints", rig.ok("value", "work", "chat", "one"), "")
        rig.value("work", "chat", "one")
        rig.ok("value", "work", "chat", "two words")
        rig.value("work", "chat", "two words")
        odd = "it's \"quoted\" $HOME `x` \\n %s \u65e5\u672c \u00e9"
        rig.ok("value", "work", "log.dir_1-a", odd)
        rig.value("work", "log.dir_1-a", odd)
        rig.ok("value", "work", "minus", "--", "--5")
        rig.value("work", "minus", "--5")
        same("values", rig.facts("work")["values"], {"chat": "two words", "log.dir_1-a": odd, "minus": "--5"})
        same("the other session's values", rig.facts("spare")["values"], {})
        rig.ok("value", "work", "chat", "")
        rig.no_value("work", "chat")
        same("values left", sorted(rig.facts("work")["values"]), ["log.dir_1-a", "minus"])
        for words in (("nobody", "chat"), ("nobody", "chat", "x")):
            got = rig.cli("value", *words)
            want = (1, "", "boltty-cli: no session named nobody\n")
            same(f"value {' '.join(words)}", (got.returncode, got.stdout, got.stderr), want)
        for words in ((), ("work",), ("work", "chat", "a", "b")):
            got = rig.cli("value", *words)
            same(f"value {' '.join(words)}: exit and output", (got.returncode, got.stdout), (2, ""))


def check_f7(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        rig.ok("new", "-d", "-s", "work", "--", "sleep", "50")
        same("values before", rig.facts("work")["values"], {})
        wrong: list[str] = []
        tries = [(key, "x") for key in BAD_KEYS] + [("key", value) for value in BAD_VALUES]
        for key, value in tries:
            got = rig.cli("value", "work", key, value)
            if got.returncode != 2 or got.stdout or "\x1b" in got.stderr or "\x07" in got.stderr:
                wrong.append(f"{key[:12]!r} = {value[:12]!r}: exit {got.returncode}, {got.stderr[:80]!r}")
        if wrong:
            raise Fail(f"{len(wrong)} of {len(tries)} not refused: {'; '.join(wrong[:4])}")
        same("values after the bad ones", rig.facts("work")["values"], {})
        for key, value in (("k" * 64, "x"), ("full", "v" * 4096), ("accents", "\u00e9" * 2048)):
            rig.ok("value", "work", key, value)
            rig.value("work", key, value)
        for number in range(29):
            rig.ok("value", "work", f"n{number}", "x")
        over = rig.cli("value", "work", "one-more", "x")
        if over.returncode != 1 or over.stdout or "32" not in over.stderr:
            raise Fail(f"the 33rd value: exit {over.returncode}, {over.stderr!r}")
        rig.ok("value", "work", "n0", "new")
        rig.value("work", "n0", "new")
        same("values kept", len(rig.facts("work")["values"]), 32)


def check_f8(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        rig.ok("new", "-d", "-s", "work", "--", "sleep", "50")
        rig.ok("run", "job", "--new", "--", "true")
        for name in ("work", "job"):
            rig.ok("value", name, "chat", f"of-{name}")
        rig.ok("rename", "work", "later")
        rig.value("later", "chat", "of-work")
        for _ in range(2):
            rig.ok("update-server")
            rig.value("later", "chat", "of-work")
            rig.value("job", "chat", "of-job")
        rig.ok("kill", "later")
        rig.ok("new", "-d", "-s", "later", "--", "sleep", "50")
        rig.no_value("later", "chat")


def check_f9(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        mark, asked = sb.work / "ran", sb.work / "asked"
        value = f"$(touch {mark}); touch {mark} #only-data"
        rig.ok("new", "-d", "-s", "shell")
        rig.ok("send", "shell", "--text", "echo it-is-up", "--keys", "Enter")
        until(lambda: "\nit-is-up\n" in rig.ok("capture", "shell"), "the shell did not run a command", 5)
        before = rig.ok("capture", "shell")
        rig.ok("value", "shell", "chat", value)
        rig.ok("update-server")
        rig.value("shell", "chat", value)
        same("the screen", rig.ok("capture", "shell"), before)
        # The shell's next command shows that nothing waited in front of it.
        text = f"(set; ls -a) > {asked}.part; mv {asked}.part {asked}"
        rig.ok("send", "shell", "--text", text, "--keys", "Enter")
        until(asked.exists, "the shell did not run the gate's own command", 5)
        same("the value ran", mark.exists(), False)
        same("the value is in the shell", "only-data" in asked.read_text(errors="replace"), False)
        rig.ok("run", "job", "--new", "--", "true")
        logs = [path for path in sb.logs_folder("agents").rglob("*") if path.is_file()]
        same("logs with the value", [p.name for p in logs if b"only-data" in p.read_bytes()], [])


def check_f10(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        Rig(sb)
        sb.start_server(instance=None)
        for instance in ("agents", "other"):
            made = sb.cli("--instance", instance, "new", "-d", "-s", "work", "--", "sleep", "50")
            same(f"new on {instance}", made.returncode, 0)
        agents, other = ([str(bins.cli), "--instance", name] for name in ("agents", "other"))
        commands = [
            [*agents, "value", "work", "chat", "from-main"],
            [*agents, "value", "work", "chat"],
            [*agents, "ls", "--json"],
            [*other, "value", "work", "chat", "planted"],
        ]
        done, _ = run_python_in_pane(sb.socket_path("main"), IN_PANE, sb.work / "d.json", args=[json.dumps(commands)])
        same("the driver sets and reads", [done[0][:2], done[1][:2]], [[0, ""], [0, "from-main\n"]])
        listed = json.loads(done[2][1])["sessions"][0]
        same("the driver's ls --json", {f: listed.get(f) for f in ("attached", "values")},
             {"attached": 0, "values": {"chat": "from-main"}})  # fmt: skip
        if done[3][0] == 0 or done[3][1]:
            raise Fail(f"an instance that does not list main: exit {done[3][0]}, {done[3][1]!r}")
        got = sb.cli("--instance", "other", "value", "work", "chat")
        same("its value", (got.returncode, got.stdout), (1, ""))


def check_f11(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    if ns.old_bin is None:
        raise Manual("needs --old-bin DIR, an earlier release's programs")
    with Sandbox(work / "new", bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        made = rig.ok("new", "-d", "-s", "work", "--", "sleep", "50").strip()
        got = rig.cli("ls", "--json", binary=ns.old_bin / "boltty-cli")
        entry = json.loads(got.stdout)["sessions"][0]
        same("the older client's list", (got.returncode, entry["tab_id"], entry["name"]), (0, made, "work"))
    with Sandbox(work / "old", bins, ns.fault, keep=ns.keep) as sb:
        rig = Rig(sb)
        sb.start_server(instance="agents", binary=ns.old_bin / "boltty-server")
        made = rig.ok("new", "-d", "-s", "work", "--", "sleep", "50").strip()
        entry = json.loads(rig.ok("ls", "--json"))["sessions"][0]
        same("the older server's list", (entry["tab_id"], entry["name"]), (made, "work"))
        got = rig.cli("value", "work", "chat", "x")
        if got.returncode != 1 or got.stdout or not got.stderr.startswith("boltty-cli: "):
            raise Fail(f"value on the older server: exit {got.returncode}, {got.stdout!r}, {got.stderr[:120]!r}")


CHECKS = [
    ("F1", "fields", check_f1),
    ("F2", "attached", check_f2),
    ("F3", "program-and-cwd", check_f3),
    ("F4", "log-folder", check_f4),
    ("F5", "old-fields-stay", check_f5),
    ("F6", "value", check_f6),
    ("F7", "limits", check_f7),
    ("F8", "kept", check_f8),
    ("F9", "only-data", check_f9),
    ("F10", "driver", check_f10),
    ("F11", "old-and-new", check_f11),
]


def _extra_args(parser: argparse.ArgumentParser) -> None:
    parser.add_argument("--old-bin", type=Path, help="F11: a folder with an earlier release's programs")

# fault -> the checks it must fail, as the header says (gate-final.sh reads this map).
FAULTS = {
    "facts-attached-stays": ("F2",),
    "facts-to-panes": ("F5",),
    "value-unlimited": ("F7",),
    "value-lost-on-update": ("F8", "F9"),
    "value-typed": ("F9",),
    "value-any-driver": ("F10",),
}


def main() -> int:
    parser = kit.make_arg_parser("Gate for ls --json and value NAME KEY [VALUE]", extra=_extra_args)
    ns = parser.parse_args()
    return kit.run_suite("gate-session-facts", "BOLTTY_SESSION_FACTS_WORK", "boltty-facts-", CHECKS, ns)


if __name__ == "__main__":
    sys.exit(main())
