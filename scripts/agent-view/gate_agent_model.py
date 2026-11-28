#!/usr/bin/env python3
"""Gate for the agent view's model in boltty-state (`agent_view`): transcript entries to the rows the window draws,
with no window and no agent.

Usage: gate_agent_model.py [--model PATH] [--fault NAME] [--only V1|V2|...]

The model is reached through a small adapter, an example of the boltty-state crate:

    cargo build -j 8 --release -p boltty-state --example agent_view_dump
    target/release/examples/agent_view_dump [--post-ai]   (--model PATH names another)

It reads a JSON array of `boltty_api::agent::Entry` (its serde wire form, `"kind"` tagged) on stdin, builds the view
with `AgentView::from_entries`, and writes one JSON object to stdout: the view's `visible(post_ai)`, with
`--post-ai` for `visible(true)`, else `visible(false)`. Exit 0; a bad input exits 2 with the reason on stderr.

    {"strip": true|false, "prompt": "<the prompt box's text>" | null (no prompt box), "rows": [ROW, ...]}

Every ROW has "kind" and the fields below (more are allowed and ignored). Every string is the display text of the
entry's string (see V3), so the window draws it as it is.

    you    {"kind": "you", "text"}                         a User entry
    say    {"kind": "say", "text"}                         a Text entry
    tool   {"kind": "tool", "id", "title", "open", "output"}
                                                           a Tool entry; "open" true while the block is open
    edit   {"kind": "edit", "id", "title", "path", "added", "removed", "lines", "more"}
                                                           an Edit entry; "lines" the diff lines shown, "more" the
                                                           text of the row that shows the rest, or null
    ask    {"kind": "ask", "id", "title", "options": [{"id", "label"}, ...]}
                                                           a Permission entry
A TurnEnd entry draws no row of its own. Stopped rows are S4's (B9) and not checked here.

Display text, one rule for every string that reaches a row: ESC is U+241B and BEL U+2407; every other byte below 0x20
except the newline is its control picture, U+2400 plus the byte (CR U+240D, BS U+2408, NUL U+2400); a CR right before
a newline goes (CRLF is a plain line break); a tab becomes spaces to the next column that is a multiple of 8, columns
counted in characters from the start of its line, a diff line's sign included (as `diff` output reads in a terminal).
So an OSC 52 or any other escape sequence shows as text and is never acted on.

A diff longer than 200 lines shows its first 200 and "more" says "Show N more lines", N grouped in threes from the
right with a no-break space U+00A0 ("4 800"). Boltty groups no other number, so there is no house style to follow;
U+00A0 is in both bundled fonts (Inter for the interface, JetBrains Mono for the diff card; Mono has no U+202F, the
narrow one, which would fall back to another font) and never lets a number break across two lines. A diff of exactly
200 lines shows them all and "more" is null.

Expected results, fixed before the run:
  V1 rows        the turn of the fake agent's `turn` scenario as the server reports it: User, Text, Tool (search),
                 Tool (read), Edit (+6 -1), Permission (3 options, waiting), TurnEnd. The rows are exactly
                 you, say, tool, tool, edit, ask with the texts, ids, counts, diff lines and options of the
                 entries; both tool rows have "open" false; "more" is null; "strip" is true and "prompt" is "" (the
                 prompt box shows, empty).
  V2 big diff    Edits of 200, 1 200 and 5 000 lines ("+line 1" ... ): 200 shows all 200 lines and "more" null;
                 1 200 shows lines "+line 1" to "+line 200" and "Show 1 000 more lines"; 5 000 shows "+line 1" to
                 "+line 200" and "Show 4 800 more lines" (spaces in N are U+00A0).
  V3 ANSI        Entries whose user text, agent text, tool title and output, edit title, path and diff line,
                 permission title and option label hold ESC, OSC 52, BEL, CR, CRLF, BS, NUL and tabs: each display
                 string is exactly the one in CONTROL_CASES, and no string anywhere in the output holds a character
                 below 0x20 other than a newline.
  V4 Post-AI     V1's entries with --post-ai: "rows" is [], "prompt" null and "strip" false.
  V5 engine-free scripts/terminal-pane/check_engine_free.sh prints "ok: engine-free" and no FAIL line: boltty-state,
                 and so the model, still builds without gpui.

Prints one "PASS Vn name" or "FAIL Vn name: why" line per check, then PASS (exit 0) or FAIL (exit 1).

Planted faults (--fault NAME). The four view faults are passed to the adapter in BOLTTY_AGENT_VIEW_FAULT, which the
model reads where the fault applies (the crate's pattern, as BOLTTY_THEME_FAULT):
  view-tools-open         tool rows start open                      -> V1 fails
  view-diff-uncut         no 200-line cut                           -> V2 fails
  view-raw-control-bytes  display text keeps control bytes          -> V3 fails
  view-postai-rows        visible(true) still gives the rows        -> V4 fails
  engine-gpui             V5 runs check_engine_free.sh --fault boltty-state (gpui added to a scratch copy of
                          boltty-state)                             -> V5 fails
"""

