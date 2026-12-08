#!/usr/bin/env python3
"""Install commands gate: the remote window's "There is no boltty-server on HOST" dialog shows commands that work.

Usage: gate_install_commands.py --app BOLTTY --archive ARCHIVE [--sums SHA256SUMS] [--fault NAME] [--keep]
       gate_install_commands.py --text FILE --release V --archive ARCHIVE [--sums SHA256SUMS]

The first form opens the dialog the way the remote window gate's W19 does (a private sshd whose host `gate-empty`
has no boltty-server) and reads the dialog's `commands` field from the window's control record: the one string the
dialog draws and its Copy commands button copies. The second form checks a text from a file instead of a window.
ARCHIVE is the real static release archive `boltty-server-V-x86_64-linux-static.tar.zst` of the release V the
commands must name; SHA256SUMS defaults to the file of that name beside it.

The release V, fixed before the build (2026-12-08): a build whose version is a plain X.Y.Z names its own release. Any
other build names the release its programs can come from: for a development version X.Y.Z-dev.N (with or without a
`-K-gHASH` after it) the newest release tag vA.B.C in this repository that is lower than X.Y.Z; for X.Y.Z-K-gHASH (K
commits after a release) X.Y.Z itself. Commands that use the same version on every line are expected; the commands
may fetch SHA256SUMS and check the archive with it.

Expected values:
  I1 text: the record's remote-dialog `There is no boltty-server on gate-empty` has a non-empty `commands` field that
     holds the URL https://github.com/servorra/boltty/releases/download/vV/boltty-server-V-x86_64-linux-static.tar.zst
     literally; it holds no "VERSION" placeholder, no ".tar.gz", and no systemctl or loginctl step unless the
     archive ships a systemd unit (a file ending in .service)
  I2 run: the text, run by bash with `set -e` in a private home with no network (a new network namespace), exits 0;
     the stand-ins for curl and wget on PATH serve only that URL and .../vV/SHA256SUMS from the given files (any
     other address fails with curl's exit 22 or wget's 8); systemctl and loginctl are stand-ins that fail, and are
     never called unless the archive ships a unit
  I3 result: ~/.local/bin/boltty-server and ~/.local/bin/boltty-cli are the archive's own files (same sha256),
     executable, and print exactly `boltty-server V` and `boltty-cli V` for --version

Fault (BOLTTY_CONTROL_FAULT, given to the windows): install-old-commands (the dialog's old text: a .tar.gz named
after the build's version and a systemd unit step) fails I1, I2 and I3.

Prints "PASS In name" or "FAIL In name: why" per check, then "gate-install-commands: PASS" (exit 0) or
"gate-install-commands: FAIL ..." (exit 1). The window form takes the window-gate lock itself; the text form needs no
display and no lock.
"""

from __future__ import annotations

import argparse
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
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import gate_remote_window as remote

GATE = "gate-install-commands"
RELEASES = "https://github.com/servorra/boltty/releases/download"
NO_SERVER_TITLE = "There is no boltty-server on gate-empty"
PLAIN = re.compile(r"(\d+)\.(\d+)\.(\d+)")
BUILD = re.compile(r"(\d+\.\d+\.\d+)(-dev\.\d+)?(-\d+-g[0-9a-f]+)?")

# The stand-ins write one JSON line per call to $GATE_CALLS. curl and wget serve the files named in $GATE_SERVE
# (a JSON object from URL to path) and fail like the real programs for any other address.
CURL = r"""#!/usr/bin/env python3
import json, os, shutil, sys
args = sys.argv[1:]
with open(os.environ["GATE_CALLS"], "a") as log:
    log.write(json.dumps({"program": "curl", "argv": args}) + "\n")
serve = json.loads(os.environ["GATE_SERVE"])
url, output, remote_name, i = None, None, False, 0
while i < len(args):
    a = args[i]
    if a in ("-o", "--output"):
        output = args[i + 1]
        i += 2
        continue
    if a in ("-O", "--remote-name"):
        remote_name = True
    elif a.startswith("--"):
        pass
    elif a.startswith("-") and len(a) > 1:
        letters = a[1:]
        if "o" in letters:
            output = args[i + 1]
            i += 2
            if "O" in letters:
                remote_name = True
            continue
        if "O" in letters:
            remote_name = True
    else:
        url = a
    i += 1
if url not in serve:
    sys.stderr.write(f"curl: (22) The requested URL returned error: 404 ({url})\n")
    sys.exit(22)
if remote_name and output is None:
    output = url.rsplit("/", 1)[1]
if output in (None, "-"):
    with open(serve[url], "rb") as f:
        shutil.copyfileobj(f, sys.stdout.buffer)
else:
    shutil.copyfile(serve[url], output)
"""

