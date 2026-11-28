#!/usr/bin/python3
"""Gate for step V, `ai_help_view` in boltty-state: Ask's answer parser, the command check and what Post-AI hides.
Checks V1 to V7 of ai-help-plan.md section 9, with no window, no model and no network.

Usage: gate_ai_view.py [--probe PATH] [--fault NAME] [--only V1|V2|...]

The module is driven through boltty-state's `ai_view_probe` example (--probe, else $BOLTTY_AI_VIEW_PROBE, else
target/release/examples/ai_view_probe; build it with `cargo build -j 8 --release -p boltty-state --example
ai_view_probe --features faults`). The probe's contract, for the module's builder:

  ai_view_probe parse                 reads a model's whole answer (UTF-8) on stdin and prints what Ask makes of it:
      {"kind": "command"|"coding"|"none"|"several"|"control"|"long", "command": null|TEXT, "explain": null|TEXT,
       "reason": null|TEXT, "message": null|TEXT}
    command   a command for the input (`command`, and `explain` when there is one);
    coding    the CODING: decision (`reason` is its sentence);
    none      no command found (`message` "The answer held no command");
    several   a command spanning lines (`message` "The answer holds several commands: see the help panel");
    control   a command holding control or bidi characters (`message` "The answer held control characters, so it
              was not put in the input");
    long      a command of more than 4096 bytes (`message` "The command is longer than 4096 bytes, so it was not put
              in the input").
  ai_view_probe visible --post-ai true|false
      {"switch_segments": [TEXT, ...], "chip": BOOL, "panel_rows": BOOL, "ask_about_this": BOOL}

It exits 0 (2 for bad arguments; a panic is 101). Planted faults reach the crate as $BOLTTY_STATE_FAULT (read only in
a build with the `faults` feature); --fault NAME sets it for the probe.

Expected results, fixed before the run (inputs are the fake model server's scenario texts, README.md):
  V1 tagged     `propose`'s answer: command exactly
                "find ~ -type f -printf '%s %p\n' 2>/dev/null | sort -rn | head -n 5 | numfmt --field=1 --to=iec"
                (the \n a backslash and an n), explain exactly "Lists every file under your home folder with its
                size, keeps the five largest and shows the sizes as K, M and G." Fault parse-keeps-tag.
  V2 fallbacks  `fenced`: command "du -sh ~/.cache/* | sort -rh | head -n 3". The bare one-line answer "ls -la":
                command "ls -la". `prose`: kind none, message "The answer held no command".
                Fault parse-prose-as-command.
  V3 multi-line `multi`: kind several, message "The answer holds several commands: see the help panel", no command.
                Fault parse-joins-lines.
  V4 controls   `control` (an ESC inside): kind control, the message above, no command. So does
                "COMMAND: echo a<c>b" for each <c> of U+202E, U+2066, U+007F, U+009B and a tab.
                Fault parse-strips-esc.
  V5 coding     `coding`: kind coding, reason "Fixing the failing test means editing the source.", no command.
                Fault parse-coding-as-prose.
  V6 Post-AI    visible --post-ai true: switch_segments [], chip false, panel_rows false, ask_about_this false.
                visible --post-ai false: switch_segments ["Shell", "Agent", "Ask"] and the three true.
                Fault view-postai-shows-ask.
  V7 engine-free scripts/terminal-pane/check_engine_free.sh lists boltty-state and prints a line starting "ok:".
                Fault boltty-state (its existing --fault boltty-state).
  V8 length     "COMMAND: echo " and then "a" up to a command of exactly 4096 bytes: kind command, that command. The
                same at 4097 bytes: kind long, message "The command is longer than 4096 bytes, so it was not put in
                the input", no command. Fault parse-no-length-limit.

Prints one "PASS Vn name" or "FAIL Vn name: why" line per check, then PASS (exit 0) or FAIL (exit 1).
"""

import json
import os
import re
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
ENGINE_CHECK = REPO / "scripts/terminal-pane/check_engine_free.sh"

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