import json
import os
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


MODEL = Path(arg("--model", REPO / "target/release/examples/agent_view_dump"))
FAULT = arg("--fault")
ONLY = arg("--only")
VIEW_FAULTS = ("view-tools-open", "view-diff-uncut", "view-raw-control-bytes", "view-postai-rows")
FAULTS = (*VIEW_FAULTS, "engine-gpui")
BUILD = "cargo build -j 8 --release -p boltty-state --example agent_view_dump"
ENGINE_CHECK = REPO / "scripts/terminal-pane/check_engine_free.sh"
NBSP = " "

NAMES = {"V1": "rows", "V2": "big-diff", "V3": "ansi", "V4": "post-ai", "V5": "engine-free"}

# ---------------------------------------------------------------- the entries

CWD = "/work/boltty"
STATUS_RS = f"{CWD}/crates/boltty-gpui/src/main_window/status.rs"
# The edit of the mockup's turn as unified diff lines: one context line each side, 1 removed, 6 added.
TURN_DIFF = [
    "@@ -88,3 +88,8 @@",
    "     let tabs = self.tabs.len();",
    '-    let count = format!("{tabs}");',
    "+    let waiting = self.panes_needing_you(cx);",
    "+    let count = if waiting == 0 {",
    '+        format!("{tabs}")',
    "+    } else {",
    '+        format!("{tabs} · {waiting} need you")',
    "+    };",
    "     row.child(text(count))",
]
TURN_OPTIONS = [
    {"id": "allow_once", "kind": "allow_once", "label": "Accept"},
    {"id": "allow_always", "kind": "allow_always", "label": "Always accept edits"},
    {"id": "reject_once", "kind": "reject_once", "label": "Reject"},
]
TURN = [
    {"kind": "user", "text": "Show how many panes need you in the status line, next to the tab count, and add a test."},
    {"kind": "text", "text": "I'll find where the status line counts the tabs."},
    {
        "kind": "tool",
        "id": "t1",
        "tool": "search",
        "title": "status-count",
        "status": "completed",
        "output": "crates/boltty-gpui/src/main_window/status.rs\ncrates/boltty-gpui/src/main_window/tabs.rs\n"
        "crates/boltty-state/src/status.rs\n",
    },
    {
        "kind": "tool",
        "id": "t2",
        "tool": "read",
        "title": "crates/boltty-gpui/src/main_window/status.rs",
        "status": "completed",
        "output": "lines 1 to 140",
    },
    {
        "kind": "edit",
        "id": "t3",
        "title": "main_window/status.rs",
        "status": "in_progress",
        "path": STATUS_RS,
        "added": 6,
        "removed": 1,
        "diff": TURN_DIFF,
    },
    {
        "kind": "permission",
        "id": "p1",
        "title": "Edit main_window/status.rs",
        "options": TURN_OPTIONS,
        "state": {"state": "waiting"},
    },
    {"kind": "turn_end", "stop_reason": "end_turn"},
]
TURN_ROWS = [
    {"kind": "you", "text": TURN[0]["text"]},
    {"kind": "say", "text": TURN[1]["text"]},
    {"kind": "tool", "id": "t1", "title": "status-count", "open": False, "output": TURN[2]["output"]},
    {"kind": "tool", "id": "t2", "title": TURN[3]["title"], "open": False, "output": "lines 1 to 140"},
    {
        "kind": "edit",
        "id": "t3",
        "title": "main_window/status.rs",
        "path": STATUS_RS,
        "added": 6,
        "removed": 1,
        "lines": TURN_DIFF,
        "more": None,
    },
    {
        "kind": "ask",
        "id": "p1",
        "title": "Edit main_window/status.rs",
        "options": [{"id": o["id"], "label": o["label"]} for o in TURN_OPTIONS],
    },
]


def big_edit(count):
    return {
        "kind": "edit",
        "id": f"big{count}",
        "title": "big.txt",
        "status": "completed",
        "path": f"{CWD}/big.txt",
        "added": count,
        "removed": 0,
        "diff": [f"+line {n}" for n in range(1, count + 1)],
    }


