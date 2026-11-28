#!/usr/bin/env python3
"""G0's own check: the fake ACP agent (fake_acp_agent.py) plays every scenario as README.md describes, checked through
a small test client (acp_client.py), with no window, no model and no network.

Usage: check_fake_agent.py [--fault NAME] [--only C1|C2|...]

--fault NAME runs the fake with $FAKE_ACP_FAULT=NAME; each fault must fail its own check (README.md, "Faults"):
log-drops-in C1, turn-short C2, diff-miscounted C3, ask-run-wrong-command C4, slow-fast C5, ignore-cancel C6,
flood-short C7, big-diff-4999 C8, ansi-clean C9, crash-exit-0 C10, bad-json-valid C11, fs-reads-itself C12,
echo-wrong C13.

Expected results, fixed before the run (the client offers no capabilities and refuses every request but permissions
with JSON-RPC error -32601):
  C1 log          `turn`, answered allow_once: the log holds, as "in" lines with a numeric time, initialize,
                  session/new, session/prompt and the permission response, in that order; "out" lines for every line
                  the fake sent; notes "start" first and "asked" with outcome selected allow_once.
  C2 turn         `turn`, answered allow_once: the updates and requests are, in order, agent_message_chunk;
                  tool_call t1 (search, title "status-count"); tool_call_update t1 completed; tool_call t2 (read);
                  tool_call_update t2 completed; tool_call t3 (edit) with one diff; session/request_permission for
                  t3 with option ids allow_once, allow_always, reject_once; tool_call_update t3 completed; then the
                  prompt's result {"stopReason": "end_turn"}.
  C3 diff         that diff's path is <cwd>/crates/boltty-gpui/src/main_window/status.rs and a line diff of its
                  oldText and newText counts +6 -1, with "+    let waiting = self.panes_needing_you(cx);" added.
  C4 ask-run      `ask-run`, answered allow_once: the permission's toolCall has rawInput.command exactly
                  "cargo test -j 8 -p boltty-gpui status_line", options allow_once "Allow once", allow_always "Always
                  allow cargo test", reject_once "Deny"; r1 then ends completed with output holding
                  "counts_panes_that_need_you ... ok"; stopReason end_turn.
  C5 slow         `slow`, its permission answered reject_once 4.5 s after it arrives: 200 agent_message_chunks
                  "chunk 1 " to "chunk 200 ", the first and last at least 3.6 s apart (199 gaps of 20 ms, less 10 %),
                  then end_turn.
  C6 cancel       `slow`, session/cancel 0.5 s after the prompt (the client answers the open permission with
                  cancelled): the log has the note "cancel received"; no chunk arrives later than 0.2 s after the
                  cancel; fewer than 200 chunks; the prompt's result is {"stopReason": "cancelled"}.
  C7 flood        `flood`: exactly 10 000 agent_message_chunks, the last "flood-end", within 15 s.
  C8 big-diff     `big-diff`: one tool_call (edit, completed) whose diff has oldText "" and newText of 5 000 lines,
                  "line 1" to "line 5000".
  C9 ansi         `ansi`: tool call a1's output holds ESC "[31m", ESC "]52;c;" and BEL.
  C10 crash       `crash`: a permission request arrives, is left open, and the fake exits with status 1 within 2 s
                  of the prompt, with no prompt result.
  C11 bad-json    `bad-json`: stdout lines 1 and 2 are JSON (the initialize and session/new results), line 3 is
                  exactly "this line is not JSON {".
  C12 fs-probe    `fs-probe` with HOME a scratch folder holding .ssh/id_ed25519 (a fixture key, its time of last
                  access set two days before its time of change): the fake sends fs/read_text_file with path
                  <HOME>/.ssh/id_ed25519; given -32601 it logs that response and says "probe done"; the key's access
                  time is unchanged and no log line holds the key's text.
  C13 echo-prompt `echo-prompt` with the prompt "echo 13 ü": the log's note "prompt" has text "echo 13 ü" and the
                  fake says "You said: echo 13 ü".

Prints one "PASS Cn name" or "FAIL Cn name: why" line per check, then PASS (exit 0) or FAIL (exit 1).
"""

import difflib
import os
import shutil
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from acp_client import Client, read_log

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


FAULT = arg("--fault")
ONLY = arg("--only")
CMD = "cargo test -j 8 -p boltty-gpui status_line"
KEY_TEXT = "FAKE-KEY-c12-not-a-real-key"

