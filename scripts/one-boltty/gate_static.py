#!/usr/bin/env python3
"""Gate for the static boltty-server and boltty-cli, the two programs a VPS needs (no window, no graphics).

Usage: gate_static.py --bin DIR [--tree DIR] [--programs NAME,...] [--only ST1,ST2,...] [--fault NAME]

--bin is the folder holding the static programs built by `scripts/build-programs.sh --release --static` (target
x86_64-unknown-linux-musl); --tree is the source tree they were built from (default: this checkout). --programs
names the programs looked at (default boltty-server and boltty-cli). Every program runs in an empty environment: a
scratch HOME and runtime folder, PATH=/usr/bin:/bin, no display, standard input closed unless the check feeds it.

Expected results, worked out before the build option was written:
  ST1 static   each program is a 64-bit x86-64 ELF file with no PT_INTERP program header and no DT_NEEDED entry in
               its dynamic section (a static-pie has the section but no entries): no dynamic loader, no libc, no
               libsqlite3, no libgcc_s is asked for.
  ST2 runs     boltty-server --help: exit 0, "usage" on standard output; boltty-server --version: exit 0 and a line
               "boltty-server " plus a version; boltty-cli --help: exit 0, "usage" on standard output; then
               `boltty-server --stdio --lanes` answers the 8 bytes BLTYLNS1 with the same 8 bytes within 10 s and
               exits 0 within 5 s once its standard input closes, saying nothing on standard error; then a
               boltty-server started on a private socket answers `--stdio` with {"v":3,"id":"1","op":"hello"}
               with ok true and its own pid (the bundled sqlite opened its database, the socket and threads work).
  ST3 paths    gate_release_paths.py's RP1 on these programs: no path of the build machine, expected zero hits.
  ST4 debug    no section whose name starts with .debug or .zdebug, and no .symtab, in any program.
  ST5 option   scripts/build-programs.sh in --tree takes --static and names the target x86_64-unknown-linux-musl.

Planted faults:
  dynamic-binary    ST1 looks at a dynamically linked system program instead of boltty-server.
  lanes-bad-magic   ST2 sends BLTYLNS0 and expects the bridge to answer BLTYLNS1 all the same.
  path-planted      ST3 runs RP1 with its own planted fault (a home path appended to boltty-cli).
  debug-planted     ST4 adds a section name .debug_info to the list it read from boltty-server.
  option-dropped    ST5 reads a copy of build-programs.sh with every "--static" and the musl target removed.

Prints "PASS STn name" or "FAIL STn name: why" per check, then PASS (exit 0) or FAIL (exit 1).
"""

from __future__ import annotations

import argparse
import json
import os
import re
import select
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import time
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
DEFAULT_PROGRAMS = ("boltty-server", "boltty-cli")
CHECKS = ("ST1", "ST2", "ST3", "ST4", "ST5")
NAMES = {
    "ST1": "static",
    "ST2": "runs",
    "ST3": "paths",
    "ST4": "debug",
    "ST5": "option",
}
# fault -> the checks it must fail (gate-final.sh reads this map).
FAULTS = {
    "dynamic-binary": ("ST1",),
    "lanes-bad-magic": ("ST2",),
    "path-planted": ("ST3",),
    "debug-planted": ("ST4",),
    "option-dropped": ("ST5",),
}
MAGIC = b"BLTYLNS1"
HELLO = '{"v":3,"id":"1","op":"hello"}\n'
PT_DYNAMIC = 2
PT_INTERP = 3
DT_NEEDED = 1
EM_X86_64 = 62
DYNAMIC_PROGRAM = Path("/usr/bin/env")