WGET = r"""#!/usr/bin/env python3
import json, os, shutil, sys
args = sys.argv[1:]
with open(os.environ["GATE_CALLS"], "a") as log:
    log.write(json.dumps({"program": "wget", "argv": args}) + "\n")
serve = json.loads(os.environ["GATE_SERVE"])
url, output, i = None, None, 0
while i < len(args):
    a = args[i]
    if a in ("-O", "--output-document"):
        output = args[i + 1]
        i += 2
        continue
    if a.startswith("--output-document="):
        output = a.split("=", 1)[1]
    elif not a.startswith("-"):
        url = a
    i += 1
if url not in serve:
    sys.stderr.write(f"ERROR 404: Not Found ({url})\n")
    sys.exit(8)
if output is None:
    output = url.rsplit("/", 1)[1]
if output == "-":
    with open(serve[url], "rb") as f:
        shutil.copyfileobj(f, sys.stdout.buffer)
else:
    shutil.copyfile(serve[url], output)
"""

REFUSE = r"""#!/usr/bin/env python3
import json, os, sys
with open(os.environ["GATE_CALLS"], "a") as log:
    log.write(json.dumps({"program": os.path.basename(sys.argv[0]), "argv": sys.argv[1:]}) + "\n")
sys.stderr.write("not available in this gate\n")
sys.exit(1)
"""


def release_tags() -> list[tuple[int, int, int]]:
    """This repository's release tags (vX.Y.Z, no suffix), as number triples."""
    names = subprocess.run(
        ["git", "-C", str(HERE), "tag", "-l", "v*"], capture_output=True, text=True, check=True
    ).stdout.split()
    return sorted(tuple(int(n) for n in m.groups()) for name in names if (m := PLAIN.fullmatch(name[1:])))


def release_for(build: str) -> str:
    """The release a build's install commands must name (the rule in the module text)."""
    m = BUILD.fullmatch(build)
    if not m:
        raise remote.Fail(f"cannot read the build version {build!r}")
    base, dev, _after = m.groups()
    if not dev:
        return base
    number = tuple(int(n) for n in base.split("."))
    older = [tag for tag in release_tags() if tag < number]
    if not older:
        raise remote.Fail(f"no release tag lower than {base}")
    return ".".join(str(n) for n in older[-1])


def archive_version(archive: Path) -> str:
    m = re.fullmatch(r"boltty-server-(\d+\.\d+\.\d+)-x86_64-linux-static\.tar\.zst", archive.name)
    if not m:
        raise SystemExit(f"{GATE}: {archive.name} is not a static release archive's name")
    return m[1]


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


class Result:
    """Problems found per check."""

    def __init__(self) -> None:
        self.problems: dict[str, list[str]] = {"I1": [], "I2": [], "I3": []}

    def fail(self, check: str, text: str) -> None:
        self.problems[check].append(text)


def unpack(archive: Path, into: Path) -> dict[str, Path]:
    """Unpacks the archive with the system tar and returns its regular files by base name."""
    into.mkdir(parents=True)
    subprocess.run(["tar", "--zstd", "-xf", str(archive), "-C", str(into)], check=True)
    return {p.name: p for p in into.rglob("*") if p.is_file()}


def check_text(text: str, version: str, ships_unit: bool, result: Result) -> None:
    url = f"{RELEASES}/v{version}/boltty-server-{version}-x86_64-linux-static.tar.zst"
    if not text.strip():
        result.fail("I1", "no commands")
        return
    if url not in text:
        result.fail("I1", f"the text does not hold {url}")
    if "VERSION" in text:
        result.fail("I1", "the text holds the placeholder VERSION")
    if ".tar.gz" in text:
        result.fail("I1", "the text names a .tar.gz")
    if not ships_unit:
        for word in ("systemctl", "loginctl"):
            if re.search(rf"\b{word}\b", text):
                result.fail("I1", f"a {word} step, but the archive ships no unit")


def run_text(text: str, version: str, archive: Path, sums: Path, ships_unit: bool, work: Path, result: Result) -> None:
    home, stub = work / "home", work / "stub"
    home.mkdir(mode=0o700)
    stub.mkdir()
    calls = work / "calls.jsonl"
    calls.touch()
    for name, body in (("curl", CURL), ("wget", WGET), ("systemctl", REFUSE), ("loginctl", REFUSE)):
        (stub / name).write_text(body, encoding="utf-8")
        (stub / name).chmod(0o755)
    base = f"{RELEASES}/v{version}"
    serve = {f"{base}/{archive.name}": str(archive), f"{base}/SHA256SUMS": str(sums)}
    env = {
        "HOME": str(home),
        "PATH": f"{stub}:/usr/bin:/bin",
        "SHELL": "/bin/bash",
        "LANG": "C.UTF-8",
        "TERM": "dumb",
        "XDG_RUNTIME_DIR": str(work / "run"),
        "GATE_CALLS": str(calls),
        "GATE_SERVE": json.dumps(serve),
    }
    (work / "run").mkdir(mode=0o700)
    script = work / "commands.sh"
    script.write_text("set -e\n" + text + "\n", encoding="utf-8")
    try:
        done = subprocess.run(
            ["unshare", "-rn", "bash", str(script)],
            env=env,
            cwd=home,
            capture_output=True,
            text=True,
            timeout=120,
            check=False,
        )
        if done.returncode != 0:
            result.fail("I2", f"exit {done.returncode}: {(done.stdout + done.stderr).strip()[-400:]!r}")
    except subprocess.TimeoutExpired:
        result.fail("I2", "still running after 120 s")
    for line in calls.read_text(encoding="utf-8").splitlines():
        call = json.loads(line)
        if call["program"] in ("systemctl", "loginctl") and not ships_unit:
            result.fail("I2", f"called {call['program']} {' '.join(call['argv'])}")
        if call["program"] in ("curl", "wget") and not any(u in call["argv"] for u in serve):
            result.fail("I2", f"{call['program']} asked for another address: {call['argv']}")
    members = unpack(archive, work / "expected")
    for name in ("boltty-server", "boltty-cli"):
        installed = home / ".local/bin" / name
        if not installed.is_file():
            result.fail("I3", f"no ~/.local/bin/{name}")
            continue
        if not os.access(installed, os.X_OK):
            result.fail("I3", f"~/.local/bin/{name} is not executable")
            continue
        if sha256(installed) != sha256(members[name]):
            result.fail("I3", f"~/.local/bin/{name} is not the archive's file")
        got = subprocess.run(
            [str(installed), "--version"],
            env={"HOME": str(home), "PATH": "/usr/bin:/bin", "LANG": "C.UTF-8"},
            capture_output=True,
            text=True,
            timeout=20,
            check=False,
        )
        if got.returncode != 0 or got.stdout != f"{name} {version}\n":
            result.fail("I3", f"{name} --version: exit {got.returncode}, {got.stdout!r}")


