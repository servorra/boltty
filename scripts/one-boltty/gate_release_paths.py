#!/usr/bin/env python3
"""Gate for release binaries that carry no path of the machine they were built on.

Usage: gate_release_paths.py --bin DIR [--tree DIR] [--home PATH] [--user NAME] [--also PREFIX ...]
                             [--programs NAME,...] [--only RP1,RP2,RP3] [--fault NAME]

--bin is the folder holding the built boltty, boltty-cli and boltty-server, from a release build made on THIS machine
(the paths looked for are this machine's). --tree is the source tree they were built from (default: this checkout; its
build files are read by RP2). --home and --user default to the running user's. --also adds a path prefix to look
for; the folders named by CARGO_HOME, CARGO_TARGET_DIR and TMPDIR are looked for too, when set. --programs names
the programs to scan when the folder holds fewer than the three (a static build holds two).

A panic message, an assertion or a `file!()` carries the path of the source file it came from. Built as it is, a
release binary names the builder's home folder (the cargo registry and git checkouts below it) and, for the
project's own crates, the checkout. rustc's --remap-path-prefix, set through RUSTFLAGS in scripts/build-programs.sh
and in both PKGBUILDs, writes neutral names instead: the cargo home as /cargo and the source folder as /boltty.

Expected results, worked out before the build files were changed:
  RP1 no-paths  none of boltty, boltty-cli and boltty-server holds, as bytes: the home folder, the user's name as a
                path part (/NAME/), the source tree, the cargo home, CARGO_TARGET_DIR and TMPDIR when set, any
                --also prefix, one of the markers .cargo/registry, .cargo/git/checkouts, .rustup, or a
                /registry/src/ path that does not start with the neutral /cargo.
  RP2 flags     scripts/build-programs.sh, packaging/arch/PKGBUILD and packaging/arch-git/PKGBUILD each export a
                RUSTFLAGS holding two --remap-path-prefix flags (one mapping to /cargo, one to /boltty) and a CFLAGS
                holding two -ffile-prefix-map flags with the same targets (the C code some crates compile, for
                example the tree-sitter parsers, takes the compiler's flag, not rustc's).
  RP3 neutral   the remap took effect, not just a stripped binary: each of the three programs is an ELF file of at
                least 1 MiB, and boltty holds /cargo/registry/src/ (the registry crates it was built from, written
                with the neutral prefix).

Planted faults:
  path-planted   a copy of boltty-cli has the home folder's path appended before the scan (RP1).
  flag-dropped   the gate's copy of scripts/build-programs.sh loses its --remap-path-prefix flags (RP2).
  neutral-gone   the scanned copy of boltty has /cargo/registry/src/ rewritten to a plain word (RP3).

Prints "PASS RPn name" or "FAIL RPn name: why" per check, then PASS (exit 0) or FAIL (exit 1).
"""

from __future__ import annotations

import argparse
import getpass
import os
import re
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
PROGRAMS = ("boltty", "boltty-cli", "boltty-server")
BUILD_FILES = (
    "scripts/build-programs.sh",
    "packaging/arch/PKGBUILD",
    "packaging/arch-git/PKGBUILD",
)
MARKERS = (".cargo/registry", ".cargo/git/checkouts", ".rustup")
# A registry source path that is not the neutral /cargo one the remap writes.
UNMAPPED_REGISTRY = rb"(?<!/cargo)/registry/src/"
NEUTRAL = b"/cargo/registry/src/"
CHECKS = ("RP1", "RP2", "RP3")
NAMES = {"RP1": "no-paths", "RP2": "flags", "RP3": "neutral"}
# fault -> the checks it must fail (gate-final.sh reads this map).
FAULTS = {
    "path-planted": ("RP1",),
    "flag-dropped": ("RP2",),
    "neutral-gone": ("RP3",),
}
MIN_SIZE = 1024 * 1024


class Scan:
    """What the gate looks at: the programs' bytes, with the fault applied to its copies."""

    def __init__(self, args: argparse.Namespace) -> None:
        self.args = args
        self.home = str(args.home).rstrip("/")
        self.user = args.user
        self.tree = args.tree
        self.fault = args.fault
        self.programs = tuple(args.programs.split(",")) if args.programs else PROGRAMS
        self.needles = self.build_needles()

    def build_needles(self) -> list[tuple[str, bytes]]:
        """(what it is, the bytes looked for)."""
        found = [
            ("the home folder", self.home),
            ("the user name as a path part", f"/{self.user}/"),
            ("the source tree", str(self.tree).rstrip("/")),
        ]
        cargo_home = os.environ.get("CARGO_HOME")
        if cargo_home:
            found.append(("the cargo home", cargo_home.rstrip("/")))
        for variable, what in (
            ("CARGO_TARGET_DIR", "the cargo target folder"),
            ("TMPDIR", "the temporary folder"),
        ):
            folder = os.environ.get(variable)
            if folder and os.path.isabs(folder):
                found.append((what, folder.rstrip("/")))
        found += [("an --also prefix", prefix.rstrip("/")) for prefix in self.args.also]
        found += [(f"the marker {marker}", marker) for marker in MARKERS]
        # A prefix that is the root or empty would match everything.
        return [(what, text.encode()) for what, text in found if len(text) > 4]

    def program(self, name: str) -> bytes:
        data = (self.args.bin / name).read_bytes()
        if self.fault == "path-planted" and name == "boltty-cli":
            data += (
                b"\0" + self.home.encode() + b"/.cargo/registry/src/planted/lib.rs\0"
            )
        if self.fault == "neutral-gone" and name == "boltty":
            data = data.replace(NEUTRAL, b"/plainword/registry/src/")
        return data


