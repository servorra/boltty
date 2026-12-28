#!/usr/bin/env python3
"""Gate for scripts/gate-final.sh: its list of steps, its dry run, and how its "prove" steps run planted faults.

Usage: gate_final_steps.py [--tree DIR] [--only FS1,FS2,...] [--fault NAME] [--keep]

--tree is the checkout whose scripts/gate-final.sh is checked (default: this one). Nothing is built and no gate runs: the
dry run only lists, and the prove checks run small scratch gates of their own, under a gate lock of their own.

Expected results, worked out before gate-final.sh was changed:
  FS1 dry-run   `gate-final.sh --dry-run RUN_DIR` (RUN_DIR not yet there) exits 0 within 60 s and prints, for every
                entry of STEPS in the file's order, a line `step NAME (KIND, estimate EST min)`; it makes no RUN_DIR
                and no file in the checkout; every step of the 2.1 list (EXPECTED below) has its kind and exactly its
                command (RUN_DIR spelled out) on its `good:` or `run:` line. The script file named by each step's
                command is in the checkout, and every `--option` in the command is one the script's source names.
  FS2 faults    in that listing, one `fault F:` line per planted fault of each gate with a map, carrying `--fault F`
                and, when the gate takes --only and F has checks, `--only` with those checks sorted and joined by
                commas; the samples in SAMPLES are exactly as written there, and gate_remote_window.py has 27
                fault lines. No fault line is repeated.
  FS3 only      the "prove" function, run on a scratch gate that takes --only: the good run has neither --fault nor
                --only; each planted fault is run with `--fault F --only CHECKS` (none for a fault with no checks);
                a gate without --only gets `--fault F` alone; a fault that does not fail every named check is
                reported "not caught" and prove returns non-zero; "FAIL C1: why" counts as "FAIL C1 name: why" does; a
                gate that takes --only through instance_kit's make_arg_parser gets it too; all caught gives "3 of 3 planted faults caught" and 0.
  FS4 lock      a scratch gate that, like the window gates, waits for the gate lock unless BOLTTY_GATE_LOCK_HELD=1
                says its caller holds it, passes under prove, good run and fault run, within 30 s.
  FS5 env       the dry run with BOLTTY_FINAL_OLD_SERVER, BOLTTY_FINAL_OLD_WINDOW, BOLTTY_FINAL_PACKAGES (two files)
                and BOLTTY_FINAL_SYSTEMD=1 set: the handover, one-boltty and sessions-p1 lines hold exactly the
                extra arguments written in ENV_LINES.
  FS6 no-empty  in that listing, every "prove" step has at least one fault line, and the dry run writes nothing to
                standard error (a fault map that cannot be read says so there).

Planted faults (the gate changes its scratch copy of gate-final.sh):
  only-dropped      the copy never adds --only to a fault run (FS2, FS3).
  lock-not-held     the copy runs gates under the lock without BOLTTY_GATE_LOCK_HELD=1 (FS4).
  dry-run-prepares  the copy pins and makes the run folder in a dry run (FS1).
  restore-dropped   the copy has no `restore` step (FS1).
  fault-doubled     the copy lists each fault of a gate's map twice (FS2).
  maps-unread       the copy reads no gate's map (FS6).
  shared-only-lost  the copy looks for --only in the gate's own source alone (FS3).
  colon-not-read    the copy wants a blank after a failed check's number (FS3).

Prints "PASS FSn name" or "FAIL FSn name: why" per check, then PASS (exit 0) or FAIL (exit 1).
"""

from __future__ import annotations