def dialog_commands(args: argparse.Namespace) -> tuple[str, str]:
    """Opens the no-server dialog in a pinned window; returns the window's build version and the commands field."""
    suite = remote.Suite(argparse.Namespace(app=args.app, server=None, cli=None, fault=args.fault, keep=args.keep))
    try:
        build = subprocess.run(
            [str(suite.app), "--version"], capture_output=True, text=True, timeout=20, check=True
        ).stdout.split()[-1]
        b = suite.remote(suite.local(), "gate-empty")
        dialog = remote.wait(
            lambda: (b.screen("remote-dialog") or {}).get("title") == NO_SERVER_TITLE and b.screen("remote-dialog"), 20
        )
        if not dialog:
            raise remote.Fail(f"no dialog {NO_SERVER_TITLE!r}: {b.screen('remote-dialog')!r}")
        time.sleep(0.5)
        fields = b.screen("remote-dialog") or {}
        return build, str(fields.get("commands") or "")
    finally:
        suite.close()


def main() -> int:
    parser = argparse.ArgumentParser(description="The install commands gate.")
    parser.add_argument("--app", type=Path)
    parser.add_argument("--text", type=Path)
    parser.add_argument("--release")
    parser.add_argument("--archive", type=Path, required=True)
    parser.add_argument("--sums", type=Path)
    parser.add_argument("--fault")
    parser.add_argument("--keep", action="store_true")
    args = parser.parse_args()
    if bool(args.app) == bool(args.text) or (args.text and not args.release):
        parser.error("give --app, or --text with --release")
    archive = args.archive.resolve()
    sums = (args.sums or archive.with_name("SHA256SUMS")).resolve()
    if not archive.is_file() or not sums.is_file():
        parser.error(f"missing {archive if not archive.is_file() else sums}")
    signal.signal(signal.SIGTERM, lambda number, frame: sys.exit(143))
    result = Result()
    if args.app:
        remote.take_lock(Path(__file__).resolve(), sys.argv[1:])
        try:
            build, text = dialog_commands(args)
            version = release_for(build)
        except (remote.Fail, remote.chrome_harness.Fail) as error:
            print(f"FAIL I1 text: {error}", flush=True)
            print(f"{GATE}: FAIL I1", flush=True)
            return 1
    else:
        text, version = args.text.read_text(encoding="utf-8"), args.release
    if archive_version(archive) != version:
        print(f"{GATE}: FAIL the commands must name {version}, the archive is {archive_version(archive)}", flush=True)
        return 1
    listing = subprocess.run(["tar", "--zstd", "-tf", str(archive)], capture_output=True, text=True, check=True)
    ships_unit = any(name.endswith(".service") for name in listing.stdout.split())
    print(f"note: release {version}; commands:\n" + "\n".join(f"  | {line}" for line in text.splitlines()), flush=True)
    work = Path(tempfile.mkdtemp(prefix="ic-"))
    try:
        check_text(text, version, ships_unit, result)
        if text.strip():
            run_text(text, version, archive, sums, ships_unit, work, result)
        else:
            result.fail("I2", "nothing to run")
            result.fail("I3", "nothing installed")
    finally:
        if args.keep:
            print(f"note: kept {work}", flush=True)
        else:
            shutil.rmtree(work, ignore_errors=True)
    names = {"I1": "text", "I2": "run", "I3": "result"}
    for check, problems in result.problems.items():
        print(
            f"FAIL {check} {names[check]}: {'; '.join(problems)[:900]}" if problems else f"PASS {check} {names[check]}"
        )
    failed = [check for check, problems in result.problems.items() if problems]
    print(f"{GATE}: FAIL {' '.join(failed)}" if failed else f"{GATE}: PASS", flush=True)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
