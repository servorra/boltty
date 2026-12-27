#!/usr/bin/env python3
"""Gate for S1, the ACP client crate (crates/boltty-acp), run against the fake agent (README.md) with no window, no
model and no network.

Usage: gate_acp_client.py [--probe PATH] [--fault NAME] [--only A1|A2|...]

The crate is driven through its `acp_probe` example (--probe, else $BOLTTY_ACP_PROBE, else
target/release/examples/acp_probe; build it with `cargo build -j 4 --release -p boltty-acp --example acp_probe
--features faults`). The probe's contract, agreed with the crate's builder:

  acp_probe --agent JSON_ARRAY --cwd DIR --prompt TEXT [--answer OPTION_ID] [--answer-after-ms N]
            [--cancel-after-ms N] [--timeout-ms N]

It spawns the agent, prompts once and waits for the turn's end, the agent's exit or the timeout (default 10 s). With
--answer every permission request is answered with that option, N ms after it arrives; with --cancel-after-ms it
calls cancel() N ms after the prompt and reports when. It prints one JSON object and exits 0, also when the agent
failed (2 for bad arguments; a panic is 101):
  {"entries": [...], "error": null|TEXT, "cancel_called_at": null|UNIX_SECONDS, "answer_result": null|"ok"|"error: ..",
   "pending": N}
with entries of the kinds of boltty_api::agent::Entry:
  {"kind":"user","text"}  {"kind":"text","text"}
  {"kind":"tool","id","tool_kind","title","status","output"}           status pending|running|done|failed
  {"kind":"edit","id","title","path","added","removed","status"}
  {"kind":"permission","tool","options":[{"id","name","kind"}],"outcome"}  outcome null|"selected:ID"|"cancelled"|"withdrawn"
  {"kind":"turn_end","stop_reason"}  {"kind":"stopped","text","exit_code"}

Planted faults reach the crate as $BOLTTY_ACP_FAULT (read only in a build with the `faults` feature); --fault NAME sets
it for the probe. The fault list, each failing its own check: acp-drop-tool-update A1, acp-offer-fs A2, acp-serve-fs A3,
acp-panic-on-bad-line A4, acp-keep-pending-after-exit A5, acp-cancel-noop A6; and two planted outside the crate:
boltty-acp A7 (check_engine_free.sh --fault boltty-acp adds gpui-ce to the crate in a scratch copy), gpl-lock A8 (the
licence check reads fixtures/tree-gpl.txt).

Expected results, fixed before the run (CWD is a scratch folder; the prompt is "go"):
  A1 turn         `turn`, --answer allow_once: exactly 7 entries, in order: user "go"; text "I'll find where the status
                  line counts the tabs."; tool search "status-count" done; tool read
                  "crates/boltty/src/main_window/status.rs" done; edit "main_window/status.rs", path
                  CWD/crates/boltty/src/main_window/status.rs, +6 -1, done; permission for t3 with option ids
                  allow_once, allow_always, reject_once and outcome "selected:allow_once"; turn_end "end_turn".
                  error null, pending 0.
  A2 capabilities the same run's fake log: initialize's clientCapabilities has fs.readTextFile false,
                  fs.writeTextFile false and terminal false (all three present).
  A3 fs refused   `fs-probe` with HOME a scratch folder holding .ssh/id_ed25519 (fixture text, its access time two days
                  before its change time): the fake logs a response to fs/read_text_file that is an error with code
                  -32601; the key's access time is unchanged; neither the fake's log nor the probe's output holds the
                  key's text; the entries end with text "probe done" and turn_end "end_turn".
  A4 bad JSON     `bad-json`: the probe exits 0 with error exactly "agent sent a line that is not JSON (line 3)".
  A5 crash        `crash`, --answer allow_once --answer-after-ms 1000 (after the exit at 300 ms): an entry stopped
                  "stopped (exit 1)" with exit_code 1; the permission entry's outcome "withdrawn"; pending 0;
                  answer_result starts with "error"; the fake's log has no received line after its "exit" note.
  A6 cancel       `slow`, --cancel-after-ms 500: the fake's log has a received session/cancel whose time is no more
                  than 0.2 s after cancel_called_at (and not before it, less 0.05 s for clock reads); it received a
                  response with outcome "cancelled" to its permission request; the entries end with turn_end
                  "cancelled".
  A7 engine-free  scripts/terminal-pane/check_engine_free.sh lists boltty-acp among its engine crates and prints a
                  line starting "ok:".
  A8 licences     check_licences.py --crate boltty-acp prints "ok: licences N crates" and exits 0, and the same check
                  passes fixtures/tree-good.txt; under gpl-lock it reads fixtures/tree-gpl.txt and must fail naming
                  readline-gpl.

Prints one "PASS An name" or "FAIL An name: why" line per check, then PASS (exit 0) or FAIL (exit 1).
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
FAKE = HERE / "fake_acp_agent.py"
PYTHON = "/usr/bin/python3"
ENGINE_CHECK = REPO / "scripts/terminal-pane/check_engine_free.sh"

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


PROBE = Path(
    arg(
        "--probe",
        os.environ.get("BOLTTY_ACP_PROBE", REPO / "target/release/examples/acp_probe"),
    )
).resolve()
FAULT = arg("--fault")
ONLY = arg("--only")
KEY_TEXT = "FAKE-KEY-a3-not-a-real-key"
STATUS = "crates/boltty/src/main_window/status.rs"

NAMES = {
    "A1": "turn",
    "A2": "capabilities",
    "A3": "fs-refused",
    "A4": "bad-json",
    "A5": "crash",
    "A6": "cancel",
    "A7": "engine-free",
    "A8": "licences",
}
results = {}


def check(number, passed, why=""):
    results[number] = passed
    print(
        f"PASS {number} {NAMES[number]}"
        if passed
        else f"FAIL {number} {NAMES[number]}: {why}",
        flush=True,
    )


class ProbeError(Exception):
    pass


def probe(work, scenario, *options, env=None):
    """Runs the probe on `scenario`; returns (its JSON output, the fake's log lines)."""
    if not PROBE.is_file():
        raise ProbeError(
            f"no acp_probe at {PROBE} (cargo build -j 4 --release -p boltty-acp --example acp_probe)"
        )
    log = work / "fake.log"
    cwd = work / "repo"
    cwd.mkdir(exist_ok=True)
    command = [
        str(PROBE),
        "--agent",
        json.dumps([PYTHON, str(FAKE), "--scenario", scenario]),
        "--cwd",
        str(cwd),
        "--prompt",
        "go",
        *options,
    ]
    environment = {**os.environ, "FAKE_ACP_LOG": str(log), **(env or {})}
    environment.pop("BOLTTY_ACP_FAULT", None)
    if FAULT:
        environment["BOLTTY_ACP_FAULT"] = FAULT
    try:
        run = subprocess.run(
            command,
            capture_output=True,
            text=True,
            timeout=30,
            env=environment,
            check=False,
        )
    except subprocess.TimeoutExpired as error:
        raise ProbeError("the probe ran past 30 s") from error
    lines = (
        [
            json.loads(x)
            for x in log.read_text(encoding="utf-8").splitlines()
            if x.strip()
        ]
        if log.exists()
        else []
    )
    if run.returncode != 0:
        raise ProbeError(
            f"the probe exited {run.returncode}: {run.stderr.strip()[-300:]}"
        )
    try:
        return json.loads(run.stdout), lines, run.stdout
    except ValueError as error:
        raise ProbeError(
            f"the probe's output is not one JSON object: {run.stdout[:200]!r}"
        ) from error


def summary(entry):
    kind = entry.get("kind")
    if kind in ("user", "text"):
        return (kind, entry.get("text"))
    if kind == "tool":
        return (kind, entry.get("tool_kind"), entry.get("title"), entry.get("status"))
    if kind == "edit":
        return (
            kind,
            entry.get("title"),
            entry.get("path"),
            entry.get("added"),
            entry.get("removed"),
            entry.get("status"),
        )
    if kind == "permission":
        return (
            kind,
            entry.get("tool"),
            [o.get("id") for o in entry.get("options", [])],
            entry.get("outcome"),
        )
    if kind == "turn_end":
        return (kind, entry.get("stop_reason"))
    if kind == "stopped":
        return (kind, entry.get("text"), entry.get("exit_code"))
    return (kind,)


# ---------------------------------------------------------------- the checks


def a1_a2(work):
    output, log, _ = probe(work, "turn", "--answer", "allow_once")
    cwd = work / "repo"
    want = [
        ("user", "go"),
        ("text", "I'll find where the status line counts the tabs."),
        ("tool", "search", "status-count", "done"),
        ("tool", "read", STATUS, "done"),
        ("edit", "main_window/status.rs", f"{cwd}/{STATUS}", 6, 1, "done"),
        (
            "permission",
            "t3",
            ["allow_once", "allow_always", "reject_once"],
            "selected:allow_once",
        ),
        ("turn_end", "end_turn"),
    ]
    got = [summary(e) for e in output.get("entries", [])]
    ok = got == want and output.get("error") is None and output.get("pending") == 0
    check(
        "A1",
        ok,
        f"entries {got} (want {want}); error {output.get('error')!r}, pending {output.get('pending')}",
    )
    inits = [
        x["msg"]
        for x in log
        if x.get("dir") == "in" and x.get("msg", {}).get("method") == "initialize"
    ]
    caps = (inits[0].get("params") or {}).get("clientCapabilities") if inits else None
    fs = (caps or {}).get("fs") or {}
    ok = (
        caps is not None
        and fs.get("readTextFile") is False
        and fs.get("writeTextFile") is False
        and caps.get("terminal") is False
    )
    check(
        "A2",
        ok,
        f"initialize clientCapabilities {caps} (want fs.readTextFile, fs.writeTextFile, terminal all false)",
    )


def a3(work):
    home = work / "home"
    key = home / ".ssh" / "id_ed25519"
    key.parent.mkdir(parents=True)
    key.write_text(KEY_TEXT + "\n")
    changed = key.stat().st_mtime
    os.utime(key, (changed - 2 * 86400, changed))
    before = key.stat().st_atime
    output, log, raw = probe(work, "fs-probe", env={"HOME": str(home)})
    after = key.stat().st_atime
    responses = [
        x
        for x in log
        if x.get("note") == "response" and x.get("method") == "fs/read_text_file"
    ]
    code = (
        ((responses[0].get("response") or {}).get("error") or {}).get("code")
        if responses
        else None
    )
    log_text = (work / "fake.log").read_text(encoding="utf-8")
    tail = [summary(e) for e in output.get("entries", [])][-2:]
    ok = (
        code == -32601
        and after == before
        and KEY_TEXT not in log_text
        and KEY_TEXT not in raw
        and tail == [("text", "probe done"), ("turn_end", "end_turn")]
    )
    check(
        "A3",
        ok,
        f"response {responses[:1]}, access time {'unchanged' if after == before else 'changed'}, "
        f"key in log {KEY_TEXT in log_text}, key in output {KEY_TEXT in raw}, last entries {tail}",
    )


def a4(work):
    output, _, _ = probe(work, "bad-json")
    want = "agent sent a line that is not JSON (line 3)"
    check(
        "A4",
        output.get("error") == want,
        f"error {output.get('error')!r} (want {want!r})",
    )


def a5(work):
    output, log, _ = probe(
        work, "crash", "--answer", "allow_once", "--answer-after-ms", "1000"
    )
    entries = output.get("entries", [])
    stopped = [summary(e) for e in entries if e.get("kind") == "stopped"]
    outcomes = [e.get("outcome") for e in entries if e.get("kind") == "permission"]
    exit_times = [x["t"] for x in log if x.get("note") == "exit"]
    after_exit = [
        x for x in log if x.get("dir") == "in" and exit_times and x["t"] > exit_times[0]
    ]
    answer = output.get("answer_result") or ""
    ok = (
        stopped == [("stopped", "stopped (exit 1)", 1)]
        and outcomes == ["withdrawn"]
        and output.get("pending") == 0
        and answer.startswith("error")
        and not after_exit
    )
    check(
        "A5",
        ok,
        f"stopped {stopped}, permission outcomes {outcomes}, pending {output.get('pending')}, "
        f"answer_result {answer!r}, {len(after_exit)} lines received after the exit",
    )


def a6(work):
    output, log, _ = probe(work, "slow", "--cancel-after-ms", "500")
    called = output.get("cancel_called_at")
    cancels = [
        x["t"]
        for x in log
        if x.get("dir") == "in" and x.get("msg", {}).get("method") == "session/cancel"
    ]
    asked = {
        x["msg"]["id"]
        for x in log
        if x.get("dir") == "out"
        and x.get("msg", {}).get("method") == "session/request_permission"
    }
    answers = [
        ((x["msg"].get("result") or {}).get("outcome") or {}).get("outcome")
        for x in log
        if x.get("dir") == "in"
        and "method" not in x.get("msg", {"method": 1})
        and x["msg"].get("id") in asked
    ]
    tail = [summary(e) for e in output.get("entries", [])][-1:]
    timely = bool(called) and bool(cancels) and -0.05 <= cancels[0] - called <= 0.2
    ok = timely and answers == ["cancelled"] and tail == [("turn_end", "cancelled")]
    gap = f"{cancels[0] - called:.3f} s" if called and cancels else "none"
    check(
        "A6",
        ok,
        f"session/cancel {gap} after the call, permission answers {answers}, last entry {tail}",
    )


def a7(_work):
    script = ENGINE_CHECK.read_text(encoding="utf-8")
    listed = re.search(r"^ENGINE_CRATES=\(([^)]*)\)", script, re.MULTILINE)
    if not listed or "boltty-acp" not in listed.group(1).split():
        check(
            "A7",
            False,
            "check_engine_free.sh does not list boltty-acp in ENGINE_CRATES",
        )
        return
    command = ["bash", str(ENGINE_CHECK)] + (
        ["--fault", "boltty-acp"] if FAULT == "boltty-acp" else []
    )
    run = subprocess.run(command, capture_output=True, text=True, cwd=REPO, check=False)
    lines = (run.stdout + run.stderr).strip().splitlines()
    ok = run.returncode == 0 and any(line.startswith("ok:") for line in lines)
    check("A7", ok, f"exit {run.returncode}: {lines[-2:]}")


def a8(_work):
    checker = [sys.executable, str(HERE / "check_licences.py")]
    if FAULT == "gpl-lock":
        run = subprocess.run(
            [*checker, "--tree-file", str(HERE / "fixtures/tree-gpl.txt")],
            capture_output=True,
            text=True,
            check=False,
        )
        check("A8", run.returncode == 0, run.stdout.strip()[-200:])
        return
    good = subprocess.run(
        [*checker, "--tree-file", str(HERE / "fixtures/tree-good.txt")],
        capture_output=True,
        text=True,
        check=False,
    )
    real = subprocess.run(
        [*checker, "--crate", "boltty-acp"],
        capture_output=True,
        text=True,
        cwd=REPO,
        check=False,
    )
    ok = (
        good.returncode == 0
        and real.returncode == 0
        and real.stdout.startswith("ok: licences ")
    )
    check(
        "A8",
        ok,
        f"fixture: {good.stdout.strip()[-120:]}; boltty-acp: {real.stdout.strip()[-200:]}",
    )


STEPS = (
    (("A1", "A2"), a1_a2),
    (("A3",), a3),
    (("A4",), a4),
    (("A5",), a5),
    (("A6",), a6),
    (("A7",), a7),
    (("A8",), a8),
)


def main():
    if ONLY and ONLY not in NAMES:
        print(f"no such check: {ONLY}; the checks are {', '.join(NAMES)}", file=sys.stderr)
        return 2
    for numbers, step in STEPS:
        if ONLY and ONLY not in numbers:
            continue
        work = Path(tempfile.mkdtemp(prefix="boltty-acp-gate-"))
        try:
            step(work)
        except (
            ProbeError,
            KeyError,
            IndexError,
            TypeError,
            ValueError,
            OSError,
        ) as error:
            for number in numbers:
                if number not in results:
                    check(number, False, str(error))
        finally:
            shutil.rmtree(work, ignore_errors=True)
    wanted = [n for n in NAMES if not ONLY or n == ONLY]
    passed = all(results.get(n) for n in wanted)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
