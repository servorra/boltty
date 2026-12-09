#!/usr/bin/python3
"""A coding agent's recorder: writes how it was started, then becomes the agent it wraps.

    record_agent.py --record LOG -- PROGRAM [ARGUMENT...]

Appends one JSON line to LOG: {"argv": the arguments after --record LOG (the wrapped command line, plus anything a
starter added), "env": the sorted names of its environment, "cwd": its folder}, then execs PROGRAM with its arguments
unchanged. gate_agents_untouched.py compares these lines between a window with no sign-in or prompt settings and one
with every one of them set.
"""

import json
import os
import sys


def main():
    args = sys.argv[1:]
    if len(args) < 2 or args[0] != "--record":
        sys.stderr.write("usage: record_agent.py --record LOG -- PROGRAM [ARGUMENT...]\n")
        return 2
    log, rest = args[1], args[2:]
    entry = {"argv": rest, "env": sorted(os.environ), "cwd": os.getcwd()}
    with open(log, "a", encoding="utf-8") as out:
        out.write(json.dumps(entry) + "\n")
    command = rest[1:] if rest[:1] == ["--"] else rest
    if not command:
        return 0
    os.execv(command[0], command)
    return 1


if __name__ == "__main__":
    sys.exit(main())
