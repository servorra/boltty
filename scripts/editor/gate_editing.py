#!/usr/bin/env python3
"""Gates E1 to E10: the editing core in boltty-editor (editor-plan.md, sections 6 and 12).

Usage: gate_editing.py [--only E1|E2|...] [--fault NAME] [--faults]

Prints "PASS En name" or "FAIL En name: why" per check, then PASS (exit 0) or FAIL (exit 1). The checks are the
tests in crates/boltty-editor/tests/editing_gate.rs, whose module comment fixes their expected values and the
contract they set for the crate. Each runs in a process of its own (`--exact`), built with `cargo test --release
-j 4` into the repository's target/ under the build lock (BOLTTY_BUILD_LOCK, else <tmp>/boltty-build.lock). While
the crate does not exist, or does not compile against the tests, every check fails with cargo's first error.

E6's expected values come from Python's re on the corpus's lines.rs (make_corpora.py), worked out here before the run
and handed to the test as `key=value` lines in BOLTTY_EDITOR_E6:
  regex          matches of fn [a-z_]+\\(
  case_off       matches of ENTRY_ZZ, ignoring case;  case_on  the same, with case
  word_on        matches of entry_bc as a whole word (no word character either side);  word_off  anywhere
  selection_end  the offset of line 1,101's start;  in_selection  matches of fn [a-z_]+\\( before it
  replaced       how many re.subn(r"fn (entry_[a-z]+)\\(", r"fn renamed_\\1(", text) made;  replaced_file  its text
The test caps each count as the editor does: at most 10,000, with "capped" past that.

Planted faults (--fault NAME; each must fail the check named and no other). The crate reads BOLTTY_EDITOR_FAULT when
built with its feature `faults`; the gate passes both only with --fault. --faults runs the gate once per fault.
  multi-two-steps      a multi-cursor edit is undone one cursor at a time          -> E1
  column-skips-short   a short line drops its cursor instead of clamping it        -> E2
  undo-per-key         every typed key is its own undo step                        -> E3
  move-loses-last      moving the last line loses its text                         -> E4
  comment-col0         the comment goes at column 0                                -> E5
  find-case-ignored    match case is ignored                                       -> E6
  regex-panics         a pattern that does not compile panics                      -> E7
  pair-always          a bracket is always typed as a pair                         -> E8
  newline-lf           Enter always inserts LF                                     -> E9
  paste-joins          a multi-cursor paste puts the joined text at every cursor   -> E10
"""

import os
import re
import shutil
import subprocess
import sys
import tempfile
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
CHECKS = {
    "E1": ("ctrl-d", "e1_ctrl_d", "multi-two-steps"),
    "E2": ("column", "e2_column", "column-skips-short"),
    "E3": ("undo-grouping", "e3_undo_grouping", "undo-per-key"),
    "E4": ("line-ops", "e4_line_operations", "move-loses-last"),
    "E5": ("comments", "e5_comments", "comment-col0"),
    "E6": ("find", "e6_find", "find-case-ignored"),
    "E7": ("bad-regex", "e7_bad_pattern", "regex-panics"),
    "E8": ("brackets", "e8_brackets", "pair-always"),
    "E9": ("crlf", "e9_crlf_enter", "newline-lf"),
    "E10": ("clipboard", "e10_clipboard", "paste-joins"),
}
FAULTS = {fault: number for number, (_, _, fault) in CHECKS.items()}
TARGET = Path(os.environ.get("CARGO_TARGET_DIR") or REPO / "target")
TMP = os.environ.get("BOLTTY_GATE_TMP") or os.environ.get("TMPDIR") or "/tmp"
LOCK = os.environ.get("BOLTTY_BUILD_LOCK") or f"{TMP}/boltty-build.lock"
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


def e6_values(corpora, work):
    """The E6 file: Python's re counts on lines.rs, and the text replace all must give."""
    text = (corpora / "lines.rs").read_text(encoding="utf-8")
    fn = re.compile(r"fn [a-z_]+\(")
    lines = text.split("\n")
    selection_end = sum(len(line) + 1 for line in lines[:1100])
    replaced_text, replaced = re.subn(r"fn (entry_[a-z]+)\(", r"fn renamed_\1(", text)
    replaced_file = work / "replaced.rs"
    replaced_file.write_text(replaced_text, encoding="utf-8")
    values = {
        "regex": len(fn.findall(text)),
        "case_off": len(re.findall(re.escape("ENTRY_ZZ"), text, re.IGNORECASE)),
        "case_on": len(re.findall(re.escape("ENTRY_ZZ"), text)),
        "word_on": len(re.findall(r"(?<!\w)entry_bc(?!\w)", text, re.ASCII)),
        "word_off": text.count("entry_bc"),
        "selection_end": selection_end,
        "in_selection": len(fn.findall(text[:selection_end])),
        "replaced": replaced,
        "replaced_file": replaced_file,
    }
    path = work / "e6.txt"
    path.write_text("".join(f"{k}={v}\n" for k, v in values.items()), encoding="utf-8")
    print(
        "  E6 from Python's re: "
        + ", ".join(f"{k} {v}" for k, v in values.items() if k != "replaced_file"),
        flush=True,
    )
    return path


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
    work = Path(tempfile.mkdtemp(prefix="boltty-editing-gate.", dir=TMP))
    try:
        extra = {
            "CARGO_TARGET_DIR": str(TARGET),
            "BOLTTY_EDITOR_CORPORA": str(corpora),
            "BOLTTY_EDITOR_E6": str(e6_values(corpora, work)),
        }
        env = {**os.environ, **extra}
        env.pop("BOLTTY_EDITOR_FAULT", None)
        features = []
        if FAULT:
            features = ["--features", "faults"]
            env["BOLTTY_EDITOR_FAULT"] = FAULT
        base = [
            "cargo",
            "test",
            "--release",
            "-p",
            "boltty-editor",
            "--test",
            "editing_gate",
            *features,
            "-j",
            "8",
        ]
        built = subprocess.run(
            ["flock", LOCK, *base, "--no-run"],
            cwd=REPO,
            env=env,
            capture_output=True,
            text=True,
            check=False,
        )
        wanted = [n for n in CHECKS if not ONLY or n == ONLY]
        if built.returncode:
            why = f"boltty-editor's tests do not build: {first_error(built.stderr)}"
            for number in wanted:
                check(number, False, why)
        else:
            for number in wanted:
                test = CHECKS[number][1]
                ran = subprocess.run(
                    [*base, "-q", "--", "--exact", test, "--nocapture"],
                    cwd=REPO,
                    env=env,
                    capture_output=True,
                    text=True,
                    check=False,
                )
                output = ran.stdout + ran.stderr
                panic = re.search(r"panicked at [^\n]*\n(.*)", output)
                why = (panic.group(1).strip() if panic else first_error(output))[:400]
                passed = (
                    ran.returncode == 0
                    and re.search(r"test result: ok\. 1 passed", output) is not None
                )
                check(number, passed, why)
    finally:
        shutil.rmtree(work, ignore_errors=True)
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
                if line.startswith("FAIL E")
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
