#!/usr/bin/env python3
"""Checks that every crate a package depends on has a licence Boltty may ship under (the project's licence policy).

Usage: check_licences.py --crate NAME            (runs cargo tree -p NAME, offline)
       check_licences.py --tree-file FILE        (a saved listing: one "name vX.Y.Z[ (source)]<TAB>licence" per line)

A licence field is an SPDX expression: "A OR B" passes when either side passes, "A AND B" when both do, "A WITH
exception" as A; "A/B" is the old spelling of "A OR B". Allowed: the permissive licences the project's policy names (MIT,
Apache-2.0, BSD, ISC, Zlib, Unicode-3.0, PSF, Unlicense and the like) and CDLA-Permissive-2.0 (Marc, Y60 A); MPL-2.0
only for spellbook's crates. A crate with no licence field fails. Prints "ok: licences N crates" or one "FAIL: licence
NAME VERSION: FIELD" line per crate, and exits 1 on any failure.
"""

import argparse
import re
import subprocess
import sys

ALLOWED = {
    "MIT",
    "MIT-0",
    "Apache-2.0",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "0BSD",
    "ISC",
    "Zlib",
    "Unicode-3.0",
    "Unicode-DFS-2016",
    "PSF-2.0",
    "Python-2.0",
    "Unlicense",
    "CC0-1.0",
    "BSL-1.0",  # the Boost Software License, not the Business Source License
    "CDLA-Permissive-2.0",  # webpki-roots' list of root certificates (Marc, Y60 A)
}
SPELLBOOK_ONLY = {"MPL-2.0"}


def tokens(expression):
    return re.findall(r"\(|\)|[^\s()]+", expression.replace("/", " OR "))


def allowed(expression, crate):
    """True when the SPDX `expression` lets `crate` ship in Boltty."""
    items = tokens(expression)
    position = 0

    def term():
        nonlocal position
        if position >= len(items):
            return False
        item = items[position]
        position += 1
        if item == "(":
            value = either()
            position += 1  # the closing parenthesis
        else:
            value = item in ALLOWED or (
                item in SPELLBOOK_ONLY and crate.startswith("spellbook")
            )
        if position < len(items) and items[position] == "WITH":
            position += 2  # an exception only widens what the licence allows
        return value

    def both():
        nonlocal position
        value = term()
        while position < len(items) and items[position] == "AND":
            position += 1
            value = term() and value
        return value

    def either():
        nonlocal position
        value = both()
        while position < len(items) and items[position] == "OR":
            position += 1
            value = both() or value
        return value

    return bool(items) and either()


def parse(listing):
    crates = {}
    for line in listing.splitlines():
        if not line.strip() or "\t" not in line:
            continue
        package, licence = line.split("\t", 1)
        fields = package.split()
        # cargo tree prints a crate it has listed before as "(*)" in place of its fields; the first line has them.
        if len(fields) >= 2 and licence.strip() != "(*)":
            crates[(fields[0], fields[1])] = licence.strip()
    return crates


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument("--crate")
    source.add_argument("--tree-file")
    args = parser.parse_args()
    if args.crate:
        run = subprocess.run(
            [
                "cargo",
                "tree",
                "--offline",
                "-p",
                args.crate,
                "-e",
                "normal,build",
                "--prefix",
                "none",
                "-f",
                "{p}\t{l}",
            ],
            capture_output=True,
            text=True,
            check=False,
        )
        if run.returncode != 0:
            print(
                f"FAIL: licence cargo tree for {args.crate} did not run: {run.stderr.strip().splitlines()[-1:]}"
            )
            return 1
        listing = run.stdout
    else:
        with open(args.tree_file, encoding="utf-8") as file:
            listing = file.read()
    crates = parse(listing)
    bad = [
        (name, version, licence)
        for (name, version), licence in sorted(crates.items())
        if not allowed(licence, name)
    ]
    for name, version, licence in bad:
        print(f"FAIL: licence {name} {version}: {licence or 'no licence field'}")
    if not crates:
        print("FAIL: licence no crates listed")
        return 1
    if bad:
        return 1
    print(f"ok: licences {len(crates)} crates")
    return 0


if __name__ == "__main__":
    sys.exit(main())