# (field path in the rows, raw text, display text). Field paths are (row index, key) or (row index, key, index, key).
ESC, BEL = "\x1b", "\x07"
CONTROL_ENTRIES = [
    {"kind": "user", "text": f"you {ESC}[5mblink{ESC}[0m"},
    {"kind": "text", "text": f"plain {ESC}[31mred{ESC}[0m bell{BEL} end"},
    {
        "kind": "tool",
        "id": "c1",
        "tool": "execute",
        "title": f"Ran {ESC}[1mbold{ESC}[0m",
        "status": "completed",
        "output": f"copy {ESC}]52;c;aGVsbG8={BEL} done\r\nnext\tcol\rback\x08\x00z\nabcdefgh\tx",
    },
    {
        "kind": "edit",
        "id": "c2",
        "title": f"Edit {ESC}[2Jx",
        "status": "completed",
        "path": f"{CWD}/{ESC}]0;title{BEL}.rs",
        "added": 2,
        "removed": 0,
        "diff": [f"+{ESC}]52;c;eA=={BEL}", "+\tx"],
    },
    {
        "kind": "permission",
        "id": "c3",
        "title": f"rm {ESC}[2J",
        "options": [{"id": "ok", "kind": "allow_once", "label": f"Allow{BEL} once"}],
        "state": {"state": "waiting"},
    },
]
CONTROL_CASES = [
    ((0, "text"), "you ␛[5mblink␛[0m"),
    ((1, "text"), "plain ␛[31mred␛[0m bell␇ end"),
    ((2, "title"), "Ran ␛[1mbold␛[0m"),
    ((2, "output"), "copy ␛]52;c;aGVsbG8=␇ done\nnext    col␍back␈␀z\nabcdefgh        x"),
    ((3, "title"), "Edit ␛[2Jx"),
    ((3, "path"), f"{CWD}/␛]0;title␇.rs"),
    ((3, "lines", 0), "+␛]52;c;eA==␇"),
    ((3, "lines", 1), "+       x"),
    ((4, "title"), "rm ␛[2J"),
    ((4, "options", 0, "label"), "Allow␇ once"),
]

# ---------------------------------------------------------------- running the model

results = {}


def check(number, passed, why=""):
    results[number] = passed
    name = NAMES[number]
    print(f"PASS {number} {name}" if passed else f"FAIL {number} {name}: {why}", flush=True)


class Unavailable(Exception):
    pass


def view(entries, post_ai=False):
    """The adapter's JSON for `entries`, or Unavailable with the reason."""
    if not MODEL.is_file():
        raise Unavailable(f"no model adapter at {MODEL} (build it with `{BUILD}`)")
    env = {k: v for k, v in os.environ.items() if k != "BOLTTY_AGENT_VIEW_FAULT"}
    if FAULT in VIEW_FAULTS:
        env["BOLTTY_AGENT_VIEW_FAULT"] = FAULT
    try:
        done = subprocess.run(
            [str(MODEL), *(["--post-ai"] if post_ai else [])],
            input=json.dumps(entries),
            capture_output=True,
            text=True,
            env=env,
            timeout=20,
            check=False,
        )
    except (OSError, subprocess.TimeoutExpired) as error:
        raise Unavailable(f"the adapter did not run: {error}") from error
    if done.returncode != 0:
        raise Unavailable(f"the adapter exited {done.returncode}: {done.stderr.strip()[-300:]}")
    try:
        reply = json.loads(done.stdout)
    except json.JSONDecodeError as error:
        raise Unavailable(f"the adapter's output is not JSON ({error}): {done.stdout[:200]!r}") from error
    if not isinstance(reply, dict) or not isinstance(reply.get("rows"), list):
        raise Unavailable(f"the adapter's output has no rows list: {done.stdout[:200]!r}")
    return reply


def differences(got, want, where):
    """Every way `got` differs from `want`, keys of `want` only (extra keys in `got` are allowed)."""
    if isinstance(want, dict):
        if not isinstance(got, dict):
            return [f"{where}: {got!r}, want an object"]
        out = []
        for key, value in want.items():
            if key not in got:
                out.append(f"{where}.{key} missing")
            else:
                out += differences(got[key], value, f"{where}.{key}")
        return out
    if isinstance(want, list):
        if not isinstance(got, list) or len(got) != len(want):
            return [f"{where}: {short(got)}, want {len(want)} items {short(want)}"]
        return [d for i, (g, w) in enumerate(zip(got, want)) for d in differences(g, w, f"{where}[{i}]")]
    if got != want or type(got) is not type(want):
        return [f"{where}: {got!r}, want {want!r}"]
    return []


