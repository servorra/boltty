#!/usr/bin/env python3
"""Every gate that takes --only refuses a name that is no check of its own.

Usage: gate-only-names.py [--root DIR] [--gate PART] [--list]

A gate asked for a check it does not have must not run nothing and say PASS. So each gate under scripts/ that reads
--only is asked twice, for the check ZZ99, and for a list of ZZ99 and ZZ98:
  - an exit status other than 0 (2 where the gate checks the names itself),
  - the name asked for in what it prints, so nobody takes the run for one of that check,
  - no line that is PASS or ends in PASS.
--gate runs only the gates whose path holds PART; --list names the gates and runs none. --root is another tree's root;
a tree from before a gate was corrected shows this check failing.

Nothing real is started: the program under test, cargo, the display servers, the desktop's
helpers and the lock are stand-ins that end at once with status 97. HOME and the XDG folders are private. An option a
gate insists on is given the path of a stand-in.
"""

import argparse
import ast
import os
import re
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve()
SCRIPTS = HERE.parent
STAND_INS = (
    *("Xvfb", "Xwayland", "boltty", "boltty-cli", "boltty-server", "cargo", "dbus-daemon", "dbus-run-session"),
    *("flock", "gnome-keyring-daemon", "notify-send", "ssh", "sudo", "sway", "systemctl", "systemd-run", "unshare"),
    *("xdotool", "xvfb-run"),
)
# The options that name one program, and those that name a folder of programs.
PROGRAM_OPTIONS = ("--app", "--cli", "--server", "--old-server", "--probe", "--model", "--old")
FOLDER_OPTIONS = ("--bin", "--old-bin")
KIT_RUNNER = re.compile(r"\w*[Pp]arser\w*|parse_\w+|Gate|Gates|Suite")
ASKED = ("ZZ99", "ZZ99,ZZ98")
LIMIT_SECONDS = 30


def name_of(node):
    return node.id if isinstance(node, ast.Name) else node.attr


def takes_only(path):
    """Whether `path` is a gate that reads --only itself or through one of the kits (docstrings do not count)."""
    if not path.name.startswith("gate") or path == HERE or path.name == HERE.name:
        return False
    tree = ast.parse(path.read_text())
    constants = {node.value for node in ast.walk(tree) if isinstance(node, ast.Constant) and isinstance(node.value, str)}
    if "--only" in constants:
        return True
    imported = {name.name for node in ast.walk(tree) if isinstance(node, ast.Import) for name in node.names}
    imported |= {node.module for node in ast.walk(tree) if isinstance(node, ast.ImportFrom)}
    has_main = any(isinstance(node, ast.If) and "__main__" in ast.dump(node.test) for node in tree.body)
    kits = [kit for name in imported if name and name.endswith("_kit") for kit in SCRIPTS.rglob(f"{name}.py")]
    # A gate that borrows only a kit's helpers, not its command line, takes no --only.
    runs_kit = any(isinstance(node, ast.Name | ast.Attribute) and KIT_RUNNER.fullmatch(name_of(node)) for node in ast.walk(tree))
    return has_main and runs_kit and any('"--only"' in kit.read_text() for kit in kits)


def options(path, programs):
    """The options `path` takes for its programs, each with a stand-in or the folder of them."""
    text = path.read_text()
    takes = [option for option in (*PROGRAM_OPTIONS, *FOLDER_OPTIONS) if f'add_argument("{option}"' in text]
    takes += [option for option in PROGRAM_OPTIONS if f'arg("{option}"' in text and option not in takes]
    return [word for o in takes for word in (o, str(programs if o in FOLDER_OPTIONS else programs / "boltty"))]


def ask(path, names, folder):
    """What is wrong with the answer of the gate `path` when asked for `names`; an empty list when nothing is."""
    home = Path(tempfile.mkdtemp(dir=folder))
    env = {
        "PATH": f"{folder}/bin:{os.environ.get('PATH', '/usr/bin:/bin')}",
        "HOME": str(home),
        "TMPDIR": str(home),
        "LANG": "C.UTF-8",
        "BOLTTY_GATE_LOCK_HELD": "1",
        "BOLTTY_GATE_LOCK": str(home / "lock"),
        "CARGO_TARGET_DIR": str(home / "target"),
        **{f"XDG_{kind}_HOME": str(home / kind.lower()) for kind in ("CONFIG", "STATE", "DATA", "CACHE")},
        "XDG_RUNTIME_DIR": str(home),
    }
    argv = [sys.executable, "-B", str(path), *options(path, Path(folder) / "bin"), "--only", names]
    try:
        done = subprocess.run(
            argv,
            env=env,
            cwd=home,
            capture_output=True,
            text=True,
            timeout=LIMIT_SECONDS,
            stdin=subprocess.DEVNULL,
            check=False,
        )
    except subprocess.TimeoutExpired:
        return [f"--only {names}: still running after {LIMIT_SECONDS} s"]
    said = done.stdout + done.stderr
    wrong = []
    if done.returncode == 0:
        wrong.append("exit 0")
    if "ZZ99" not in said:
        wrong.append("the name is not in the output")
    if any(re.search(r"\bPASS$", line.strip()) for line in said.splitlines()):
        wrong.append("it says PASS")
    last = (said.strip().splitlines() or ["(nothing)"])[-1][:160]
    return [f"--only {names}: {', '.join(wrong)}; last line: {last}"] if wrong else []


def main():
    parser = argparse.ArgumentParser(description="--only refuses a name that is no check")
    parser.add_argument("--root", type=Path, default=HERE.parent.parent)
    parser.add_argument("--gate", default="")
    parser.add_argument("--list", action="store_true")
    args = parser.parse_args()
    root = args.root.resolve()
    gates = [p for p in sorted((root / "scripts").rglob("*.py")) if takes_only(p) and args.gate in str(p)]
    if args.list:
        print("\n".join(str(p.relative_to(root)) for p in gates))
        return 0
    if not gates:
        print("FAIL: no gate found")
        return 2
    failed = 0
    with tempfile.TemporaryDirectory(prefix="only-") as folder:
        (Path(folder) / "bin").mkdir()
        for name in STAND_INS:
            stand_in = Path(folder) / "bin" / name
            stand_in.write_text("#!/bin/sh\nexit 97\n")
            stand_in.chmod(0o755)
        with ThreadPoolExecutor(2) as pool:
            answers = pool.map(lambda p: [w for names in ASKED for w in ask(p, names, folder)], gates)
            for path, wrong in zip(gates, answers, strict=True):
                failed += bool(wrong)
                print(f"{'FAIL' if wrong else 'PASS'} {path.relative_to(root)}{': ' if wrong else ''}{' | '.join(wrong)}")
    print(f"{'FAIL' if failed else 'PASS'}: {len(gates) - failed} of {len(gates)} gates refuse a name that is no check")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