class Elf:
    """The parts of an ELF64 file the gate reads: program header types, DT_NEEDED count and section names."""

    def __init__(self, path: Path) -> None:
        self.data = path.read_bytes()
        data = self.data
        if data[:4] != b"\x7fELF" or data[4] != 2 or data[5] != 1:
            raise ValueError(f"{path.name} is not a little-endian ELF64 file")
        self.machine = struct.unpack_from("<H", data, 18)[0]
        phoff = struct.unpack_from("<Q", data, 32)[0]
        shoff = struct.unpack_from("<Q", data, 40)[0]
        phentsize, phnum, shentsize, shnum, shstrndx = struct.unpack_from(
            "<HHHHH", data, 54
        )
        self.segments = []
        for index in range(phnum):
            at = phoff + index * phentsize
            kind = struct.unpack_from("<I", data, at)[0]
            offset, filesz = (
                struct.unpack_from("<QQ", data, at + 8)[0],
                struct.unpack_from("<Q", data, at + 32)[0],
            )
            self.segments.append((kind, offset, filesz))
        self.needed = 0
        for kind, offset, filesz in self.segments:
            if kind != PT_DYNAMIC:
                continue
            for at in range(offset, offset + filesz, 16):
                tag = struct.unpack_from("<q", data, at)[0]
                if tag == 0:
                    break
                if tag == DT_NEEDED:
                    self.needed += 1
        self.sections = self.section_names(shoff, shentsize, shnum, shstrndx)

    def section_names(
        self, shoff: int, shentsize: int, shnum: int, shstrndx: int
    ) -> list[str]:
        if not shoff or not shnum:
            return []
        data = self.data
        headers = [shoff + index * shentsize for index in range(shnum)]
        str_offset = struct.unpack_from("<Q", data, headers[shstrndx] + 24)[0]
        names = []
        for at in headers:
            name = struct.unpack_from("<I", data, at)[0]
            end = data.index(b"\0", str_offset + name)
            names.append(data[str_offset + name : end].decode(errors="replace"))
        return names

    @property
    def interpreter(self) -> bool:
        return any(kind == PT_INTERP for kind, _, _ in self.segments)


class Rig:
    """The empty environment programs run in, and the scratch folders they may write to."""

    def __init__(self, args: argparse.Namespace) -> None:
        self.args = args
        self.bin: Path = args.bin.resolve()
        self.tree: Path = args.tree.resolve()
        self.programs = (
            tuple(args.programs.split(",")) if args.programs else DEFAULT_PROGRAMS
        )
        self.fault: str | None = args.fault
        self.root = Path(tempfile.mkdtemp(prefix="boltty-static-"))
        self.home = self.root / "home"
        self.runtime = self.root / "run"
        self.home.mkdir()
        self.runtime.mkdir(mode=0o700)
        self.env = {
            "HOME": str(self.home),
            "XDG_CONFIG_HOME": str(self.home / ".config"),
            "XDG_RUNTIME_DIR": str(self.runtime),
            "PATH": "/usr/bin:/bin",
        }

    def program(self, name: str) -> Path:
        return self.bin / name

    def close(self) -> None:
        shutil.rmtree(self.root, ignore_errors=True)


def run_plain(rig: Rig, name: str, *args: str) -> tuple[int, str, str]:
    try:
        done = subprocess.run(
            [str(rig.program(name)), *args],
            env=rig.env,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            timeout=15,
            check=False,
        )
    except subprocess.TimeoutExpired:
        return 124, "", "no end within 15 s"
    return done.returncode, done.stdout, done.stderr


def st1(rig: Rig) -> list[str]:
    wrong = []
    for name in rig.programs:
        path = rig.program(name)
        if rig.fault == "dynamic-binary" and name == "boltty-server":
            path = DYNAMIC_PROGRAM
        if not path.is_file():
            wrong.append(f"{name}: not found in {rig.bin}")
            continue
        try:
            elf = Elf(path)
        except ValueError as error:
            wrong.append(str(error))
            continue
        if elf.machine != EM_X86_64:
            wrong.append(f"{name}: machine {elf.machine}, want {EM_X86_64} (x86-64)")
        if elf.interpreter:
            wrong.append(
                f"{name}: has a PT_INTERP header (a dynamic loader is asked for)"
            )
        if elf.needed:
            wrong.append(
                f"{name}: {elf.needed} DT_NEEDED entries (shared libraries are asked for)"
            )
    return wrong