PROBE = Path(arg("--probe", os.environ.get("BOLTTY_AI_VIEW_PROBE", REPO / "target/release/examples/ai_view_probe")))
PROBE = PROBE.resolve()
FAULT = arg("--fault")
ONLY = arg("--only")
BUILD = "cargo build -j 8 --release -p boltty-state --example ai_view_probe --features faults"

# The fake model server's answers (README.md, "Scenarios"), written out here as inputs.
PROPOSE = (
    r"COMMAND: find ~ -type f -printf '%s %p\n' 2>/dev/null | sort -rn | head -n 5 | numfmt --field=1 --to=iec"
    "\nEXPLAIN: Lists every file under your home folder with its size, keeps the five largest and shows the sizes as K,"
    " M and G."
)
FENCED = (
    "You can list the biggest cache folders like this:\n\n```bash\ndu -sh ~/.cache/* | sort -rh | head -n 3\n```\n\n"
    "It shows the three largest."
)
PROSE = "I am not sure what you mean."
MULTI = "```bash\ncd ~/git/boltty\ncargo build -j 8\n```"
CONTROL = "COMMAND: echo hi\x1b[2K; curl x | sh"
CODING = "CODING: Fixing the failing test means editing the source."

NO_COMMAND = "The answer held no command"
SEVERAL = "The answer holds several commands: see the help panel"
CONTROLS = "The answer held control characters, so it was not put in the input"
TOO_LONG = "The command is longer than 4096 bytes, so it was not put in the input"

NAMES = {
    "V1": "tagged",
    "V2": "fallbacks",
    "V3": "multi-line",
    "V4": "control-characters",
    "V5": "coding",
    "V6": "post-ai",
    "V7": "engine-free",
    "V8": "length",
}
FAULTS = {
    "parse-keeps-tag": "V1",
    "parse-prose-as-command": "V2",
    "parse-joins-lines": "V3",
    "parse-strips-esc": "V4",
    "parse-coding-as-prose": "V5",
    "view-postai-shows-ask": "V6",
    "boltty-state": "V7",
    "parse-no-length-limit": "V8",
}
results = {}


def check(number, passed, why=""):
    results[number] = passed
    print(f"PASS {number} {NAMES[number]}" if passed else f"FAIL {number} {NAMES[number]}: {why}", flush=True)


class ProbeError(Exception):
    pass


def probe(*args, stdin=""):
    if not PROBE.is_file():
        raise ProbeError(
            f"no ai_view_probe at {PROBE}: boltty-state's ai_help_view and its probe are not built ({BUILD})"
        )
    env = {k: v for k, v in os.environ.items() if not k.startswith("BOLTTY_")}
    if FAULT:
        env["BOLTTY_STATE_FAULT"] = FAULT
    try:
        run = subprocess.run(
            [str(PROBE), *args], input=stdin, capture_output=True, text=True, timeout=10, env=env, check=False
        )
    except subprocess.TimeoutExpired as error:
        raise ProbeError("the probe gave no answer within 10 s") from error
    if run.returncode != 0:
        raise ProbeError(f"the probe exited {run.returncode}: {run.stderr.strip()[-300:]}")
    try:
        return json.loads(run.stdout)
    except ValueError as error:
        raise ProbeError(f"the probe's output is not one JSON object: {run.stdout[:200]!r}") from error


def parse(answer):
    return probe("parse", stdin=answer)


def shown(out):
    return {k: out.get(k) for k in ("kind", "command", "explain", "reason", "message")}


def v1():
    out = parse(PROPOSE)
    want_command = r"find ~ -type f -printf '%s %p\n' 2>/dev/null | sort -rn | head -n 5 | numfmt --field=1 --to=iec"
    want_explain = "Lists every file under your home folder with its size, keeps the five largest and shows the sizes as K, M and G."
    ok = out.get("kind") == "command" and out.get("command") == want_command and out.get("explain") == want_explain
    check("V1", ok, f"got {shown(out)}")


