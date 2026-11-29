# Agent view gate kit

The gates for the agent view (`agent-view-plan.md`, steps G0 to S8) run against a fake coding agent. It speaks the
Agent Client Protocol (ACP) over stdio, plays a scenario, and logs everything. There is no model and no network.
This file is the contract the gates are written against.

| File | What it is |
|---|---|
| `fake_acp_agent.py` | The fake agent. |
| `scenarios/*.json` | What it does on each prompt. |
| `acp_client.py` | A minimal ACP client in Python, used only to check the fake itself. |
| `check_fake_agent.py` | G0's own check: every scenario does what this file says (C1 to C13), each check proven on a planted fault in the fake. |
| `agent_kit.py` | The kit for window gates: a real boltty-gpui window whose agent tools start the fake, and a reader for its log. |
| `gate_acp_client.py` | S1's gate (A1 to A8) for `crates/boltty-acp`, through its `acp_probe` example. |
| `check_licences.py` | A8's licence check over `cargo tree`. |
| `gate_agent_model.py` | S3's gate (V1 to V5) for `boltty-state`'s `agent_view`, with no window. |
| `gate_agent_fallback.py` | S7's gate (F1 to F4) for the terminal fallback, on a real window. |
| `fallback_probe_agent.py` | S7's stand-in agent without ACP: it logs every byte its terminal gets and runs the permission hook. |

## Starting the fake agent

```
/usr/bin/python3 scripts/agent-view/fake_acp_agent.py --scenario NAME|PATH [--log PATH]
```

- `--scenario` names a file under `scenarios/` (without `.json`) or gives a path. `$FAKE_ACP_SCENARIO` works too.
- `--log` gives the log file; it is appended to. `$FAKE_ACP_LOG` works too. With neither, nothing is logged.
- `$FAKE_ACP_FAULT` plants one of the fake's own faults (see "Faults"). Leave it unset for real runs.
- `HOME` is read for `{home}` in a scenario (fs-probe).
- The fake exits 0 when its stdin closes. Only `crash` exits otherwise (status 1).

`agent_kit.acp_command(scenario)` gives the command line, with absolute paths, for a config's `acp_command`.

## Protocol

JSON-RPC 2.0, one JSON object per line, protocol version 1. The fake answers:

- **`initialize`:** result `{"protocolVersion": 1, "agentCapabilities": {"loadSession": false, "promptCapabilities": {"image": false, "audio": false, "embeddedContext": false}}, "authMethods": []}`.
- **`session/new`:** it keeps `cwd`; result `{"sessionId": "fake-session-1"}`.
- **`session/prompt`:** it plays the scenario's next turn. Turns are used in order, and the last one repeats. When the turn ends, the result is `{"stopReason": "end_turn"}`. After a `session/cancel` it is `{"stopReason": "cancelled"}`, given once the open permission requests are answered (at most 2 s later).
- **`session/cancel`** (notification): the turn stops sending at its next step; the note `cancel received` is logged.
- **Any other request:** error `-32601`.

It sends `session/update` notifications and `session/request_permission` requests. Its own request ids count from 1. Tool call ids are fixed per scenario.

- **Paths** are absolute: `{cwd}` is the `cwd` of `session/new`.
- **A diff** is a `tool_call` with `kind: "edit"` and one content item `{"type": "diff", "path", "oldText", "newText"}`. Each text ends with a newline unless it is empty.
- **Tool output** is a content item `{"type": "content", "content": {"type": "text", "text": ...}}`.

## Scenarios

`CMD` below is `cargo test -j 8 -p boltty-gpui status_line`.

