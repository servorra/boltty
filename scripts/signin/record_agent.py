#!/usr/bin/python3
"""A coding agent's recorder: writes how it was started, then becomes the agent it wraps.

    record_agent.py --record LOG --exec N PROGRAM [ARGUMENT...] [ADDED...]

The first N words after --exec N are the wrapped program and its own arguments; anything after them is what the
starter added to the command line. Appends one JSON line to LOG: {"argv": every word after --exec N (the program, its
arguments and anything added), "env": the sorted names of its environment, "cwd": its folder}, then execs the program
with its own arguments only, so an added option is recorded without stopping the agent.
gate_agents_untouched.py compares these lines between a window with no sign-in or prompt settings and one with every
one of them set.
"""

import json
import os
import sys


def main():
    args = sys.argv[1:]
    if len(args) < 5 or args[0] != "--record" or args[2] != "--exec" or not args[3].isdigit():
        sys.stderr.write("usage: record_agent.py --record LOG --exec N PROGRAM [ARGUMENT...] [ADDED...]\n")
        return 2
    log, count, rest = args[1], int(args[3]), args[4:]
    entry = {"argv": rest, "env": sorted(os.environ), "cwd": os.getcwd()}
    with open(log, "a", encoding="utf-8") as out:
        out.write(json.dumps(entry) + "\n")
    command = rest[:count]
    os.execv(command[0], command)
    return 1


if __name__ == "__main__":
    sys.exit(main())
