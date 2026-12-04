#!/usr/bin/env python3
"""Runs one_pane_window.check on the window BOLTTY_BIN names and prints one PASS or FAIL line.

Usage: check-one-pane.py WORK BINS (BINS holds the owner test client unless BOLTTY_AGENT_GATE names one).
"""

import importlib.util
import sys
from pathlib import Path


def main(work: Path, bins: Path) -> int:
    spec = importlib.util.spec_from_file_location("one_pane_window", Path(__file__).with_name("one_pane_window.py"))
    pane = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(pane)
    try:
        summary = pane.check(work, bins, pixels=True)
    except pane.Failure as error:
        print(f"FAIL: one-pane window: {error}", file=sys.stderr)
        return 1
    print(f"PASS: one-pane window: {summary}")
    return 0


if __name__ == "__main__":
    sys.exit(main(Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()))