def short(value):
    text = json.dumps(value, ensure_ascii=False)
    return text if len(text) <= 160 else text[:157] + "..."


def kinds(reply):
    return [row.get("kind") for row in reply["rows"]]


# ---------------------------------------------------------------- the checks


def v1():
    reply = view(TURN)
    if kinds(reply) != [row["kind"] for row in TURN_ROWS]:
        check("V1", False, f"row kinds {kinds(reply)}, want {[row['kind'] for row in TURN_ROWS]}")
        return
    wrong = differences(reply, {"strip": True, "prompt": "", "rows": TURN_ROWS}, "view")
    check("V1", not wrong, "; ".join(wrong[:4]))


def v2():
    wrong = []
    for count, last, more in (
        (200, 200, None),
        (1200, 200, f"Show 1{NBSP}000 more lines"),
        (5000, 200, f"Show 4{NBSP}800 more lines"),
    ):
        reply = view([big_edit(count)])
        edits = [row for row in reply["rows"] if row.get("kind") == "edit"]
        if len(edits) != 1:
            wrong.append(f"{count} lines: {len(edits)} edit rows, want 1 (kinds {kinds(reply)})")
            continue
        want = {"added": count, "removed": 0, "lines": [f"+line {n}" for n in range(1, last + 1)], "more": more}
        wrong += differences(edits[0], want, f"{count}-line edit")
    check("V2", not wrong, "; ".join(wrong[:4]))


def strings(value, where="view"):
    """(where, string) for every string in the output."""
    if isinstance(value, str):
        yield where, value
    elif isinstance(value, dict):
        for key, item in value.items():
            yield from strings(item, f"{where}.{key}")
    elif isinstance(value, list):
        for index, item in enumerate(value):
            yield from strings(item, f"{where}[{index}]")


def v3():
    reply = view(CONTROL_ENTRIES)
    rows = reply["rows"]
    want_kinds = ["you", "say", "tool", "edit", "ask"]
    if kinds(reply) != want_kinds:
        check("V3", False, f"row kinds {kinds(reply)}, want {want_kinds}")
        return
    wrong = []
    for path, want in CONTROL_CASES:
        got = rows
        try:
            for step in path:
                got = got[step]
        except (KeyError, IndexError, TypeError):
            wrong.append(f"rows{list(path)} missing")
            continue
        if got != want:
            wrong.append(f"rows{list(path)} {got!r}, want {want!r}")
    for where, text in strings(reply):
        bad = sorted({f"U+{ord(c):04X}" for c in text if ord(c) < 0x20 and c != "\n"})
        if bad:
            wrong.append(f"{where} holds {', '.join(bad)}")
    check("V3", not wrong, "; ".join(wrong[:4]))


def v4():
    reply = view(TURN, post_ai=True)
    wrong = []
    if reply["rows"]:
        wrong.append(f"{len(reply['rows'])} rows, want 0 (kinds {kinds(reply)})")
    if reply.get("prompt", "missing") is not None:
        wrong.append(f"prompt {reply.get('prompt', 'missing')!r}, want null")
    if reply.get("strip") is not False:
        wrong.append(f"strip {reply.get('strip', 'missing')!r}, want false")
    check("V4", not wrong, "; ".join(wrong))


def v5():
    command = ["bash", str(ENGINE_CHECK), *(["--fault", "boltty-state"] if FAULT == "engine-gpui" else [])]
    done = subprocess.run(command, capture_output=True, text=True, timeout=600, check=False)
    lines = (done.stdout + done.stderr).splitlines()
    failed = [line for line in lines if line.startswith("FAIL")]
    ok = any(line.startswith("ok: engine-free") for line in lines)
    check("V5", ok and not failed, "; ".join(failed[:2]) or f"no ok line (exit {done.returncode}): {lines[-3:]}")


CHECKS = {"V1": v1, "V2": v2, "V3": v3, "V4": v4, "V5": v5}


def main():
    if FAULT is not None and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    chosen = [ONLY] if ONLY else list(CHECKS)
    for number in chosen:
        try:
            CHECKS[number]()
        except Unavailable as error:
            check(number, False, str(error))
        except (KeyError, IndexError, TypeError, AttributeError) as error:
            check(number, False, f"the output does not have the contract's shape: {error!r}")
    passed = all(results.get(number) for number in chosen)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
