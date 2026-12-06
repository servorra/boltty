#!/usr/bin/env python3
"""Gate for release builds in worktrees that share one cargo target folder.

Usage: gate_build_isolation.py [--tree DIR] [--fault NAME]

Cargo names a workspace crate's build output by the crate's path inside the workspace, so every checkout built into
the same CARGO_TARGET_DIR writes the same files for boltty-state, boltty-core and the rest. A crate last built from
another checkout can count as up to date, and a program then holds that other checkout's code. A release build made
by scripts/build-programs.sh must not do that: it cleans the release build of every workspace member first.

The gate makes two copies of --tree (default: this checkout, its tracked files and the new ones git does not ignore)
in a scratch folder, A and B, which differ in one text constant of boltty-state (the "unknown config field" notice,
which boltty-server prints). It builds A and then B, each moved to the same path first (the build script puts the
checkout's path into RUSTFLAGS, so two paths would never share a crate), each with its own copy of
scripts/build-programs.sh --release --static --offline into the SAME target folder (CARGO_TARGET_DIR, else target/ of
--tree: the project's one cache, nothing else is created there), and reads the boltty-server each build made. The build needs what --static needs:
the musl target and a C compiler for it (see the script's header). Nothing is installed; the scratch folder goes at
the end.

Both copies are made before either is built, and their edited file is dated an hour back, so that the second build
meets crates "built" by the first that no source of its own is newer than.

Expected results, worked out before the script was changed:
  BI1 first   the boltty-server built from A holds A's constant and not B's.
  BI2 second  the boltty-server built from B, after A's, holds B's constant and not A's.

Planted fault:
  clean-dropped   the scratch copies of build-programs.sh have their `clean_workspace "$@"` call replaced by `:`, so no
                  build cleans anything (BI2). The script as it was before the clean existed fails the same way without the fault.

Prints "PASS BIn name" or "FAIL BIn name: why" per check, then PASS (exit 0) or FAIL (exit 1).
"""

from __future__ import annotations

import argparse
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
CONFIG = "crates/boltty-state/src/config.rs"
LITERAL = 'format!("unknown config field: {key}")'
MARKS = {"A": "isolation-A-7f3", "B": "isolation-B-9c1"}
TARGET = "x86_64-unknown-linux-musl"
CHECKS = ("BI1", "BI2")
NAMES = {"BI1": "first", "BI2": "second"}
# fault -> the checks it must fail (gate-final.sh reads this map).
FAULTS = {"clean-dropped": ("BI2",)}
CALL = 'clean_workspace "$@"'


def copy_tree(source: Path, dest: Path) -> None:
    """The tracked files of `source` and the new ones git does not ignore, as they are on disk now."""
    listing = subprocess.run(
        [
            "git",
            "-C",
            str(source),
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ],
        capture_output=True,
        check=True,
    ).stdout
    for name in listing.decode().split("\0"):
        if not name or not (source / name).is_file():
            continue
        target = dest / name
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(source / name, target)


def prepare(source: Path, dest: Path, mark: str, fault: str | None) -> None:
    copy_tree(source, dest)
    config = dest / CONFIG
    text = config.read_text(encoding="utf-8")
    if text.count(LITERAL) != 1:
        raise SystemExit(f"{CONFIG} does not hold {LITERAL!r} exactly once")
    config.write_text(
        text.replace(LITERAL, f'format!("unknown config field [{mark}]: {{key}}")'),
        encoding="utf-8",
    )
    # The edit is older than the other tree's last build, as a worktree edited an hour ago is: cargo calls a crate
    # up to date when no source it knows is newer than its build.
    hour_ago = time.time() - 3600
    os.utime(config, (hour_ago, hour_ago))
    if fault == "clean-dropped":
        script = dest / "scripts/build-programs.sh"
        lines = script.read_text(encoding="utf-8").splitlines(keepends=True)
        script.write_text(
            "".join(
                line.replace(CALL, ":") if line.strip() == CALL else line
                for line in lines
            ),
            encoding="utf-8",
        )


def build(tree: Path, target_dir: Path, log: Path) -> str:
    """Builds with the tree's own script; '' on success, else why not."""
    env = {**os.environ, "CARGO_TARGET_DIR": str(target_dir)}
    env.pop("BOLTTY_BUILD_LOCK", None)
    with log.open("wb") as out:
        done = subprocess.run(
            ["bash", "scripts/build-programs.sh", "--release", "--static", "--offline"],
            cwd=tree,
            env=env,
            stdout=out,
            stderr=subprocess.STDOUT,
            check=False,
        )
    if done.returncode:
        tail = log.read_text(errors="replace").strip().splitlines()[-3:]
        return f"build exit {done.returncode}: {' | '.join(tail)[:300]}"
    return ""


def holds(program: Path, mark: str) -> bool:
    return f"unknown config field [{mark}]".encode() in program.read_bytes()


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Release builds of worktrees sharing one target folder."
    )
    parser.add_argument("--tree", type=Path, default=REPO)
    parser.add_argument("--fault", choices=sorted(FAULTS))
    args = parser.parse_args()
    tree = args.tree.resolve()
    target_dir = Path(os.environ.get("CARGO_TARGET_DIR") or tree / "target").resolve()
    root = Path(tempfile.mkdtemp(prefix="boltty-isolation-"))
    results: dict[str, str] = {}
    try:
        built = {}
        work = root / "work"
        for key in ("A", "B"):
            prepare(tree, root / key, MARKS[key], args.fault)
        for key in ("A", "B"):
            # Each copy is built at the same path, as two worktrees would be one after the other: the build sees
            # the same flags and crate paths, and sources dated before the other copy's build.
            (root / key).rename(work)
            why = build(work, target_dir, root / f"build-{key}.log")
            program = target_dir / TARGET / "release" / "boltty-server"
            if not why:
                built[key] = root / f"server-{key}"
                shutil.copy2(program, built[key])
            work.rename(root / key)
            if why:
                for check in CHECKS[0 if key == "A" else 1 :]:
                    first = check == CHECKS[0 if key == "A" else 1]
                    results[check] = (
                        why if first else f"not run: the build of {key} failed"
                    )
                break
        other = {"A": "B", "B": "A"}
        for key, check in (("A", "BI1"), ("B", "BI2")):
            if check in results or key not in built:
                continue
            mine, theirs = (
                holds(built[key], MARKS[key]),
                holds(built[key], MARKS[other[key]]),
            )
            if not mine or theirs:
                results[check] = (
                    f"the server built from {key} holds {key}'s constant: {mine}, "
                    f"{other[key]}'s constant: {theirs} (want True and False)"
                )
    finally:
        shutil.rmtree(root, ignore_errors=True)
    chosen = list(FAULTS[args.fault]) if args.fault else list(CHECKS)
    failed = False
    for check in CHECKS:
        if check not in chosen:
            continue
        if check in results:
            failed = True
            print(f"FAIL {check} {NAMES[check]}: {results[check]}", flush=True)
        else:
            print(f"PASS {check} {NAMES[check]}", flush=True)
    print("FAIL" if failed else "PASS")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