import argparse
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
CHECKS = ("FS1", "FS2", "FS3", "FS4", "FS5", "FS6")
NAMES = {"FS1": "dry-run", "FS2": "faults", "FS3": "only", "FS4": "lock", "FS5": "env", "FS6": "no-empty"}
# fault -> the checks it must fail (gate-final.sh reads this map).
FAULTS = {
    "only-dropped": ("FS2", "FS3"),
    "lock-not-held": ("FS4",),
    "dry-run-prepares": ("FS1",),
    "restore-dropped": ("FS1",),
    "fault-doubled": ("FS2",),
    "maps-unread": ("FS6",),
    "shared-only-lost": ("FS3",),
    "colon-not-read": ("FS3",),
}
STEP_LINE = re.compile(r"^step (\S+) \((\w+), estimate (\S+) min\)$")
# The 2.1 steps: name -> (kind, the command of its `good:` or `run:` line; {R} is the run folder).
APP = "--app {R}/bin/boltty"
SERVER = "--server {R}/bin/boltty-server"
CLI = "--cli {R}/bin/boltty-cli"
EXPECTED = {
    "one-boltty": ("prove", "scripts/one-boltty/gate_one_boltty.py --bin {R}/bin"),
    "sessions-p1": ("prove", f"scripts/sessions/gate_sessions_p1.py {APP} {SERVER} --manual-ok"),
    "sessions-p2a": ("prove", f"scripts/sessions/gate_sessions_p2a.py {APP} {SERVER} {CLI} --manual-ok"),
    "sessions-p2b": ("prove", f"scripts/sessions/gate_sessions_p2b.py {APP} {SERVER} {CLI}"),
    "handover": ("prove", f"scripts/sessions/gate_handover.py {APP} {SERVER} {CLI} --manual-ok --limits"),
    "restore": ("prove", f"scripts/sessions/gate_restore.py {SERVER} {CLI} {APP} --handover"),
    "ssh-transport": ("prove", f"scripts/remote/gate_ssh_transport.py {SERVER} {CLI} --static {{R}}/static"),
    "remote-window": ("prove", f"scripts/remote/gate_remote_window.py {APP} {SERVER} {CLI}"),
    "server-term": ("suite", f"scripts/terminal-pane/gate_server_term.py {APP} {SERVER}"),
    "side-drag": ("prove", f"scripts/side-tabs/gate_side_drag.py {APP}"),
    "accounts-page": ("prove", f"scripts/accounts/gate_accounts_page.py {APP}"),
    "accounts-keys": ("prove", f"scripts/accounts/gate_accounts_keys.py {APP}"),
    "accounts-signin": ("prove", f"scripts/accounts/gate_accounts_signin.py {APP}"),
    "final-steps": ("prove", "scripts/one-boltty/gate_final_steps.py"),
}
# Fault lines written out: (step, fault, what follows the step's good command).
SAMPLES = (
    ("help", "help-skipped", "--fault help-skipped --only HP1"),
    ("build-isolation", "clean-dropped", "--fault clean-dropped"),
    ("remote-window", "connect-shortcut", "--fault connect-shortcut --only W1"),
    ("remote-window", "connect-cli-line-only", "--fault connect-cli-line-only --only W20"),
    ("ai-features", "ai-features-old-label", "--fault ai-features-old-label"),
)
REMOTE_WINDOW_FAULTS = 27
ENV_LINES = {
    "handover": " --old-server /old/server --systemd",
    "one-boltty": " --old-server /old/server --package /pkg/a --package /pkg/b --systemd",
    "sessions-p1": " --old-window /old/window",
}


def final_names(text: str) -> list[str]:
    return re.findall(r'^\s+"([a-z0-9][a-z0-9-]*)\|(?:suite|locked|prove)\|', text, re.MULTILINE)


