#!/usr/bin/env python3
"""Gates S1 to S9: syntax for the editor (editor-plan.md, sections 4 and 12).

Usage: gate_syntax.py [--only S1|S2|...] [--fault NAME] [--faults]

Prints "PASS Sn name" or "FAIL Sn name: why" per check, then PASS (exit 0) or FAIL (exit 1).

  S1 today's    scripts/gate-q3-syntax.sh prints "PASS: Q3 syntax", unchanged (a window gate: it runs under the
                window-gate lock (BOLTTY_GATE_LOCK, else <tmp>/boltty-gate.lock), which this gate takes unless
                BOLTTY_GATE_LOCK_HELD=1 says that the caller holds it already).
  S2 grammars   crates/boltty-syntax/tests/syntax_gate.rs: every one of the 25 samples in scripts/editor/samples/
                parses with no error node and gets the tokens samples/tokens.txt lists.
  S3 thread     crates/boltty-syntax/tests/syntax_parse_gate.rs s3_off_the_window_thread.
  S4 limits     syntax_parse_gate.rs s4_limits.
  S5 cancel     syntax_parse_gate.rs s5_cancel.
  S6 folds      syntax_parse_gate.rs s6_folds.
  S7 indent     crates/boltty-editor/tests/syntax_editing_gate.rs s7_indent.
  S8 outline    syntax_parse_gate.rs s8_outline.
  S9 grow       syntax_editing_gate.rs s9_structural_selection.
Each test file's module comment fixes its expected values and the calls it needs. Each test runs in a process of its
own (`--exact`), built with `cargo test --release -j 4` into the repository's target/ under the build lock. A test
file that does not build fails its checks with cargo's first error, and the other files still run. S3 and S5 measure
time and run only while the load average is under 8; at 8 or more the gate waits up to 10 minutes and then fails them
as not run. The corpora come from make_corpora.py.

Planted faults (--fault NAME; each must fail the check named and no other). boltty-syntax reads BOLTTY_SYNTAX_FAULT
and boltty-editor BOLTTY_EDITOR_FAULT, each when built with its feature `faults`; the gate passes them only with
--fault. --faults runs the gate once per fault.
  q3-edit                 (today's) gate-q3-syntax.py --fault edit                     -> S1
  grammar-missing-kotlin  Kotlin falls back to plain                                   -> S2
  parse-on-window         the reparse runs inside update()                             -> S3
  limit-off               no size limit: the 9 MiB file is coloured                     -> S4
  no-cancel               a newer update does not cancel a running parse               -> S5
  fold-off-by-one         every fold range ends a line late                            -> S6
  indent-none             Enter adds no indent                                         -> S7
  outline-drops-impl      the outline leaves out functions in an impl                  -> S8
  grow-skips              each grow step goes two nodes up                             -> S9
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
# number: (name, crate, test file, test, fault)
CHECKS = {
    "S1": ("today", None, None, None, "q3-edit"),
    "S2": (
        "grammars",
        "boltty-syntax",
        "syntax_gate",
        "s2_every_grammar",
        "grammar-missing-kotlin",
    ),
    "S3": (
        "thread",
        "boltty-syntax",
        "syntax_parse_gate",
        "s3_off_the_window_thread",
        "parse-on-window",
    ),
    "S4": ("limits", "boltty-syntax", "syntax_parse_gate", "s4_limits", "limit-off"),
    "S5": ("cancel", "boltty-syntax", "syntax_parse_gate", "s5_cancel", "no-cancel"),
    "S6": (
        "folds",
        "boltty-syntax",
        "syntax_parse_gate",
        "s6_folds",
        "fold-off-by-one",
    ),
    "S7": (
        "indent",
        "boltty-editor",
        "syntax_editing_gate",
        "s7_indent",
        "indent-none",
    ),
    "S8": (
        "outline",
        "boltty-syntax",
        "syntax_parse_gate",
        "s8_outline",
        "outline-drops-impl",
    ),
    "S9": (
        "grow",
        "boltty-editor",
        "syntax_editing_gate",
        "s9_structural_selection",
        "grow-skips",
    ),
}
FAULTS = {check[4]: number for number, check in CHECKS.items()}
FAULT_VARIABLE = {
    "boltty-syntax": "BOLTTY_SYNTAX_FAULT",
    "boltty-editor": "BOLTTY_EDITOR_FAULT",
}
TIMED = {"S3", "S5"}
TARGET = Path(os.environ.get("CARGO_TARGET_DIR") or REPO / "target")
TMP = os.environ.get("BOLTTY_GATE_TMP") or os.environ.get("TMPDIR") or "/tmp"
LOCK = os.environ.get("BOLTTY_BUILD_LOCK") or f"{TMP}/boltty-build.lock"
GATE_LOCK = os.environ.get("BOLTTY_GATE_LOCK") or f"{TMP}/boltty-gate.lock"
LOAD_LIMIT, LOAD_WAIT = 8.0, 600
results = {}


def check(number, condition, why=""):
    results[number] = bool(condition)
    name = CHECKS[number][0]
    print(
        f"PASS {number} {name}" if condition else f"FAIL {number} {name}: {why}",
        flush=True,
    )


def first_error(output):
    for line in output.splitlines():
        if line.startswith("error"):
            return line.strip()
    return output.strip().splitlines()[-1] if output.strip() else "no output"


def load():
    return float(Path("/proc/loadavg").read_text().split()[0])


def s1(env):
    if FAULT == "q3-edit":
        command = [
            "bash",
            "-c",
            (
                "if [[ -z ${BOLTTY_BIN:-} ]]; then "
                "scripts/build-programs.sh --faults -q --release --offline --locked || exit 1; "
                'export BOLTTY_BIN="${CARGO_TARGET_DIR:-$PWD/target}/release/boltty"; fi; '
                "exec python3 scripts/gate-q3-syntax.py --fault edit"
            ),
        ]
    else:
        command = ["scripts/gate-q3-syntax.sh"]
    # A second flock on the lock the caller holds would wait for it forever.
    held = os.environ.get("BOLTTY_GATE_LOCK_HELD") == "1"
    ran = subprocess.run(
        command if held else ["flock", GATE_LOCK, *command],
        cwd=REPO,
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )
    output = ran.stdout + ran.stderr
    fails = [line for line in output.splitlines() if line.startswith("FAIL")]
    check(
        "S1",
        ran.returncode == 0 and "PASS: Q3 syntax" in output,
        (fails[0] if fails else first_error(output))[:400],
    )


def cargo_env(crate, corpora):
    env = {
        **os.environ,
        "CARGO_TARGET_DIR": str(TARGET),
        "BOLTTY_EDITOR_CORPORA": str(corpora),
    }
    for variable in FAULT_VARIABLE.values():
        env.pop(variable, None)
    features = []
    if FAULT and FAULT != "q3-edit" and CHECKS[FAULTS[FAULT]][1] == crate:
        features = ["--features", "faults"]
        env[FAULT_VARIABLE[crate]] = FAULT
    return env, features


def run_tests(numbers, corpora):
    built = {}
    for number in numbers:
        _, crate, target, test, _ = CHECKS[number]
        env, features = cargo_env(crate, corpora)
        base = [
            "cargo",
            "test",
            "--release",
            "-p",
            crate,
            "--test",
            target,
            *features,
            "-j",
            "8",
        ]
        if (crate, target) not in built:
            proc = subprocess.run(
                ["flock", LOCK, *base, "--no-run"],
                cwd=REPO,
                env=env,
                capture_output=True,
                text=True,
                check=False,
            )
            built[(crate, target)] = (
                None if proc.returncode == 0 else first_error(proc.stderr)
            )
        error = built[(crate, target)]
        if error:
            check(number, False, f"{target}.rs does not build: {error}")
            continue
        if number in TIMED:
            waited = time.monotonic()
            while load() >= LOAD_LIMIT and time.monotonic() - waited < LOAD_WAIT:
                time.sleep(15)
            if load() >= LOAD_LIMIT:
                check(
                    number,
                    False,
                    f"not run: load average {load():.1f} stayed at {LOAD_LIMIT:g} or more",
                )
                continue
        ran = subprocess.run(
            [*base, "-q", "--", "--exact", test, "--nocapture"],
            cwd=REPO,
            env=env,
            capture_output=True,
            text=True,
            check=False,
        )
        output = ran.stdout + ran.stderr
        for line in output.splitlines():
            if re.match(rf"{number} ", line):
                print("  " + line, flush=True)
        panic = re.search(r"panicked at [^\n]*\n(.*)", output)
        why = (panic.group(1).strip() if panic else first_error(output))[:400]
        passed = (
            ran.returncode == 0
            and re.search(r"test result: ok\. 1 passed", output) is not None
        )
        check(number, passed, why)


def run_all():
    if ONLY and ONLY not in CHECKS:
        print(f"no such check: {ONLY}; the checks are {', '.join(CHECKS)}", file=sys.stderr)
        return 2
    if FAULT and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    try:
        corpora = make_corpora.corpora()
    except (make_corpora.CorporaError, OSError, subprocess.CalledProcessError) as error:
        print(f"FAIL: corpora: {error}")
        return 1
    wanted = [n for n in CHECKS if not ONLY or n == ONLY]
    if "S1" in wanted:
        s1({**os.environ, "CARGO_TARGET_DIR": str(TARGET)})
    run_tests([n for n in wanted if n != "S1"], corpora)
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
            (
                line.split()[1]
                for line in proc.stdout.splitlines()
                if line.startswith("FAIL S")
            ),
            key=lambda n: int(n[1:]),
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