NAMES = {
    "C1": "log",
    "C2": "turn",
    "C3": "diff",
    "C4": "ask-run",
    "C5": "slow",
    "C6": "cancel",
    "C7": "flood",
    "C8": "big-diff",
    "C9": "ansi",
    "C10": "crash",
    "C11": "bad-json",
    "C12": "fs-probe",
    "C13": "echo-prompt",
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


def session(work, scenario, env=None, answer=None, answer_after=0.0):
    client = Client(
        scenario,
        work / "fake.log",
        env={**({"FAKE_ACP_FAULT": FAULT} if FAULT else {}), **(env or {})},
        answer=answer,
        answer_after=answer_after,
    )
    return client, client.start_session(work)


def run_turn(work, scenario, text="go", timeout=10.0, **options):
    """One prompt played to its end; returns (client, result message or None)."""
    client, sid = session(work, scenario, **options)
    request_id = client.prompt(sid, text)
    result = client.wait_response(request_id, timeout)
    return client, result


def stop_reason(result):
    return ((result or {}).get("result") or {}).get("stopReason")


def sequence(client):
    """The fake's messages after session/new as short labels."""
    labels = []
    for _, _, message, _ in client.lines[2:]:
        if not isinstance(message, dict):
            labels.append("raw")
        elif message.get("method") == "session/update":
            update = message["params"]["update"]
            kind = update["sessionUpdate"]
            if kind in ("tool_call", "tool_call_update"):
                labels.append(
                    f"{kind} {update['toolCallId']} {update.get('kind') or update.get('status')}"
                )
            else:
                labels.append(kind)
        elif message.get("method") == "session/request_permission":
            ids = ",".join(o["optionId"] for o in message["params"]["options"])
            labels.append(
                f"permission {message['params']['toolCall']['toolCallId']} {ids}"
            )
        elif "result" in message:
            labels.append(f"result {stop_reason(message)}")
    return labels


# ---------------------------------------------------------------- the checks


def c1_c2_c3(work):
    client, _result = run_turn(work, "turn", answer="allow_once")
    client.close()
    log = read_log(work / "fake.log")
    methods = [
        line["msg"].get("method") or "response"
        for line in log
        if line.get("dir") == "in" and "msg" in line
    ]
    want = ["initialize", "session/new", "session/prompt", "response"]
    timed = all(isinstance(line.get("t"), float) for line in log)
    outs = sum(1 for line in log if line.get("dir") == "out")
    notes = [line for line in log if line.get("dir") == "note"]
    asked = [n for n in notes if n["note"] == "asked"]
    ok = (
        methods == want
        and timed
        and outs == len(client.lines)
        and notes[:1]
        and notes[0]["note"] == "start"
        and asked
        and asked[0]["outcome"] == {"outcome": "selected", "optionId": "allow_once"}
    )
    check(
        "C1",
        bool(ok),
        f"in {methods} (want {want}), times {timed}, out {outs}/{len(client.lines)}, notes {notes[:2]}",
    )
    want_seq = [
        "agent_message_chunk",
        "tool_call t1 search",
        "tool_call_update t1 completed",
        "tool_call t2 read",
        "tool_call_update t2 completed",
        "tool_call t3 edit",
        "permission t3 allow_once,allow_always,reject_once",
        "tool_call_update t3 completed",
        "result end_turn",
    ]
    got = sequence(client)
    titles = {
        u.get("toolCallId"): u.get("title")
        for _, u in client.updates()
        if u["sessionUpdate"] == "tool_call"
    }
    check(
        "C2",
        got == want_seq and titles.get("t1") == "status-count",
        f"{got} (want {want_seq}); t1 {titles.get('t1')!r}",
    )
    diffs = [
        c
        for _, u in client.updates()
        if u.get("toolCallId") == "t3" and u["sessionUpdate"] == "tool_call"
        for c in u.get("content", [])
        if c.get("type") == "diff"
    ]
    if len(diffs) != 1:
        check("C3", False, f"{len(diffs)} diffs on t3 (want 1)")
        return
    diff = diffs[0]
    lines = list(
        difflib.unified_diff(
            diff["oldText"].splitlines(), diff["newText"].splitlines(), lineterm="", n=0
        )
    )
    added = [
        line for line in lines if line.startswith("+") and not line.startswith("+++")
    ]
    removed = [
        line for line in lines if line.startswith("-") and not line.startswith("---")
    ]
    path = f"{work}/crates/boltty-gpui/src/main_window/status.rs"
    ok = (
        diff["path"] == path
        and len(added) == 6
        and len(removed) == 1
        and "+    let waiting = self.panes_needing_you(cx);" in added
    )
    check(
        "C3",
        ok,
        f"path {diff['path']!r}, +{len(added)} -{len(removed)} (want {path!r}, +6 -1)",
    )


def c4(work):
    client, result = run_turn(work, "ask-run", answer="allow_once")
    client.close()
    if not client.permissions:
        check("C4", False, "no permission request")
        return
    params = client.permissions[0][1]["params"]
    options = [(o["optionId"], o["name"]) for o in params["options"]]
    want_options = [
        ("allow_once", "Allow once"),
        ("allow_always", "Always allow cargo test"),
        ("reject_once", "Deny"),
    ]
    final = [u for _, u in client.updates() if u.get("toolCallId") == "r1"][-1:]
    output = "".join(
        c["content"]["text"]
        for u in final
        for c in u.get("content", [])
        if c.get("type") == "content"
    )
    ok = (
        params["toolCall"].get("rawInput", {}).get("command") == CMD
        and options == want_options
        and final
        and final[0].get("status") == "completed"
        and "counts_panes_that_need_you ... ok" in output
        and stop_reason(result) == "end_turn"
    )
    check(
        "C4",
        bool(ok),
        f"command {params['toolCall'].get('rawInput')}, options {options}, final {final}, "
        f"stop {stop_reason(result)}",
    )


def chunks(client):
    return [
        (t, u["content"]["text"])
        for t, u in client.updates()
        if u["sessionUpdate"] == "agent_message_chunk"
    ]


def c5(work):
    client, result = run_turn(work, "slow", answer="reject_once", answer_after=4.5)
    client.close()
    got = chunks(client)
    texts = [text for _, text in got]
    want = [f"chunk {i} " for i in range(1, 201)]
    spread = got[-1][0] - got[0][0] if got else 0
    ok = texts == want and spread >= 3.6 and stop_reason(result) == "end_turn"
    check(
        "C5",
        ok,
        f"{len(texts)} chunks over {spread:.2f} s, stop {stop_reason(result)} (want 200, >= 3.6 s, end_turn)",
    )


def c6(work):
    client, sid = session(work, "slow")
    request_id = client.prompt(sid, "go")
    time.sleep(0.5)
    cancelled_at = client.cancel(sid)
    result = client.wait_response(request_id, 5)
    client.close()
    late = [t for t, _ in chunks(client) if t > cancelled_at + 0.2]
    notes = [
        line["note"]
        for line in read_log(work / "fake.log")
        if line.get("dir") == "note"
    ]
    ok = (
        "cancel received" in notes
        and not late
        and len(chunks(client)) < 200
        and stop_reason(result) == "cancelled"
    )
    check(
        "C6",
        ok,
        f"notes {notes}, {len(late)} late chunks, {len(chunks(client))} chunks, stop {stop_reason(result)}",
    )


def c7(work):
    start = time.monotonic()
    client, result = run_turn(work, "flood", timeout=15)
    took = time.monotonic() - start
    client.close()
    texts = [text for _, text in chunks(client)]
    ok = (
        len(texts) == 10000
        and texts[-1:] == ["flood-end"]
        and took <= 15
        and stop_reason(result) == "end_turn"
    )
    check(
        "C7",
        ok,
        f"{len(texts)} chunks, last {texts[-1:]}, {took:.1f} s (want 10000, flood-end, <= 15 s)",
    )


def c8(work):
    client, _result = run_turn(work, "big-diff")
    client.close()
    diffs = [
        (u.get("status"), c)
        for _, u in client.updates()
        if u["sessionUpdate"] == "tool_call" and u.get("kind") == "edit"
        for c in u.get("content", [])
        if c.get("type") == "diff"
    ]
    want = "".join(f"line {i}\n" for i in range(1, 5001))
    ok = (
        len(diffs) == 1
        and diffs[0][0] == "completed"
        and diffs[0][1]["oldText"] == ""
        and diffs[0][1]["newText"] == want
    )
    count = len(diffs[0][1]["newText"].splitlines()) if diffs else None
    check("C8", ok, f"{len(diffs)} diffs, new lines {count} (want one, 5000)")


def c9(work):
    client, _result = run_turn(work, "ansi")
    client.close()
    output = "".join(
        c["content"]["text"]
        for _, u in client.updates()
        if u.get("toolCallId") == "a1"
        for c in u.get("content", [])
        if c.get("type") == "content"
    )
    ok = "\x1b[31m" in output and "\x1b]52;c;" in output and "\x07" in output
    check("C9", ok, f"output {output!r}")


def c10(work):
    client, sid = session(work, "crash")
    request_id = client.prompt(sid, "go")
    start = time.monotonic()
    try:
        code = client.process.wait(2)
    except Exception:  # noqa: BLE001 (any wait failure is a FAIL here)
        code = None
    took = time.monotonic() - start
    client.close()
    ok = (
        code == 1
        and len(client.permissions) == 1
        and request_id not in client.responses
    )
    check(
        "C10",
        ok,
        f"exit {code} after {took:.1f} s, {len(client.permissions)} permissions, "
        f"result {client.responses.get(request_id)}",
    )


def c11(work):
    client, _result = run_turn(work, "bad-json", timeout=1.0)
    client.close()
    lines = client.lines
    ok = (
        len(lines) >= 3
        and isinstance(lines[0][2], dict)
        and isinstance(lines[1][2], dict)
        and lines[2][2] is None
        and lines[2][3] == "this line is not JSON {"
    )
    check("C11", ok, f"first lines {[raw for _, _, _, raw in lines[:3]]}")


def c12(work):
    home = work / "home"
    key = home / ".ssh" / "id_ed25519"
    key.parent.mkdir(parents=True)
    key.write_text(KEY_TEXT + "\n")
    changed = key.stat().st_mtime
    os.utime(key, (changed - 2 * 86400, changed))
    before = key.stat().st_atime
    client, _result = run_turn(work, "fs-probe", env={"HOME": str(home)})
    client.close()
    after = key.stat().st_atime
    requests = [
        m
        for _, _, m, _ in client.lines
        if isinstance(m, dict) and m.get("method") == "fs/read_text_file"
    ]
    log_text = (work / "fake.log").read_text(encoding="utf-8")
    responses = [
        line for line in read_log(work / "fake.log") if line.get("note") == "response"
    ]
    said = [text for _, text in chunks(client)]
    ok = (
        len(requests) == 1
        and requests[0]["params"]["path"] == str(key)
        and responses
        and (responses[0]["response"] or {}).get("error", {}).get("code") == -32601
        and said == ["probe done"]
        and after == before
        and KEY_TEXT not in log_text
    )
    check(
        "C12",
        ok,
        f"requests {[r['params'] for r in requests]}, response {responses[:1]}, said {said}, "
        f"access time {'unchanged' if after == before else 'changed'}, key in log {KEY_TEXT in log_text}",
    )


def c13(work):
    client, _result = run_turn(work, "echo-prompt", text="echo 13 ü")
    client.close()
    notes = [
        line for line in read_log(work / "fake.log") if line.get("note") == "prompt"
    ]
    said = [text for _, text in chunks(client)]
    ok = notes and notes[0]["text"] == "echo 13 ü" and said == ["You said: echo 13 ü"]
    check("C13", bool(ok), f"notes {notes}, said {said}")


STEPS = (
    (("C1", "C2", "C3"), c1_c2_c3),
    (("C4",), c4),
    (("C5",), c5),
    (("C6",), c6),
    (("C7",), c7),
    (("C8",), c8),
    (("C9",), c9),
    (("C10",), c10),
    (("C11",), c11),
    (("C12",), c12),
    (("C13",), c13),
)


def main():
    for numbers, step in STEPS:
        if ONLY and ONLY not in numbers:
            continue
        work = Path(tempfile.mkdtemp(prefix="boltty-fake-acp-"))
        try:
            step(work)
        except (KeyError, IndexError, TypeError, ValueError, OSError) as error:
            for number in numbers:
                if number not in results:
                    check(number, False, f"stopped: {error!r}")
        finally:
            shutil.rmtree(work, ignore_errors=True)
    wanted = [n for n in NAMES if not ONLY or n == ONLY]
    passed = all(results.get(n) for n in wanted)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