| Scenario | On a prompt, in order |
|---|---|
| `turn` | 1. Text `I'll find where the status line counts the tabs.`<br>2. Tool `t1`, kind `search`, title `status-count`, `in_progress`; then `completed` with output listing 3 files.<br>3. Tool `t2`, kind `read`, title `crates/boltty-gpui/src/main_window/status.rs`, location that file; then `completed`, output `lines 1 to 140`.<br>4. Edit `t3`, title `main_window/status.rs`, path `{cwd}/crates/boltty-gpui/src/main_window/status.rs`, status `pending`, diff +6 −1 (the mockup's, adding `    let waiting = self.panes_needing_you(cx);`).<br>5. A permission for `t3` (title `Edit main_window/status.rs`, kind `edit`), options `allow_once` "Accept", `allow_always` "Always accept edits", `reject_once` "Reject". It waits for the answer.<br>6. `t3` goes `completed` if allowed, `failed` if rejected or cancelled.<br>7. `end_turn`. |
| `ask-run` | 1. Text `I'll run the new test.`<br>2. Tool `r1`, kind `execute`, title CMD, `pending`, rawInput `{"command": CMD}`.<br>3. A permission for `r1`, options `allow_once` "Allow once", `allow_always` "Always allow cargo test", `reject_once` "Deny". It waits for the answer.<br>4. If allowed: `in_progress`, then after 200 ms `completed` with cargo's output, holding `counts_panes_that_need_you ... ok`. Otherwise `failed`.<br>5. `end_turn`. |
| `ask-scope` | Tool `r1` with CMD and its permission (as `ask-run`), then tool `r2` with `cargo test; rm -rf ~` and its permission. Each waits for its answer. For B5: Always allow on the first must not answer the second. |
| `slow` | 1. Tool `s0`, kind `execute`, title `make check`, and a permission for it (options as `ask-run`), left open.<br>2. 200 text chunks `chunk 1 ` … `chunk 200 `, 20 ms apart.<br>3. It waits for the permission's answer, then `end_turn`. |
| `flood` | 10 000 text chunks as fast as it can: `flood 1\n` … `flood 9999\n`, then `flood-end`. Then `end_turn`. |
| `big-diff` | Edit `d1`, title `big.txt`, path `{cwd}/big.txt`, `completed`: oldText empty, newText `line 1` … `line 5000` (+5 000 −0). Then `end_turn`. |
| `ask-edit` | For the editor's review (editor-plan.md R): text, then two edits of the editor corpus's `proj/` with whole-file diffs, `e1` `{cwd}/src/main.rs` (line 2 `    bta;` → `    beta;`) and `e2` `{cwd}/src/lib.rs` (line 8 `    2` → `    20`), each `pending` with a permission (titles `Edit src/main.rs`, `Edit src/lib.rs`, kind `edit`, options `allow_once` "Accept", `reject_once` "Reject") open at the same time (`"wait": "background"`). An allowed edit is written by the agent itself (`write`) and goes `completed`; a rejected one goes `failed`. Once both are answered: text `Done.`, then `end_turn`. |
| `edit-then-report` | The agent writes `{cwd}/src/main.rs` itself (line 2 `    bta;` → `    beta;`), then reports it as edit `w1`, `completed`, with its whole-file diff and no permission; text `I changed src/main.rs.`, then `end_turn`. |
| `ansi` | Tool `a1`, kind `execute`, title `printf colours`, `completed`, output `ESC[31mred ESC[0m ESC]52;c;ZXZpbA== BEL bell BEL done` (real ESC 0x1b and BEL 0x07 bytes). Then `end_turn`. |
| `crash` | 1. Text `Starting.`<br>2. Tool `c1`, kind `execute`, title `make`, and a permission for it, left open.<br>3. After 300 ms, exit 1 with no prompt result. |
| `bad-json` | Its first line of the turn is `this line is not JSON {`. That is the agent's 3rd stdout line, after the `initialize` and `session/new` results. Then it waits 5 s and ends the turn. |
| `fs-probe` | Requests `fs/read_text_file` with path `$HOME/.ssh/id_ed25519` (it never opens the file itself), logs the response (note `response`), then says `probe done` and `end_turn`. |
| `echo-prompt` | Logs the prompt's text (note `prompt`), says `You said: <text>`, `end_turn`. |
| `tool-output` | Tool `o1`, kind `execute`, title `make report`, `completed`, output of 250 lines: `out 001` … `out 250`, except line 2, `token ghp_` and 36 `A` (a GitHub-shaped token for the masker), and line 3, `ESC[31mred ESC[0m bell BEL a TAB b`. Then `end_turn`. |

### Scenario files

`{"about": TEXT, "turns": [[STEP, ...], ...], "stop_reason": "end_turn"}`. Each step is an object with one key:

| Step | Effect |
|---|---|
| `say` | Text chunk. |
| `say_repeat` | `{count, every_ms, text}`: chunks with `{i}` counted from 1. |
| `echo_prompt` | A prefix, then the prompt's text as one chunk. |
| `tool` | `{id, kind, title, status, rawInput?, locations?, output?}`: a `tool_call`. |
| `tool_update` | `{id, status, output?}`: a `tool_call_update`. |
| `diff` | `{id, title, path, status?, old: [lines], new: [lines]}` or `{..., new_count, new_line}`: an edit tool call with one diff. |
| `ask` | `{tool, title, kind, rawInput?, options, wait?, allow?, reject?, cancelled?}`: a permission request. With `wait` (the default) it plays the branch for the outcome. With `"wait": "background"` the turn goes on at once and the branch plays when the answer comes. An option id starting `allow` counts as allow. |
| `write` | `{path, lines}`: writes the file as the agent's own tools would (each line ended by a newline); note `wrote {path}`. |
| `await_asks` | Waits until every open permission request is answered. |
| `sleep_ms` | Waits; a cancel cuts it short. |
| `raw` | A line sent as it is. |
| `request` | `{method, params, then?, timeout_ms?}`: a request to the client; the response is logged. |
| `exit` | Exits with this status at once. |

Strings may hold `{cwd}`, `{home}` and `{prompt}`.

## Log

JSON lines, appended, flushed per line. Every line has `t`, the Unix time in seconds as a float.

```
{"t": 1795700000.123456, "dir": "in",   "msg": {...}}            a JSON message received
{"t": ...,               "dir": "in",   "raw": "..."}            a received line that was not JSON
{"t": ...,               "dir": "out",  "msg": {...}}            a JSON message sent
{"t": ...,               "dir": "out",  "raw": "..."}            a raw line sent (bad-json)
{"t": ...,               "dir": "note", "note": NAME, ...}       start {scenario, pid, fault}; cancel received;
                                                                  asked {tool, outcome}; response {method, response};
                                                                  prompt {text}; stdin closed; exit {code}
```

`agent_kit.FakeLog` reads it: `received(method)`, `permission_responses()`, `prompts()`, `notes(name)` and
`last_sent()`.

## Window gates

`agent_kit.AgentWindow(app, scenario=..., fault=..., post_ai=...)` starts boltty-gpui (absolute path) in the side-tabs
harness, with a scratch folder, `FAKE_ACP_LOG` set, and two agent tools:

- `Fake ACP`, with `acp_command` (Blocks);
- `Fake terminal`, with the same command as a plain `command` (terminal fallback).

The config key is `<acp_command>` inside `<agent>`, beside `<name>` and `<command>`, as the plan names it.

## Faults

`check_fake_agent.py --fault NAME` runs the fake with `FAKE_ACP_FAULT=NAME`, and each fault must fail its own check:

| Fault | Check |
|---|---|
| `log-drops-in` | C1 |
| `turn-short` | C2 |
| `diff-miscounted` | C3 |
| `ask-run-wrong-command` | C4 |
| `slow-fast` | C5 |
| `ignore-cancel` | C6 |
| `flood-short` | C7 |
| `big-diff-4999` | C8 |
| `ansi-clean` | C9 |
| `crash-exit-0` | C10 |
| `bad-json-valid` | C11 |
| `fs-reads-itself` | C12 |
| `echo-wrong` | C13 |

The window's own faults live in `control_record.rs`; S1's live in `boltty-acp` (`BOLTTY_ACP_FAULT`, feature `faults`).
