#!/usr/bin/env python3
"""Gates D1 to D6: the Document on ropey (editor-plan.md, sections 3 and 12).

Usage: gate_document.py [--only D1|D2|...] [--fault NAME] [--faults]

Prints "PASS Dn name" or "FAIL Dn name: why" per check, then PASS (exit 0) or FAIL (exit 1).

  D1 today      editor-core-gate prints "PASS: M7 editor core" and boltty-panel-gate prints its PASS line (gate-m7-panel.sh's
                seven items, item 1's saved bytes alpha\\r\\nBETA\\nlast\\n), both unchanged.
  D2 speed      crates/boltty-edit/tests/document_gate.rs d2_speed (its expected values are in that file). Run only
                while the load average is under 8; at 8 or more the gate waits up to 10 minutes and then fails D2 as
                not run.
  D3 memory     document_gate.rs d3_memory.
  D4 points     document_gate.rs d4_points.
  D5 conflict   document_gate.rs d5_conflict_without_copy.
  D6 binary     crates/boltty-edit/tests/document_open_with.rs d6_binary_and_utf8. Until Document::open_with, Open,
                NonUtf8, Error::Binary and Error::ReadOnly exist, the file does not compile and D6 fails with the
                compiler's first error.
Each test runs in a process of its own (`--exact`), built with `cargo test --release -j 8` into the repository's
target/ under the build lock (BOLTTY_BUILD_LOCK, else <tmp>/boltty-build.lock). The corpora come from make_corpora.py.

Planted faults (--fault NAME; each must fail the check named and no other):
  editor-save      (today's, boltty-panel-gate's BOLTTY_GATE_FAULT)           -> D1
  doc-reflatten    each edit copies the rope into a String and back           -> D2
  disk-keeps-copy  Disk keeps the file's bytes, as today                      -> D3
  point-counts-cr  a CR counts as a line end                                  -> D4
  hash-ignored     the disk check compares only the stamp                     -> D5
  binary-opened    binary.bin opens                                           -> D6
The Document's faults are read from BOLTTY_EDIT_FAULT by a boltty-edit built with its feature `faults`; the gate
passes both only with --fault. --faults runs the gate once per fault and passes when each fault fails exactly its
check.
"""

import os
import re
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))
import make_corpora

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


FAULT = arg("--fault")
ONLY = arg("--only")
FAULTS = {
    "editor-save": "D1",
    "doc-reflatten": "D2",
    "disk-keeps-copy": "D3",
    "point-counts-cr": "D4",
    "hash-ignored": "D5",
    "binary-opened": "D6",
}
NAMES = {
    "D1": "today",
    "D2": "speed",
    "D3": "memory",
    "D4": "points",
    "D5": "conflict",
    "D6": "binary",
}
TESTS = {
    "D2": ("document_gate", "d2_speed"),
    "D3": ("document_gate", "d3_memory"),
    "D4": ("document_gate", "d4_points"),
    "D5": ("document_gate", "d5_conflict_without_copy"),
    "D6": ("document_open_with", "d6_binary_and_utf8"),
}
TARGET = Path(os.environ.get("CARGO_TARGET_DIR") or REPO / "target")
TMP = os.environ.get("BOLTTY_GATE_TMP") or os.environ.get("TMPDIR") or "/tmp"
LOCK = os.environ.get("BOLTTY_BUILD_LOCK") or f"{TMP}/boltty-build.lock"
LOAD_LIMIT, LOAD_WAIT = 8.0, 600
results = {}


def check(number, condition, why=""):
    results[number] = bool(condition)
    name = NAMES[number]
    print(
        f"PASS {number} {name}" if condition else f"FAIL {number} {name}: {why}",
        flush=True,
    )


def env():
    values = {**os.environ, "CARGO_TARGET_DIR": str(TARGET)}
    values.pop("BOLTTY_EDIT_FAULT", None)
    values.pop("BOLTTY_GATE_FAULT", None)
    return values


def cargo(*args, extra_env=None):
    """cargo under the build lock, with at most 8 jobs."""
    return subprocess.run(
        ["flock", LOCK, "cargo", *args, "-j", "8"],
        cwd=REPO,
        env={**env(), **(extra_env or {})},
        capture_output=True,
        text=True,
        check=False,
    )


def first_error(output):
    for line in output.splitlines():
        if line.startswith("error"):
            return line.strip()
    return output.strip().splitlines()[-1] if output.strip() else "no output"


