#!/usr/bin/env python3
"""Gates L1 to L12: boltty-lsp, the editor's language server client (editor-plan.md, sections 5 and 12), against the
fake language server (fake_lsp_server.py).

Usage: gate_lsp.py [--only L1|L2|...] [--fault NAME] [--faults]

Prints "PASS Ln name" or "FAIL Ln name: why" per check, then PASS (exit 0) or FAIL (exit 1).

L1 to L11 are the tests in crates/boltty-lsp/tests/lsp_gate.rs, whose module comment fixes their expected values and
the contract they set for the crate. Each runs in a process of its own (`--exact`), built with `cargo test --release
-j 4` into the repository's target/ under the build lock, with a work folder of its own holding a copy of the
corpora's proj/ (make_corpora.py). While the crate does not exist, or the tests do not build against it, every check
fails with cargo's first error. After a test passes, this runner checks what the fake server saw, from its log:
  L1   the first message in is initialize with rootUri the root's URI, one workspace folder,
       general.positionEncodings exactly ["utf-8", "utf-16"] and processId the test's pid (client.pid); the second is
       initialized; the start note's argv is exactly the config's list and its cwd the root.
  L2   the start note's last argv element is exactly last-argument.txt, and the marker does not exist.
  L4   the didChange versions are 2, 3, 4, 5, 6, every change has a range, and replaying them (UTF-8 positions) on
       the original main.rs gives final.txt exactly.
  L5   the hover's position.character is 4 in utf16.log and 7 in utf8.log.
  L6   exactly 5 start notes.
  L7   a $/cancelRequest whose id is the first completion request's.
  L10  the 1,000th $/progress the server wrote is at most 1 s before progress.time.
  L11  at-59s (the log after 59 s on the clock) holds no shutdown; the final log holds shutdown, then exit.
  L12  `cargo tree -p boltty-lsp -e normal` succeeds and names none of tokio, async-std or smol.

Planted faults (--fault NAME; each must fail the check named and no other). boltty-lsp reads BOLTTY_LSP_FAULT when
built with its feature `faults`; lsp-tokio is its feature `fault-tokio`, which adds tokio. --faults runs the gate once
per fault.
  lsp-no-encoding L1, lsp-via-shell L2, lsp-drop-last-item L3, lsp-full-sync L4, lsp-bytes-as-utf16 L5,
  lsp-restart-forever L6, lsp-no-cancel L7, lsp-trust-length L8, lsp-no-cap L9, lsp-keep-all L10, lsp-leak L11,
  lsp-tokio L12
"""

import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
FAKE = HERE / "fake_lsp_server.py"
sys.path.insert(0, str(HERE))
import make_corpora

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


