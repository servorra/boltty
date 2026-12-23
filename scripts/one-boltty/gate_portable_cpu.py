#!/usr/bin/env python3
"""Checks that Boltty's published programs run on any x86-64 processor.

PC1  counts instructions of newer processors. Libraries that pick a faster routine at run time bring a few; a program
     built for the build machine's own processor has thousands. The limits are the counts of a 2.6.2 build without
     native flags, plus a tenth.
PC2  runs each program's --help on an emulated processor without AVX, with Arch Linux's own system libraries (this
     machine's are built for newer processors): exit 0 and some output.
"""
import argparse
import concurrent.futures
import pathlib
import re
import subprocess
import sys

NEWER = {
    "zmm": re.compile(r"%zmm"),
    "ymm": re.compile(r"%ymm"),
    "bmi/fma": re.compile(r"\t(shlx|shrx|sarx|andn|mulx|rorx|bextr|pdep|pext|vfmadd\d*[a-z]*) "),
}
MEASURED = {
    "boltty": {"zmm": 273, "ymm": 2526, "bmi/fma": 22},
    "boltty-cli": {"zmm": 0, "ymm": 123, "bmi/fma": 0},
    "boltty-server": {"zmm": 264, "ymm": 4917, "bmi/fma": 372},
}


def counts(path: pathlib.Path) -> dict[str, int]:
    """The number of instructions of each newer kind in the program."""
    found = dict.fromkeys(NEWER, 0)
    command = ["objdump", "-d", "--no-show-raw-insn", str(path)]
    with subprocess.Popen(command, stdout=subprocess.PIPE, text=True, errors="replace") as dump:
        for line in dump.stdout:
            for name, pattern in NEWER.items():
                found[name] += bool(pattern.search(line))
    if dump.returncode:
        raise SystemExit(f"objdump failed on {path}")
    return found


def check(folder: pathlib.Path, libs: pathlib.Path, program: str) -> list[str]:
    """Why the program fails, empty when it passes."""
    path = folder / program
    wrong = []
    for name, found in counts(path).items():
        limit = MEASURED[program][name] * 11 // 10
        print(f"note: {program} {name} {found} (limit {limit})")
        if found > limit:
            wrong.append(f"PC1 {program}: {found} {name} instructions, limit {limit}")
    run = subprocess.run(["qemu-x86_64-static", "-L", str(libs), "-cpu", "qemu64", str(path), "--help"],
                         capture_output=True, text=True, timeout=120, check=False)
    if run.returncode or not run.stdout.strip():
        wrong.append(f"PC2 {program}: --help on a processor without AVX exits {run.returncode}: {run.stderr[-200:]}")
    return wrong


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bin", type=pathlib.Path, required=True, help="folder with the three programs")
    parser.add_argument("--libs", type=pathlib.Path, required=True, help="root folder with Arch's glibc, sqlite, ...")
    args = parser.parse_args()
    with concurrent.futures.ThreadPoolExecutor(3) as pool:
        wrong = [line for lines in pool.map(lambda name: check(args.bin, args.libs, name), MEASURED) for line in lines]
    for line in wrong:
        print(f"FAIL {line}")
    print("FAIL" if wrong else "PASS")
    return 1 if wrong else 0


if __name__ == "__main__":
    sys.exit(main())