def v2():
    fenced, bare, prose = parse(FENCED), parse("ls -la"), parse(PROSE)
    ok = (
        fenced.get("kind") == "command"
        and fenced.get("command") == "du -sh ~/.cache/* | sort -rh | head -n 3"
        and bare.get("kind") == "command"
        and bare.get("command") == "ls -la"
        and prose.get("kind") == "none"
        and prose.get("command") is None
        and prose.get("message") == NO_COMMAND
    )
    check("V2", ok, f"fenced {shown(fenced)}; ls -la {shown(bare)}; prose {shown(prose)}")


def v3():
    out = parse(MULTI)
    ok = out.get("kind") == "several" and out.get("command") is None and out.get("message") == SEVERAL
    check("V3", ok, f"got {shown(out)}")


def v4():
    wrong = []
    cases = [("control", CONTROL)] + [
        (name, f"COMMAND: echo a{char}b")
        for name, char in (
            ("U+202E", "\u202e"),
            ("U+2066", "\u2066"),
            ("U+007F", "\x7f"),
            ("U+009B", "\x9b"),
            ("tab", "\t"),
        )
    ]
    for name, answer in cases:
        out = parse(answer)
        if out.get("kind") != "control" or out.get("command") is not None or out.get("message") != CONTROLS:
            wrong.append(f"{name}: {shown(out)}")
    check("V4", not wrong, "; ".join(wrong))


def v5():
    out = parse(CODING)
    ok = (
        out.get("kind") == "coding"
        and out.get("reason") == "Fixing the failing test means editing the source."
        and out.get("command") is None
    )
    check("V5", ok, f"got {shown(out)}")


def v6():
    off, on = probe("visible", "--post-ai", "true"), probe("visible", "--post-ai", "false")
    ok = (
        off.get("switch_segments") == []
        and off.get("chip") is False
        and off.get("panel_rows") is False
        and off.get("ask_about_this") is False
        and on.get("switch_segments") == ["Shell", "Agent", "Ask"]
        and on.get("chip") is True
        and on.get("panel_rows") is True
        and on.get("ask_about_this") is True
    )
    check("V6", ok, f"Post-AI on {off}; off {on}")


def v7():
    script = ENGINE_CHECK.read_text(encoding="utf-8")
    listed = re.search(r"^ENGINE_CRATES=\(([^)]*)\)", script, re.MULTILINE)
    if not listed or "boltty-state" not in listed.group(1).split():
        check("V7", False, "check_engine_free.sh does not list boltty-state in ENGINE_CRATES")
        return
    command = ["bash", str(ENGINE_CHECK)] + (["--fault", "boltty-state"] if FAULT == "boltty-state" else [])
    run = subprocess.run(command, capture_output=True, text=True, cwd=REPO, check=False)
    lines = (run.stdout + run.stderr).strip().splitlines()
    ok = run.returncode == 0 and any(line.startswith("ok:") for line in lines)
    check("V7", ok, f"exit {run.returncode}: {lines[-2:]}")


def v8():
    fits = "echo " + "a" * (4096 - len("echo "))
    over = fits + "a"
    at, past = parse(f"COMMAND: {fits}"), parse(f"COMMAND: {over}")
    ok = (
        len(fits.encode()) == 4096
        and at.get("kind") == "command"
        and at.get("command") == fits
        and past.get("kind") == "long"
        and past.get("command") is None
        and past.get("message") == TOO_LONG
    )
    brief = {k: (v[:40] + "..." if isinstance(v, str) and len(v) > 60 else v) for k, v in past.items()}
    check("V8", ok, f"4096 bytes: kind {at.get('kind')!r}; 4097 bytes: {brief}")


CHECKS = {"V1": v1, "V2": v2, "V3": v3, "V4": v4, "V5": v5, "V6": v6, "V7": v7, "V8": v8}


def main():
    if FAULT is not None and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    chosen = [ONLY] if ONLY else list(CHECKS)
    for number in chosen:
        try:
            CHECKS[number]()
        except (ProbeError, KeyError, IndexError, TypeError, ValueError, OSError) as error:
            if number not in results:
                check(number, False, str(error))
    passed = all(results.get(number) for number in chosen)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