FAULT = arg("--fault")
ONLY = arg("--only")
CHECKS = {
    "L1": ("start", "l1_start", "lsp-no-encoding"),
    "L2": ("argv", "l2_argv_without_a_shell", "lsp-via-shell"),
    "L3": ("requests", "l3_requests", "lsp-drop-last-item"),
    "L4": ("versions", "l4_versions", "lsp-full-sync"),
    "L5": ("utf-16", "l5_utf16", "lsp-bytes-as-utf16"),
    "L6": ("crash", "l6_crash", "lsp-restart-forever"),
    "L7": ("cancel", "l7_cancel", "lsp-no-cancel"),
    "L8": ("malformed", "l8_malformed", "lsp-trust-length"),
    "L9": ("huge", "l9_huge", "lsp-no-cap"),
    "L10": ("flood", "l10_flood", "lsp-keep-all"),
    "L11": ("shutdown", "l11_shutdown", "lsp-leak"),
    "L12": ("no-runtime", None, "lsp-tokio"),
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


def log(path):
    if not path.exists():
        return []
    return [
        json.loads(line)
        for line in path.read_text(encoding="utf-8").splitlines()
        if line.strip()
    ]


def ins(lines):
    return [line["msg"] for line in lines if line.get("dir") == "in" and "msg" in line]


def notes(lines, note):
    return [
        line for line in lines if line.get("dir") == "note" and line.get("note") == note
    ]


def offset_of(text, position):
    """The string index of an LSP position with UTF-8 columns, rows ending at LF."""
    lines = text.split("\n")
    start = sum(len(line) + 1 for line in lines[: position["line"]])
    line = lines[position["line"]]
    column = len(line.encode()[: position["character"]].decode(errors="ignore"))
    return start + column


def verify(number, work):
    """What the fake saw for check `number`: (ok, why)."""
    root, fake_log = work / "proj", work / "fake.log"
    lines = log(fake_log)
    messages = ins(lines)
    if number == "L1":
        start = (notes(lines, "start") or [{}])[0]
        first = messages[0] if messages else {}
        params = first.get("params") or {}
        want_argv = [str(FAKE), "--scenario", "echo", "--log", str(fake_log)]
        found = {
            "initialize": first.get("method") == "initialize",
            "rootUri": params.get("rootUri") == root.as_uri(),
            "one folder": len(params.get("workspaceFolders") or []) == 1,
            "encodings": (params.get("capabilities") or {})
            .get("general", {})
            .get("positionEncodings")
            == ["utf-8", "utf-16"],
            "processId": params.get("processId")
            == int((work / "client.pid").read_text()),
            "initialized": len(messages) > 1
            and messages[1].get("method") == "initialized",
            "argv": start.get("argv") == want_argv,
            "cwd": start.get("cwd") == str(root),
        }
        return all(found.values()), f"{found}; argv {start.get('argv')}"
    if number == "L2":
        start = (notes(lines, "start") or [{}])[0]
        last = (work / "last-argument.txt").read_text()
        got = (start.get("argv") or [None])[-1]
        return got == last and not (
            work / "marker"
        ).exists(), f"last argument {got!r}, expected {last!r}"
    if number == "L4":
        original = (root / "src/main.rs").read_text(encoding="utf-8")
        changes = [m for m in messages if m.get("method") == "textDocument/didChange"]
        versions = [m["params"]["textDocument"]["version"] for m in changes]
        text, ranged = original, True
        for message in changes:
            for change in message["params"]["contentChanges"]:
                if "range" not in change:
                    ranged = False
                    text = change["text"]
                    continue
                start = offset_of(text, change["range"]["start"])
                end = offset_of(text, change["range"]["end"])
                text = text[:start] + change["text"] + text[end:]
        final = (work / "final.txt").read_text(encoding="utf-8")
        ok = versions == [2, 3, 4, 5, 6] and ranged and text == final
        return (
            ok,
            f"versions {versions}, every change ranged {ranged}, replay equals final.txt {text == final}",
        )
    if number == "L5":
        got = {}
        for name in ("utf16.log", "utf8.log"):
            hovers = [
                m
                for m in ins(log(work / name))
                if m.get("method") == "textDocument/hover"
            ]
            got[name] = hovers[0]["params"]["position"]["character"] if hovers else None
        return got == {
            "utf16.log": 4,
            "utf8.log": 7,
        }, f"hover characters {got}, expected utf-16 4 and utf-8 7"
    if number == "L6":
        starts = len(notes(lines, "start"))
        return starts == 5, f"{starts} start notes, expected 5"
    if number == "L7":
        completions = [
            m for m in messages if m.get("method") == "textDocument/completion"
        ]
        cancels = [
            m["params"]["id"] for m in messages if m.get("method") == "$/cancelRequest"
        ]
        first = completions[0]["id"] if completions else None
        return (
            first is not None and first in cancels,
            f"first completion id {first}, cancels {cancels}",
        )
    if number == "L10":
        written = [
            line["t"]
            for line in lines
            if line.get("dir") == "out"
            and (line.get("msg") or {}).get("method") == "$/progress"
        ]
        done = float((work / "progress.time").read_text())
        late = done - written[999] if len(written) >= 1000 else None
        return (
            late is not None and late <= 1.0,
            f"{len(written)} written, the last handled {late} s after",
        )
    if number == "L11":
        before = [
            m.get("method") for m in ins(json_lines((work / "at-59s").read_text()))
        ]
        after = [m.get("method") for m in messages]
        order = [m for m in after if m in ("shutdown", "exit")]
        return "shutdown" not in before and order == [
            "shutdown",
            "exit",
        ], f"at 59 s {before}, then {order}"
    return True, ""


def json_lines(text):
    return [json.loads(line) for line in text.splitlines() if line.strip()]


def l12(env):
    features = ["--features", "fault-tokio"] if FAULT == "lsp-tokio" else []
    tree = subprocess.run(
        ["cargo", "tree", "-p", "boltty-lsp", "-e", "normal", *features],
        cwd=REPO,
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )
    if tree.returncode:
        check("L12", False, f"cargo tree: {first_error(tree.stderr)}")
        return
    runtimes = sorted(set(re.findall(r"\b(tokio|async-std|smol) v", tree.stdout)))
    check("L12", not runtimes, f"boltty-lsp depends on {runtimes}")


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
    env = {**os.environ, "CARGO_TARGET_DIR": str(TARGET), "BOLTTY_FAKE_LSP": str(FAKE)}
    env.pop("BOLTTY_LSP_FAULT", None)
    features = []
    if FAULT and FAULT != "lsp-tokio":
        features = ["--features", "faults"]
        env["BOLTTY_LSP_FAULT"] = FAULT
    base = [
        "cargo",
        "test",
        "--release",
        "-p",
        "boltty-lsp",
        "--test",
        "lsp_gate",
        *features,
        "-j",
        "8",
    ]
    wanted = [n for n in CHECKS if not ONLY or n == ONLY]
    tests = [n for n in wanted if CHECKS[n][1]]
    built = None
    if tests:
        proc = subprocess.run(
            ["flock", LOCK, *base, "--no-run"],
            cwd=REPO,
            env=env,
            capture_output=True,
            text=True,
            check=False,
        )
        built = None if proc.returncode == 0 else first_error(proc.stderr)
    for number in tests:
        if built:
            check(number, False, f"lsp_gate.rs does not build: {built}")
            continue
        work = Path(tempfile.mkdtemp(prefix="boltty-lsp-gate.", dir=TMP))
        try:
            shutil.copytree(corpora / "proj", work / "proj", symlinks=True)
            ran = subprocess.run(
                [*base, "-q", "--", "--exact", CHECKS[number][1], "--nocapture"],
                cwd=REPO,
                env={**env, "BOLTTY_LSP_WORK": str(work)},
                capture_output=True,
                text=True,
                check=False,
            )
            output = ran.stdout + ran.stderr
            panic = re.search(r"panicked at [^\n]*\n(.*)", output)
            passed = (
                ran.returncode == 0
                and re.search(r"test result: ok\. 1 passed", output) is not None
            )
            if not passed:
                check(
                    number,
                    False,
                    (panic.group(1).strip() if panic else first_error(output))[:400],
                )
                continue
            try:
                ok, why = verify(number, work)
            except (OSError, ValueError, KeyError, IndexError, TypeError) as error:
                ok, why = False, f"the fake's log: {error!r}"
            check(number, ok, why[:400])
        finally:
            shutil.rmtree(work, ignore_errors=True)
    if "L12" in wanted:
        l12(env)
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
                if line.startswith("FAIL L")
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