def d1():
    built = cargo(
        "build", "--release", "-p", "boltty-edit", "--bin", "editor-core-gate"
    )
    if built.returncode:
        check(
            "D1", False, f"editor-core-gate does not build: {first_error(built.stderr)}"
        )
        return
    core = subprocess.run(
        [str(TARGET / "release/editor-core-gate")],
        env=env(),
        capture_output=True,
        text=True,
        check=False,
    )
    built = cargo("build", "--release", "-p", "boltty", "--bin", "boltty-panel-gate")
    if built.returncode:
        check(
            "D1",
            False,
            f"boltty-panel-gate does not build: {first_error(built.stderr)}",
        )
        return
    # The Vulkan driver is gate-render-env.sh's choice (BOLTTY_LAVAPIPE_ICD, else the default drivers), as for
    # gate-m7-panel.sh; its "render:" line goes to the panel gate's stderr, shown when D1 fails.
    panel_env = env()
    if FAULT == "editor-save":
        panel_env["BOLTTY_GATE_FAULT"] = "editor-save"
    panel = subprocess.run(
        [
            "sh",
            "-c",
            '. "$1/scripts/gate-render-env.sh" && exec "$2"',
            "sh",
            str(REPO),
            str(TARGET / "release/boltty-panel-gate"),
        ],
        env=panel_env,
        capture_output=True,
        text=True,
        check=False,
    )
    check(
        "D1",
        core.returncode == 0
        and "PASS: M7 editor core" in core.stdout
        and panel.returncode == 0
        and panel.stdout.startswith("PASS: M7 panel"),
        f"editor-core-gate exit {core.returncode} {(core.stdout + core.stderr).strip()[-200:]!r}; "
        f"boltty-panel-gate exit {panel.returncode} {(panel.stdout + panel.stderr).strip()[-200:]!r}",
    )


def load():
    return float(Path("/proc/loadavg").read_text().split()[0])


def run_test(number, corpora):
    target, test = TESTS[number]
    if number == "D2":
        waited = time.monotonic()
        while load() >= LOAD_LIMIT and time.monotonic() - waited < LOAD_WAIT:
            time.sleep(15)
        if load() >= LOAD_LIMIT:
            check(
                "D2",
                False,
                f"not run: load average {load():.1f} stayed at {LOAD_LIMIT:g} or more for 10 minutes",
            )
            return
    features, extra = [], {"BOLTTY_EDITOR_CORPORA": str(corpora)}
    if FAULT and FAULT != "editor-save":
        features = ["--features", "faults"]
        extra["BOLTTY_EDIT_FAULT"] = FAULT
    built = cargo(
        "test",
        "--release",
        "-p",
        "boltty-edit",
        "--test",
        target,
        *features,
        "--no-run",
        extra_env=extra,
    )
    if built.returncode:
        check(number, False, f"{target}.rs does not build: {first_error(built.stderr)}")
        return
    ran = subprocess.run(
        [
            "cargo",
            "test",
            "--release",
            "-q",
            "-p",
            "boltty-edit",
            "--test",
            target,
            *features,
            "-j",
            "8",
            "--",
            "--exact",
            test,
            "--nocapture",
        ],
        cwd=REPO,
        env={**env(), **extra},
        capture_output=True,
        text=True,
        check=False,
    )
    output = ran.stdout + ran.stderr
    measured = [line for line in output.splitlines() if re.match(r"D\d ", line)]
    panic = re.search(r"panicked at [^\n]*\n(.*)", output)
    why = (panic.group(1).strip() if panic else first_error(output))[:400]
    passed = (
        ran.returncode == 0
        and re.search(r"test result: ok\. 1 passed", output) is not None
    )
    if measured:
        print("  " + " | ".join(measured), flush=True)
    check(number, passed, why)


def run_all():
    if FAULT and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    try:
        corpora = make_corpora.corpora()
    except (make_corpora.CorporaError, OSError, subprocess.CalledProcessError) as error:
        print(f"FAIL: corpora: {error}")
        return 1
    for number in NAMES:
        if ONLY and ONLY != number:
            continue
        if number == "D1":
            d1()
        else:
            run_test(number, corpora)
    wanted = [n for n in NAMES if not ONLY or n == ONLY]
    passed = all(results.get(n) for n in wanted)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


def run_faults():
    caught = True
    for fault, number in FAULTS.items():
        proc = subprocess.run(
            [sys.executable, str(Path(__file__).resolve()), "--fault", fault],
            capture_output=True,
            text=True,
            check=False,
        )
        failed = sorted(
            line.split()[1]
            for line in proc.stdout.splitlines()
            if line.startswith("FAIL D")
        )
        ok = failed == [number]
        caught &= ok
        print(
            f"{'caught' if ok else 'FAIL'}: fault {fault} failed {failed or 'nothing'}, expected [{number}]",
            flush=True,
        )
    print("PASS" if caught else "FAIL")
    return 0 if caught else 1


if __name__ == "__main__":
    sys.exit(run_faults() if "--faults" in ARGS else run_all())