def lanes_check(rig: Rig, work: Path) -> list[str]:
    server = rig.program("boltty-server")
    sent = b"BLTYLNS0" if rig.fault == "lanes-bad-magic" else MAGIC
    process = subprocess.Popen(
        [str(server), "--stdio", "--lanes", "--socket", str(work / "lanes.sock")],
        env=rig.env,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    wrong = []
    try:
        assert (
            process.stdin is not None
            and process.stdout is not None
            and process.stderr is not None
        )
        process.stdin.write(sent)
        process.stdin.flush()
        ready, _, _ = select.select([process.stdout], [], [], 10)
        reply = os.read(process.stdout.fileno(), 8) if ready else b""
        if reply != MAGIC:
            wrong.append(
                f"--stdio --lanes: answered {reply!r} to {sent!r}, want {MAGIC!r}"
            )
        process.stdin.close()
        try:
            code = process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            wrong.append(
                "--stdio --lanes: did not end within 5 s of its standard input closing"
            )
            code = None
        err = process.stderr.read().decode(errors="replace").strip()
        if code not in (0, None):
            wrong.append(f"--stdio --lanes: exit {code}, stderr {err[:100]!r}")
        elif err and not wrong:
            wrong.append(f"--stdio --lanes: stderr holds {err[:100]!r}")
    finally:
        process.kill()
        process.wait()
    return wrong


def served_by(spawned: int) -> int:
    """The session server a started boltty-server runs: the started process itself, or, when that process is the
    server's reaper (`--reaper` in its command line, a server without a unit of its own), its child running the same
    program. A process that cannot be read is returned as it is."""
    try:
        argv = Path(f"/proc/{spawned}/cmdline").read_bytes().split(b"\0")
        exe = os.readlink(f"/proc/{spawned}/exe")
    except OSError:
        return spawned
    if b"--reaper" not in argv:
        return spawned
    found = []
    for task in Path(f"/proc/{spawned}/task").iterdir():
        for child in (task / "children").read_text().split():
            try:
                if os.readlink(f"/proc/{child}/exe") == exe:
                    found.append(int(child))
            except OSError:
                continue
    return found[0] if len(found) == 1 else spawned


def serve_check(rig: Rig, work: Path) -> list[str]:
    server = rig.program("boltty-server")
    sock = work / "serve.sock"
    process = subprocess.Popen(
        [str(server), "--socket", str(sock)],
        env=rig.env,
        cwd=rig.home,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        start_new_session=True,
    )
    try:
        deadline = time.monotonic() + 10
        while time.monotonic() < deadline and not sock.exists():
            time.sleep(0.1)
        if not sock.exists():
            return ["a server on a private socket made no socket within 10 s"]
        time.sleep(0.3)
        done = subprocess.run(
            [str(server), "--stdio", "--socket", str(sock)],
            input=HELLO,
            env=rig.env,
            capture_output=True,
            text=True,
            timeout=10,
            check=False,
        )
        line = (done.stdout.splitlines() or [""])[0]
        try:
            reply = json.loads(line)
        except ValueError:
            reply = {}
        pid = served_by(process.pid)
        if (
            reply.get("ok") is not True
            or reply.get("result", {}).get("server_pid") != pid
        ):
            return [
                f"--stdio hello: {line[:160]!r}, want ok true and server_pid {pid}"
            ]
        return []
    finally:
        try:
            os.killpg(os.getpgid(process.pid), signal.SIGKILL)
        except OSError:
            pass
        process.wait()


def st2(rig: Rig) -> list[str]:
    wrong = []
    for name, flag in (("boltty-server", "--help"), ("boltty-cli", "--help")):
        if name not in rig.programs:
            continue
        code, said, err = run_plain(rig, name, flag)
        if code != 0 or "usage" not in said.lower():
            wrong.append(
                f"{name} {flag}: exit {code}, stdout {said.strip()[:60]!r}, stderr {err.strip()[:80]!r}"
            )
    if "boltty-server" in rig.programs:
        code, said, err = run_plain(rig, "boltty-server", "--version")
        if code != 0 or not re.fullmatch(r"boltty-server \S+\n", said):
            wrong.append(
                f"boltty-server --version: exit {code}, stdout {said.strip()[:60]!r}, stderr {err.strip()[:80]!r}"
            )
        # A server refuses a socket folder others can write to: private, like the runtime folder.
        work = rig.root / "work"
        work.mkdir(mode=0o700)
        wrong += lanes_check(rig, work)
        wrong += serve_check(rig, work)
    return wrong


def st3(rig: Rig) -> list[str]:
    command = [
        sys.executable,
        "-B",
        str(rig.tree / "scripts/one-boltty/gate_release_paths.py"),
        "--bin",
        str(rig.bin),
        "--tree",
        str(rig.tree),
        "--programs",
        ",".join(rig.programs),
        "--only",
        "RP1",
    ]
    if rig.fault == "path-planted":
        command += ["--fault", "path-planted"]
    done = subprocess.run(
        command, capture_output=True, text=True, timeout=300, check=False
    )
    if done.returncode == 0:
        return []
    return [
        line for line in done.stdout.splitlines() if line.strip() and line != "FAIL"
    ][:6] or [done.stderr[:200]]


def st4(rig: Rig) -> list[str]:
    wrong = []
    for name in rig.programs:
        path = rig.program(name)
        if not path.is_file():
            wrong.append(f"{name}: not found in {rig.bin}")
            continue
        sections = Elf(path).sections
        if rig.fault == "debug-planted" and name == "boltty-server":
            sections = [*sections, ".debug_info"]
        bad = [
            s for s in sections if s.startswith((".debug", ".zdebug")) or s == ".symtab"
        ]
        if bad:
            wrong.append(f"{name}: sections {bad[:4]}")
    return wrong


def st5(rig: Rig) -> list[str]:
    text = (rig.tree / "scripts/build-programs.sh").read_text(encoding="utf-8")
    if rig.fault == "option-dropped":
        text = text.replace("--static", "--dropped").replace(
            "x86_64-unknown-linux-musl", "dropped"
        )
    wrong = []
    if "--static" not in text:
        wrong.append("scripts/build-programs.sh does not mention --static")
    if "x86_64-unknown-linux-musl" not in text:
        wrong.append(
            "scripts/build-programs.sh does not name x86_64-unknown-linux-musl"
        )
    return wrong


BODIES = {"ST1": st1, "ST2": st2, "ST3": st3, "ST4": st4, "ST5": st5}


def main() -> int:
    parser = argparse.ArgumentParser(
        description="The static boltty-server and boltty-cli."
    )
    parser.add_argument("--bin", type=Path, required=True)
    parser.add_argument("--tree", type=Path, default=REPO)
    parser.add_argument("--programs", default="")
    parser.add_argument("--only", default="")
    parser.add_argument("--fault", choices=sorted(FAULTS))
    args = parser.parse_args()
    only = [c for c in args.only.split(",") if c]
    if set(only) - set(CHECKS):
        parser.error(f"unknown checks {sorted(set(only) - set(CHECKS))}")
    chosen = only or (list(FAULTS[args.fault]) if args.fault else list(CHECKS))
    rig = Rig(args)
    failed = False
    try:
        for check in CHECKS:
            if check not in chosen:
                continue
            wrong = BODIES[check](rig)
            if wrong:
                failed = True
                print(
                    f"FAIL {check} {NAMES[check]}: {len(wrong)} wrong; first: {wrong[0]}",
                    flush=True,
                )
                for line in wrong[1:6]:
                    print(f"  {line}", flush=True)
            else:
                print(f"PASS {check} {NAMES[check]}", flush=True)
    finally:
        rig.close()
    print("FAIL" if failed else "PASS")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