def string_around(data: bytes, needle: bytes, at: int | None = None) -> str:
    """The printable run of bytes that holds `needle` at `at` (its first place by default), cut short, for the
    message."""
    at = data.index(needle) if at is None else at
    start = at
    while start > 0 and at - start < 60 and 32 <= data[start - 1] < 127:
        start -= 1
    end = at + len(needle)
    while end < len(data) and end - at < 100 and 32 <= data[end] < 127:
        end += 1
    return data[start:end].decode()


def rp1(scan: Scan) -> list[str]:
    wrong = []
    for name in scan.programs:
        path = scan.args.bin / name
        if not path.is_file():
            wrong.append(f"{name}: not found in {scan.args.bin}")
            continue
        data = scan.program(name)
        for what, needle in scan.needles:
            count = data.count(needle)
            if not count:
                continue
            wrong.append(
                f"{name}: {count} x {what} ({needle.decode()!r}), first: {string_around(data, needle)!r}"
            )
        match = re.search(UNMAPPED_REGISTRY, data)
        if match:
            count = len(re.findall(UNMAPPED_REGISTRY, data))
            wrong.append(
                f"{name}: {count} x a registry path not written with /cargo, first: "
                f"{string_around(data, match.group(0), match.start())!r}"
            )
    return wrong


FLAG = re.compile(r"--remap-path-prefix=\S+=(/\w+)")
C_FLAG = re.compile(r"-ffile-prefix-map=\S+=(/\w+)")


def rp2(scan: Scan) -> list[str]:
    wrong = []
    for rel in BUILD_FILES:
        text = (scan.tree / rel).read_text(encoding="utf-8")
        if scan.fault == "flag-dropped" and rel == "scripts/build-programs.sh":
            text = text.replace("--remap-path-prefix", "--no-remap")
        targets = FLAG.findall(text)
        if "RUSTFLAGS" not in text:
            wrong.append(f"{rel}: no RUSTFLAGS")
        c_targets = C_FLAG.findall(text)
        for want in ("/cargo", "/boltty"):
            if want not in targets:
                wrong.append(
                    f"{rel}: no --remap-path-prefix flag mapping to {want} (found {targets})"
                )
            if want not in c_targets:
                wrong.append(
                    f"{rel}: no -ffile-prefix-map flag mapping to {want} (found {c_targets})"
                )
    return wrong


def rp3(scan: Scan) -> list[str]:
    wrong = []
    for name in scan.programs:
        path = scan.args.bin / name
        if not path.is_file():
            wrong.append(f"{name}: not found")
            continue
        data = scan.program(name)
        if data[:4] != b"\x7fELF" or len(data) < MIN_SIZE:
            wrong.append(
                f"{name}: not an ELF file of at least 1 MiB ({len(data)} bytes)"
            )
    if (
        "boltty" in scan.programs
        and (scan.args.bin / "boltty").is_file()
        and NEUTRAL not in scan.program("boltty")
    ):
        wrong.append(
            f"boltty holds no {NEUTRAL.decode()}: the remap did not reach the registry crates"
        )
    return wrong


BODIES = {"RP1": rp1, "RP2": rp2, "RP3": rp3}


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Release binaries carry no path of the build machine."
    )
    parser.add_argument("--bin", type=Path, required=True)
    parser.add_argument("--tree", type=Path, default=REPO)
    parser.add_argument("--home", type=Path, default=Path.home())
    parser.add_argument("--user", default=getpass.getuser())
    parser.add_argument("--also", action="append", default=[])
    parser.add_argument("--programs", default="")
    parser.add_argument("--only", default="")
    parser.add_argument("--fault", choices=sorted(FAULTS))
    args = parser.parse_args()
    only = [c for c in args.only.split(",") if c]
    if set(only) - set(CHECKS):
        parser.error(f"unknown checks {sorted(set(only) - set(CHECKS))}")
    chosen = only or (list(FAULTS[args.fault]) if args.fault else list(CHECKS))
    scan = Scan(args)
    failed = False
    for check in CHECKS:
        if check not in chosen:
            continue
        wrong = BODIES[check](scan)
        if wrong:
            failed = True
            print(
                f"FAIL {check} {NAMES[check]}: {len(wrong)} wrong; first: {wrong[0]}",
                flush=True,
            )
            for line in wrong[1:8]:
                print(f"  {line}", flush=True)
        else:
            print(f"PASS {check} {NAMES[check]}", flush=True)
    print("FAIL" if failed else "PASS")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