class Rig:
    """The scratch folder, the copy of gate-final.sh under test and the gate lock of its own."""

    def __init__(self, tree: Path, fault: str | None) -> None:
        self.tree = tree
        self.fault = fault
        self.root = Path(tempfile.mkdtemp(prefix="boltty-final-steps-"))
        self.lock = self.root / "gate.lock"
        self.run_dir = self.root / "run"
        self.copy = self.make_copy()
        self.listing: dict | None = None

    def make_copy(self) -> Path:
        """A folder whose scripts/ holds links to the checkout's and its own gate-final.sh, with the fault planted."""
        folder = self.root / "repo"
        scripts = folder / "scripts"
        scripts.mkdir(parents=True)
        for entry in (self.tree / "scripts").iterdir():
            if entry.name != "gate-final.sh":
                (scripts / entry.name).symlink_to(entry)
        text = (self.tree / "scripts/gate-final.sh").read_text(encoding="utf-8")
        text = self.plant(text)
        script = scripts / "gate-final.sh"
        script.write_text(text, encoding="utf-8")
        script.chmod(0o755)
        subprocess.run(["git", "init", "-q", str(folder)], check=True)
        return script

    def plant(self, text: str) -> str:
        def replace(old: str, new: str) -> str:
            if text.count(old) != 1:
                raise SystemExit(f"fault {self.fault}: {old!r} is not in gate-final.sh exactly once")
            return text.replace(old, new)

        if self.fault == "only-dropped":
            return replace('echo -n " --only $only"', ":")
        if self.fault == "lock-not-held":
            if "BOLTTY_GATE_LOCK_HELD=1 flock" not in text:
                raise SystemExit("fault lock-not-held: no BOLTTY_GATE_LOCK_HELD=1 flock in gate-final.sh")
            return text.replace("BOLTTY_GATE_LOCK_HELD=1 flock", "flock")
        if self.fault == "dry-run-prepares":
            return replace("    list_steps\n    exit 0", "    prepare\n    list_steps\n    exit 0")
        if self.fault == "restore-dropped":
            lines = [line for line in text.splitlines(keepends=True) if not line.lstrip().startswith('"restore|')]
            if len(lines) != len(text.splitlines(keepends=True)) - 1:
                raise SystemExit("fault restore-dropped: no single restore step line")
            return "".join(lines)
        if self.fault == "fault-doubled":
            return replace(
                "        faults_of \"$gate\"\n    } | awk '!seen[$1]++'",
                '        faults_of "$gate"\n        faults_of "$gate"\n    }',
            )
        if self.fault == "maps-unread":
            return replace("        faults_of \"$gate\"\n    } | awk", "    } | awk")
        if self.fault == "shared-only-lost":
            return replace("|make_arg_parser\\(", "")
        if self.fault == "colon-not-read":
            return replace('"^FAIL ${check}[ :]"', '"^FAIL $check "')
        return text

    def environment(self, extra: dict[str, str] | None = None) -> dict[str, str]:
        env = {
            "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
            "HOME": str(self.root),
            "TMPDIR": str(self.root),
            "BOLTTY_GATE_LOCK": str(self.lock),
        }
        env.update(extra or {})
        return env

    def dry_run(self, extra: dict[str, str] | None = None) -> tuple[int, str, str]:
        try:
            done = subprocess.run(
                ["bash", str(self.copy), "--dry-run", str(self.run_dir)],
                cwd=self.copy.parent.parent,
                env=self.environment(extra),
                stdin=subprocess.DEVNULL,
                capture_output=True,
                text=True,
                timeout=60,
                check=False,
            )
        except subprocess.TimeoutExpired:
            return 124, "", "no end within 60 s"
        return done.returncode, done.stdout, done.stderr

    def close(self) -> None:
        shutil.rmtree(self.root, ignore_errors=True)


def parse(listing: str) -> dict[str, dict]:
    """step name -> {"kind", "estimate", "line": the good or run command, "faults": {fault: what follows}}."""
    steps: dict[str, dict] = {}
    current: dict | None = None
    for line in listing.splitlines():
        match = STEP_LINE.match(line)
        if match:
            current = {"kind": match.group(2), "estimate": match.group(3), "line": None, "faults": {}, "repeats": []}
            steps[match.group(1)] = current
        elif current is not None and line.startswith("  good: "):
            current["line"] = line[len("  good: ") :]
        elif current is not None and line.startswith("  run: "):
            current["line"] = line[len("  run: ") :]
        elif current is not None and line.startswith("  fault "):
            fault, _, command = line[len("  fault ") :].partition(": ")
            if fault in current["faults"]:
                current["repeats"].append(fault)
            current["faults"][fault] = command
    return steps


def fs1(rig: Rig) -> list[str]:
    wrong: list[str] = []
    code, said, err = rig.dry_run()
    if code != 0:
        return [f"--dry-run exit {code}: {(err or said).strip()[-200:]}"]
    if rig.run_dir.exists():
        wrong.append("the dry run made the run folder")
    steps = parse(said)
    text = (rig.copy).read_text(encoding="utf-8")
    names = final_names(text)
    if list(steps) != names:
        wrong.append(f"steps listed {list(steps)} but STEPS holds {names}")
    run = str(rig.run_dir)
    for name, (kind, command) in EXPECTED.items():
        step = steps.get(name)
        if step is None:
            wrong.append(f"{name}: not in the listing")
            continue
        want = command.replace("{R}", run)
        if step["kind"] != kind or step["line"] != want:
            wrong.append(f"{name}: listed as {step['kind']} {step['line']!r}, want {kind} {want!r}")
    for name, step in steps.items():
        if not step["line"]:
            continue
        words = step["line"].split()
        script = next((w for w in words if w.startswith("scripts/")), None)
        if script is None:
            continue
        path = rig.tree / script
        if not path.is_file():
            wrong.append(f"{name}: {script} is not in the checkout")
            continue
        if path.suffix == ".py":
            source = path.read_text(encoding="utf-8")
            wrong += [
                f"{name}: {script} does not name {word}"
                for word in words
                if re.fullmatch(r"--[a-z][a-z-]*", word) and word not in source
            ]
    rig.listing = steps
    return wrong


def fs2(rig: Rig) -> list[str]:
    wrong: list[str] = []
    if rig.listing is None:
        code, said, err = rig.dry_run()
        if code != 0:
            return [f"--dry-run exit {code}: {(err or said).strip()[-200:]}"]
        rig.listing = parse(said)
    steps = rig.listing
    for name, step in steps.items():
        if step["repeats"]:
            wrong.append(f"{name}: fault lines repeated for {step['repeats']}")
    for name, fault, tail in SAMPLES:
        step = steps.get(name)
        if step is None or fault not in step["faults"]:
            wrong.append(f"{name}: no fault line for {fault}")
            continue
        want = f"{step['line']} {tail}"
        if step["faults"][fault] != want:
            wrong.append(f"{name} {fault}: {step['faults'][fault]!r}, want {want!r}")
    remote = steps.get("remote-window")
    if remote is not None and len(remote["faults"]) != REMOTE_WINDOW_FAULTS:
        wrong.append(f"remote-window: {len(remote['faults'])} fault lines, want {REMOTE_WINDOW_FAULTS}")
    return wrong


FAKE_ONLY = """#!/usr/bin/env python3
import os, subprocess, sys

FAULTS = {"f1": ("C2", "C1"), "f2": ["C3"], "f3": ()}
args = sys.argv[1:]
with open(os.environ["FAKE_RECORD"], "a") as record:
    record.write(" ".join(["good" if "--fault" not in args else "run"] + args) + "\\n")
if os.environ.get("BOLTTY_GATE_LOCK_HELD") != "1" and os.environ.get("FAKE_TAKES_LOCK") == "1":
    waited = subprocess.run(["flock", "-w", "3", os.environ["BOLTTY_GATE_LOCK"], "true"])
    if waited.returncode:
        print("FAIL L1 lock: waited for the lock its caller holds")
        sys.exit(3)
only = args[args.index("--only") + 1].split(",") if "--only" in args else None  # "--only"
if "--fault" in args:
    fault = args[args.index("--fault") + 1]
    checks = [c for c in FAULTS[fault] if only is None or c in only] or ["X0"]
    if os.environ.get("FAKE_MISS") == fault:
        checks = []
    for check in checks:
        print(f"FAIL {check} planted: {fault}")
    print("FAIL" if checks else "PASS")
    sys.exit(1 if checks else 0)
print("PASS C1")
print("PASS")
"""
FAKE_PLAIN = (
    FAKE_ONLY.replace('  # "--only"', "")
    .replace('"--only"', '"--on" + "ly"')
    .replace('{"f1": ("C2", "C1"), "f2": ["C3"], "f3": ()}', '{"g1": ("C1",)}')
)


# The same gate as one that has --only from the instance gates' parser and writes "FAIL C1: why".
FAKE_SHARED = (
    FAKE_PLAIN.replace("import os, subprocess, sys\n", "import os, subprocess, sys  # make_arg_parser(\n")
    .replace("FAIL {check} planted: {fault}", "FAIL {check}: {fault}")
    .replace('"g1"', '"s1"')
)


def prove(rig: Rig, gate: Path, extra_env: dict[str, str]) -> tuple[int, str, str]:
    """Runs gate-final.sh's prove on `gate`: (its exit status, the gate's record of its arguments, the log)."""
    record = rig.root / "record.txt"
    log = rig.root / "prove.log"
    record.unlink(missing_ok=True)
    log.unlink(missing_ok=True)
    script = 'set -u; source "$1" --dry-run "$2" || exit 90; set +e; prove "$3" "$4"; echo "status $?" > "$5"'
    env = rig.environment({"FAKE_RECORD": str(record), **extra_env})
    status_file = rig.root / "status.txt"
    try:
        subprocess.run(
            ["bash", "-c", script, "_", str(rig.copy), str(rig.run_dir), str(log), str(gate), str(status_file)],
            cwd=rig.copy.parent.parent,
            env=env,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            timeout=30,
            check=False,
        )
    except subprocess.TimeoutExpired:
        return 124, "", "no end within 30 s (a gate waiting for its caller's lock?)"
    status = int(status_file.read_text().split()[1]) if status_file.exists() else 91
    return (
        status,
        record.read_text() if record.exists() else "",
        log.read_text() if log.exists() else "",
    )


def fs3(rig: Rig) -> list[str]:
    wrong: list[str] = []
    gate = rig.root / "fake_only.py"
    gate.write_text(FAKE_ONLY, encoding="utf-8")
    status, record, log = prove(rig, gate, {})
    want = ["good", "run --fault f1 --only C1,C2", "run --fault f2 --only C3", "run --fault f3"]
    got = record.strip().splitlines()
    # prove reads the faults sorted by name after FAULT_CHECKS, so f1, f2, f3.
    if got != want:
        wrong.append(f"a gate with --only was run as {got}, want {want}")
    if status != 0 or "3 of 3 planted faults caught" not in log:
        wrong.append(f"all caught: status {status}, log ends {log.strip().splitlines()[-1:]}")
    status, record, log = prove(rig, gate, {"FAKE_MISS": "f2"})
    if status == 0 or "planted fault f2 not caught" not in log or "2 of 3 planted faults caught" not in log:
        wrong.append(f"f2 missed: status {status}, log {log.strip().splitlines()[-2:]}")
    plain = rig.root / "fake_plain.py"
    plain.write_text(FAKE_PLAIN, encoding="utf-8")
    status, record, log = prove(rig, plain, {})
    got = record.strip().splitlines()
    if got != ["good", "run --fault g1"] or status != 0:
        wrong.append(f"a gate without --only was run as {got} (status {status}), want ['good', 'run --fault g1']")
    shared = rig.root / "fake_shared.py"
    shared.write_text(FAKE_SHARED, encoding="utf-8")
    status, record, log = prove(rig, shared, {})
    got = record.strip().splitlines()
    if got != ["good", "run --fault s1 --only C1"] or status != 0:
        wrong.append(f"a gate with the shared --only was run as {got} (status {status}), log {log.strip()[-200:]!r}")
    return wrong


def fs4(rig: Rig) -> list[str]:
    gate = rig.root / "fake_lock.py"
    gate.write_text(FAKE_ONLY, encoding="utf-8")
    status, _record, log = prove(rig, gate, {"FAKE_TAKES_LOCK": "1"})
    if status != 0:
        return [f"prove on a gate that takes the lock itself: status {status}, log {log.strip().splitlines()[-3:]}"]
    return []


def fs5(rig: Rig) -> list[str]:
    extra = {
        "BOLTTY_FINAL_OLD_SERVER": "/old/server",
        "BOLTTY_FINAL_OLD_WINDOW": "/old/window",
        "BOLTTY_FINAL_PACKAGES": "/pkg/a /pkg/b",
        "BOLTTY_FINAL_SYSTEMD": "1",
    }
    code, said, err = rig.dry_run(extra)
    if code != 0:
        return [f"--dry-run exit {code}: {(err or said).strip()[-200:]}"]
    steps = parse(said)
    wrong = []
    for name, tail in ENV_LINES.items():
        want = EXPECTED[name][1].replace("{R}", str(rig.run_dir)) + tail
        got = steps.get(name, {}).get("line")
        if got != want:
            wrong.append(f"{name}: {got!r}, want {want!r}")
    return wrong


def fs6(rig: Rig) -> list[str]:
    code, said, err = rig.dry_run()
    if code != 0:
        return [f"--dry-run exit {code}: {(err or said).strip()[-200:]}"]
    wrong = [f"{name}: no planted fault" for name, step in parse(said).items() if step["kind"] == "prove" and not step["faults"]]
    if err.strip():
        wrong.append(f"standard error: {err.strip()[-300:]}")
    return wrong


BODIES = {"FS1": fs1, "FS2": fs2, "FS3": fs3, "FS4": fs4, "FS5": fs5, "FS6": fs6}


def main() -> int:
    parser = argparse.ArgumentParser(description="scripts/gate-final.sh: steps, dry run, prove.")
    parser.add_argument("--tree", type=Path, default=REPO)
    parser.add_argument("--only", default="")
    parser.add_argument("--fault", choices=sorted(FAULTS))
    parser.add_argument("--keep", action="store_true")
    args = parser.parse_args()
    only = [c for c in args.only.split(",") if c]
    if set(only) - set(CHECKS):
        parser.error(f"unknown checks {sorted(set(only) - set(CHECKS))}")
    chosen = only or (list(FAULTS[args.fault]) if args.fault else list(CHECKS))
    rig = Rig(args.tree.resolve(), args.fault)
    failed = False
    try:
        for check in CHECKS:
            if check not in chosen:
                continue
            wrong = BODIES[check](rig)
            if wrong:
                failed = True
                print(f"FAIL {check} {NAMES[check]}: {len(wrong)} wrong; first: {wrong[0]}", flush=True)
                for line in wrong[1:6]:
                    print(f"  {line}", flush=True)
            else:
                print(f"PASS {check} {NAMES[check]}", flush=True)
    finally:
        if args.keep:
            print(f"kept {rig.root}")
        else:
            rig.close()
    print("FAIL" if failed else "PASS")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
