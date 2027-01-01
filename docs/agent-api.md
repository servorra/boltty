# Agent socket API and MCP

Use UTF-8 JSON lines over Boltty's private Unix socket, normally
`$XDG_RUNTIME_DIR/boltty/server.sock` (existing private `/run/user/<uid>` fallback).
`boltty-server --socket PATH` selects another private socket. Send one JSON
object plus newline per request. Versions 1–4 share the `id`, `ok`, `result`/`error`
envelope. Requests are at most 1 MiB. Agent IDs are unique nonempty strings of at
most 256 bytes; authenticated owner IDs increase as canonical decimal u64 values.

GUI terminals deny agents by default. Ctrl+Shift+A grants/revokes one terminal;
Ctrl+Shift+Escape revokes all and cancels pending agent waits, including in modals.
Agent-created tabs also default to denied: request `allow_agent:true` explicitly.
After global revocation, agents cannot evade the latch by opening another tab.
An owner resume clears that creation latch but does not regrant existing tabs.
Revocation does not kill processes or sandbox filesystem/network access.

Owner authentication uses v3 auth, a private capability and proven ancestry
outside Boltty's terminals. A process inside a terminal remains an agent even
with the capability; unknown ancestry fails closed. Never log/share the capability.
A process under another Boltty session server (in its panes, or left behind by them) is
never this server's owner either.
Same-user processes outside Boltty are not sandboxed. See [session security](design-m4.md).

## Masking and its limits

Agents receive fixed-width masking on v1 get_output/list_blocks; v2 block views,
copy and task payloads/labels (including send/task_get/task_update/tasks); v4
screen text/history and output_appended event replay. MCP uses the same agent
paths. Audit arguments are masked even for the owner's audit reader, with auth
arguments omitted. Agent-facing transport error messages are sanitized too.
The person's block views, selection/copy, task payloads, screen/history and
scrollback search keep the strict masking policy. Search matches masked text,
never raw cells. The authenticated owner's live display is different (approved
by the maintainer): unconfirmed prefixes are shown as typed. Complete built-in headers
start masking immediately, even below the agent recognizer's minimum body length;
complete known literals stay masked. This display-only exception never reaches
agent screen reads, output, event replay, copy, or search. OSC 52 writes and replies mask decoded text before
encoding. Owner v1 get_output remains a raw archive interface; owner event output
refers back to raw retained archives, or reports
`data_unavailable` when those bytes are no longer available.

The shared boltty-mask recognizer covers these conservative shapes, not issuer
validation. A token character below is ASCII alphanumeric, `_` or `-`:

| Shape | Recognition |
| --- | --- |
| `sk-` | At least 6 token characters; covers OpenAI/OpenRouter-style prefixes |
| `ghp_`, `github_pat_`, `hf_`, `rpa_` | At least 12 token characters |
| Slack `xox` + ASCII letter + `-` | At least 12 token characters |
| AWS `AKIA` | Exactly 16 following uppercase ASCII letters/digits; not arbitrary AWS secret keys |
| `Authorization: Bearer ` | Case-insensitive prefix, exact spaces, followed by at least one alphanumeric or `-._~+/=` byte |
| Private-key blocks | Standard PRIVATE KEY, RSA, EC, DSA, OPENSSH and ENCRYPTED PRIVATE KEY delimiters; suppress through matching end or EOF |
| Environment literals | Exact values of at least 12 Unicode characters whose server-startup names contain KEY, TOKEN, SECRET, PASSWORD or PASSWD, case-insensitively |

The server also registers its owner capability as a literal. There is no runtime
mask-pattern config key. Policy limits are 128 effective literals, each at most
65,536 bytes; invalid names/policy, non-UTF-8 eligible environment entries or
star-containing literals fail closed rather than expose plaintext.

Each recognized raw byte becomes one ASCII `*`. Matching continues across output
chunks; undecided suffixes are withheld until resolved or command completion.
Original raw byte offsets/retention coordinates are preserved: a page can return
no bytes while a suffix remains withheld. Use next_offset, not character counts.
Structured reads mask logical context before slicing; screen cursors retain
original cell coordinates, not indices into redacted UTF-8 strings. A partial
oldest retained logical line may be hidden conservatively. Overlapping matches
and unseparated token runs can hide more text than expected.

The owner's live display is masked from the start of the logical line that holds its first shown row, or from the
line where a private-key block that has not ended yet begins, when that is further up; the server keeps track of
such a block in the history as lines scroll into it. A display snapshot then costs the same however long the
history is. When a known literal holds a line break, the whole history is masked for each display snapshot, as
before.

**Not caught automatically:** unknown formats, short/lookalike prefixes, secrets
created after server startup that match no built-in, changed environment values,
or values a program encodes/transforms before printing. Base64 *transport*
encoding is not a bypass: raw bytes are masked before encoding. This is not a
universal secret scanner or a sandbox; do not grant access on that assumption.
See [masking design](design-m5.md) and [recognizer rules](design-m6-masking.md).

## Request/response examples

Each pair uses an independent connection and a fresh, unrevoked server with a
valid masking policy. IDs/PIDs are illustrative. `t0` is a nonexistent terminal;
those examples deliberately show real not_found replies. V3 examples except
hello/auth deliberately omit owner authentication; the denial illustrates their
owner-only boundary, not a successful action. Supply real IDs and authenticate an
eligible owner for use. V4 owner-only examples likewise show agent denials.

### Version 1: terminals and commands

Request: `{"v":1,"id":"1","op":"hello"}` Response: `{"id":"1","ok":true,"result":{"version":1,"profile":"full","capabilities":["tabs","commands","blocks"]}}`
Request: `{"v":1,"id":"1","op":"open_tab","allow_agent":true}` Response: `{"id":"1","ok":true,"result":{"tab_id":"t1","allow_agent":true}}`
Request: `{"v":1,"id":"1","op":"list_tabs"}` Response: `{"id":"1","ok":true,"result":{"tabs":[]}}`
Request: `{"v":1,"id":"1","op":"run","tab_id":"t0","argv":["printf","hello"],"cwd":"/"}` Response: `{"id":"1","ok":false,"error":{"code":"not_found","message":"unknown tab"}}`
Request: `{"v":1,"id":"1","op":"wait","tab_id":"t0","command_id":"c1","timeout_ms":1000}` Response: `{"id":"1","ok":false,"error":{"code":"not_found","message":"unknown tab"}}`
Request: `{"v":1,"id":"1","op":"get_exit_code","tab_id":"t0","command_id":"c1"}` Response: `{"id":"1","ok":false,"error":{"code":"not_found","message":"unknown tab"}}`
Request: `{"v":1,"id":"1","op":"get_output","tab_id":"t0","command_id":"c1","offset":0,"limit":64,"encoding":"utf8"}` Response: `{"id":"1","ok":false,"error":{"code":"not_found","message":"unknown tab"}}`
Request: `{"v":1,"id":"1","op":"list_blocks","tab_id":"t0","limit":64}` Response: `{"id":"1","ok":false,"error":{"code":"not_found","message":"unknown tab"}}`
Request: `{"v":1,"id":"1","op":"close_tab","tab_id":"t0"}` Response: `{"id":"1","ok":false,"error":{"code":"not_found","message":"unknown tab"}}`
Request: `{"v":1,"id":"1","op":"session_list"}` Response: `{"id":"1","ok":true,"result":{"sessions":[]}}`

run takes explicit nonempty argv and an existing absolute cwd, without implicit
shell interpolation, and optional `logo_first` (boolean, draw Boltty's logo before the shell) and `appearance`
(`"dark"` or `"light"`, sets `BOLTTY_APPEARANCE`). wait allows 0–30,000 ms and reports drained completion.
get_output uses raw byte offset, limit 1–65,536 and utf8/base64 encoding; retained
output is bounded to the newest 8 MiB per command, or `shell_output_mib` (1 MiB by default, 1,048,576 bytes) for the
user's own shell in a pane, with output_evicted on stale offsets: its message names the earliest available one, and every
reply has it as `retained_start`. While the system keyring has not answered yet a shell keeps 8 MiB too.
A pane keeps `finished_output_mib` (64 MiB by default, 0 for no limit) of the output of its finished commands, the output
as printed and its masked copy counted together. When a command ends, the oldest finished ones let go of their output
until the rest fits; the running one does not count. `wait`, `get_exit_code` and `total_bytes` answer for them as before,
and get_output says output_evicted: `the output of command c12 is no longer kept: a pane keeps 64 MiB of its finished
commands`. Attaching such a command to a question or a prompt gives the same error. Output that still waits for the system
keyring stays until it is masked. A change of either setting reaches the open panes at once. A pane takes 1,024 commands;
the next `run` is `resource_limit`. Runs of `boltty-cli run` have neither limit: each of a session's last 16 keeps 8 MiB.
list_blocks accepts optional command_id/after and up to 64 OSC 133 blocks.
Block `command` is captured between OSC 133 B and C from the same masked logical
screen context as the screen API, including wrapped rows. It is null when capture
or masking is unavailable, or the command exceeds 64 KiB. This applies even to owner block reads; the ordinary
terminal grid remains raw internally, but snapshots shown to the person are masked.
Masking has the coverage limits described above.

Blocks also carry nullable absolute-line anchors: `prompt_line` (A, or B without A),
`command_line` (C), and `end_line` (D). Lines count from the oldest retained row plus
the grid's monotonic eviction count. Evicted anchors become null. Resize keeps anchors
on their logical lines; a full-screen program on the alternate screen leaves the normal
screen's anchors as they were. Reset and non-preserving region scrolling invalidate old anchors;
new A/B markers establish new ones. Terminals without OSC 133 have no cards.
Owner v3 changed `snapshot` replies include `block_anchors: {viewport_line, blocks}`:
up to 64 visible-command-row block summaries, without output, captured atomically
with the grid. Summaries carry block_id, command, the three anchors, complete,
exit_code, duration_ms, started_unix_ms, cwd, `masked` (the command held a secret and shows stars) and `actor` (`you`,
an agent's name, or null while the server does not know yet). Unchanged replies reuse that generation's metadata.
Cards subtract viewport_line from command_line/end_line; they never match text.
Owner v3 `workspace_get` groups carry `name`: the name the user gave the window tab, or null while the tab goes by
its automatic title (its pane's OSC 0/2 title, else its folder's name). Owner v3 `tab_rename` `{tab_id, name}` names the
window tab that holds pane `tab_id` and replies `{"name": the saved name or null}`. A name is saved without control
characters (C0, DEL, C1) or bidirectional controls (U+202A-202E, U+2066-2069, U+200E, U+200F, U+061C), without spaces at
its ends, and cut to 64 characters; an empty name, null, or one equal to the automatic title clears it. An unknown
pane is `not_found`. A name another tab of the server has is refused, `conflict` "Another session has that name"
(under `session_names` `title_and_handle` titles may repeat; `handle` sets or clears the unique handle instead). The
agent API (v4) has no `tab_rename`.

**Sessions.** A session is a tab with a name. Lookups are exact, by name (or handle) or by any pane id of the tab,
never by prefix. A window names itself as a client in its v3 `hello` (`client`, 1 to 64 printable ASCII characters,
once per connection); the hello of a server that keeps a view per client says `"client_view": true`. A named client
has its own current tab and focus: `workspace_get`, `workspace_wait` and `workspace_set` answer with them, each group
carries `clients` (how many other clients show it) and the reply carries `detached` (the ids of the sessions detached
from this client). A connection that names no client gets the workspace exactly as before. A pane shown by several
clients takes the size `shared_pane_size` picks from their `resize` grids, and `resize` answers with the pane's size.
Closing a terminal terminates its processes; closing a client does not.

### Version 2: block actions and tasks

Request: `{"v":2,"id":"1","op":"hello"}` Response: `{"id":"1","ok":true,"result":{"version":2,"profile":"full","capabilities":["block_actions","tasks","palette"]}}`
Request: `{"v":2,"id":"1","op":"actions"}` Response: `{"id":"1","ok":true,"result":{"actions":["select","copy","collapse","rerun","send","task_update","view","tasks","task_get"]}}`
Request: `{"v":2,"id":"1","op":"view","tab_id":"t0"}` Response: `{"id":"1","ok":false,"error":{"code":"not_found","message":"unknown tab"}}`
Request: `{"v":2,"id":"1","op":"select","tab_id":"t0","block_id":"b1","start":0,"end":3}` Response: `{"id":"1","ok":false,"error":{"code":"not_found","message":"unknown tab"}}`
Request: `{"v":2,"id":"1","op":"copy","tab_id":"t0","block_id":"b1"}` Response: `{"id":"1","ok":false,"error":{"code":"not_found","message":"unknown tab"}}`
Request: `{"v":2,"id":"1","op":"collapse","tab_id":"t0","block_id":"b1","collapsed":true}` Response: `{"id":"1","ok":false,"error":{"code":"not_found","message":"unknown tab"}}`
Request: `{"v":2,"id":"1","op":"rerun","tab_id":"t0","block_id":"b1","argv":["echo","hello"],"cwd":"/"}` Response: `{"id":"1","ok":false,"error":{"code":"not_found","message":"unknown tab"}}`
Request: `{"v":2,"id":"1","op":"send","tab_id":"t0","block_id":"b1","label":"Review"}` Response: `{"id":"1","ok":false,"error":{"code":"not_found","message":"unknown tab"}}`
Request: `{"v":2,"id":"1","op":"task_update","tab_id":"t0","task_id":"task1","state":"done"}` Response: `{"id":"1","ok":false,"error":{"code":"not_found","message":"unknown tab"}}`
Request: `{"v":2,"id":"1","op":"tasks","tab_id":"t0"}` Response: `{"id":"1","ok":false,"error":{"code":"not_found","message":"unknown tab"}}`
Request: `{"v":2,"id":"1","op":"task_get","tab_id":"t0","task_id":"task1"}` Response: `{"id":"1","ok":false,"error":{"code":"not_found","message":"unknown tab"}}`

view returns blocks/selection/task metadata, paged with after/limit. select uses
ordered UTF-8 byte boundaries, at most 64 KiB. copy requires that selection and
returns base64 bytes; collapse changes only presentation. rerun creates a new
terminal from explicit argv/cwd. send queues selected bytes, not an agent process.
Tasks have queued/running/done/failed/cancelled claimed states, separate from real
command status; task_get includes payload, tasks lists metadata. Per-terminal
limits include 128 tasks and 64 KiB per selected payload. See [block actions](design-m3.md).

### Version 3: owner-only operations

hello is public; auth attempts owner authentication. **Every other v3 operation
below is owner-only**, including focus, metadata, search and clipboard operations.

A v3 hello always says `"window_groups": true`. A window names its window group in it, with `client` (its id) and
`window`: `"new"` for a new group, or a group's id to take it back (a reopened window, or one that lost its link). The
reply then has `window`, the group's id. A group open in another window, while that window has a connection or within
10 s after its last one dropped, is refused with `conflict` `window ID is open in another window`. A connection
that hangs up in the middle of a wait (`workspace_wait`, `window_changes` and the like) counts as dropped at once. Tabs made while no
window holds them wait for the next window to claim a group. A group that lost its last tab (moved out, merged away,
its shells ended, or ended) is removed: a hello naming it is refused with `not_found` `window ID is gone`, and the
window that held it, until it claims another group, gets an empty view from `workspace_get` and `workspace_wait`
(`groups` empty, `active` 0, a `revision` past the group's last, and `"window_gone": true`), at once if it was waiting,
and its `workspace_set` is refused with the same `not_found`. Its connections stay open. The window groups'
operations are below.

Request: `{"v":3,"id":"1","op":"hello"}` Response: `{"id":"1","ok":true,"result":{"version":3,"server_pid":1234,"capabilities":["sessions","owner","handover","tabs_move","tab_place"],"state_format":10,"image":"1234:1","build":{"version":"2.11.0","executable":"64768:1234567"},"row_delta":true,"rows_formats":["runs"],"pane_changes":true,"pane_finished":true,"status":true,"workspace_wait":true,"agent_started":true,"long_waits":true,"logo_first":true,"server_stop":true,"client_view":true,"oldest_window":"2.1.0","instance":"main","profile":"full","post_ai":false,"window_groups":true}}`
Request: `{"v":3,"id":"1","op":"auth","token":"invalid"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication denied"}}`
Request: `{"v":3,"id":"1","op":"look_state"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`

In the v3 hello result, `unit` is present only when the server is the main process of a systemd user unit and names
that unit (`boltty-cli server stop` and `restart` then go through systemctl). `build.executable` is the device and inode of the server's
running executable (null if unreadable); a window whose installed boltty-server is a different file warns
that its server is another build. `row_delta: true` says the server accepts
known_rows/known_cols on snapshot; `rows_formats: ["runs"]` that it accepts `rows_format: "runs"` there. `pane_changes: true` says it accepts `tab_id` on
window_changes, and `pane_finished: true` that such a wait reports the tab's finished shell. `status: true`,
`workspace_wait: true` and `agent_started: true` say it offers the `status` and `workspace_wait` operations and
publishes `agent_started` events (v4 events, which also take `kinds`); a window falls back to asking per pane, to
its status tick and to polling for an agent without them. `long_waits: true` says window_changes takes a
timeout_ms up to 30,000 (before, 1,000). `logo_first` is true when `boltty-cli` sits beside the server so `run` can
draw the first-start logo, `image` identifies this running server instance across an in-place update, `shells_ended: true` is there only when\nthat update ended the shells, and
`oldest_window` is the oldest window version compatible with this server (`2.1.0`).

Socket `hello` accepts optional `client_name` and `model` strings (1–128 UTF-8
bytes, not whitespace-only, no control characters). Existing hello responses are
unchanged. These untrusted display labels are masked before storage and appear only
in the authenticated owner's look_state agent entries; they grant no authority.
A later hello replaces the labels; omitted labels clear them. Owners never appear
in the connected-agent list. The UI falls back to `agent <pid>` without a name.

Request: `{"v":3,"id":"1","op":"window_changes","after":0,"timeout_ms":1000}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`

Authenticated `window_changes` waits up to 0–30,000 ms (default 1,000 ms) and returns
a result such as `{"revision":42,"changed":true}` (`changed:false` on timeout).
Pass the previous revision as `after`.
With `tab_id`, the revision is that tab's own generation and only that tab's changes
end the wait, so a window's panes are not woken by each other's output; a tab that is
gone answers `changed:true` at once. When the shell the window started in that tab has exited and been read to the
end, the wait ends at once and the result also holds `finished: true`, so the window closes the pane without asking
`finished_shells`. Without `tab_id` the revision is the whole session's.
Notices contain no output bytes. Raw PTY updates notify only after the grid changes,
without waiting for the agent masking stream to release a prefix. Windows use a
separate authenticated connection so waiting cannot block input RPCs. Old servers
without this operation fall back to one-second refresh; update/restart the server
for immediate unsolicited-output updates.

While the server does not know the secrets the system keyring holds (it is locked or does not answer), a request that
would return masked text waits up to 2 seconds and is then refused with `secrets_pending` and the reason. Events still
come, without their text. The owner's snapshot and raw get_output are not refused.

For an authenticated owner, look_state returns uptime_ms, masking_ready, masking_held (that reason, or null), connected
agents, command drivers, the last 20 metadata-only events, human `recent` activity, and activity,
`agent_panes` (each pane opened for an agent tool: `tab_id`, the tool's `name`, and `running`, true while a
program other than the pane's shell has the terminal) and `questions` (the open questions of v4 `ask`, oldest
first: `question_id`, `tab_id`, masked `text`, `options`; empty with AI features off). The owner answers one with
`{"v":3,"op":"question_answer","question_id":N,"option":NAME}`, which answers `{}`; an unknown or answered question
is `not_found`, an option the question does not offer `invalid_request`. Owner `agent_look` (no arguments) sums up
every pane's agent session, cheap enough for the window to ask four times a second: `{"post_ai" (true with AI
features off), "sessions": [{tab_id, name (the pane's agent tool, or null), pid, running, waiting (a permission
request waits), turn (a prompt not yet answered by the end of a turn, the agent running), turn_ends, stopped, exit
(null or the exit code), edits: [{title (masked), added, removed}]}]}`.
`recent` is a separate owner-only history of up to 20 command-run, command-finished,
agent-connected and pane-closed records; output/readiness notifications cannot evict
it. Its sequence numbers are not v4 event cursors. Command text is masked. Windows
add their own local file-open events and display pane names rather than protocol IDs. Each
look event includes `age_ms`, its monotonic age at the time of the query; the UI
shows relative seconds/minutes/hours rather than inventing wall-clock times. **activity
is exactly 30 unsigned integer command counts, oldest to newest**, for the chart
“Agent commands per minute · last 30 min”. Each bucket covers one 60-second
interval of monotonic server uptime; the final bucket is the current, partial
minute. Missing intervals (including before startup) are zero. Counts saturate at
u64::MAX and reset on server restart. A fixed-size rotating ring expires old
minutes, including minutes with no requests.

Count one successful agent v1 run or v2 rerun dispatch with a generated command
ID, regardless of eventual exit status or a later close/replacement. Owner-issued
commands, failed requests, output events, audit recency and UI polling do not
increment counts. Rerun driver metadata uses its new result tab_id/command_id;
the audit keeps the original source request unchanged. This metadata stores no
raw arguments or output. Existing look_state fields are unchanged.

Request: `{"v":3,"id":"1","op":"workspace_get"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"workspace_wait","after":7,"timeout_ms":1000}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"status","tab_ids":["t0"]}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"tab_rename","tab_id":"t0","name":"build"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"tab_place","tab_id":"t0","place":":Gate tools"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"shell_defaults"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"workspace_set","revision":0,"groups":[],"active":0}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"snapshot","tab_id":"t0"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"history","tab_id":"t0","offset":0,"limit":64}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"rows","tab_id":"t0","from":0,"count":64}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"scroll","tab_id":"t0","delta":1}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"input","tab_id":"t0","data":"aGVsbG8="}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"resize","tab_id":"t0","rows":24,"cols":80}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"reset","tab_id":"t0","clear":false}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"finished_shells"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"agent_look"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"question_answer","question_id":1,"option":"yes"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"notices","after":0}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"permission_get","tab_id":"t0"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"permission_set","tab_id":"t0","allow_agent":true}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"agent_tool_set","tab_id":"t0","name":"Claude Code"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"restore_program_check","tab_id":"t0"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"run_again","tab_id":"t0","block_id":"b1"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"pane_classic","tab_id":"t0","classic":true}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"terminal_cwd","tab_id":"t0"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"close_info","tab_id":"t0"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"terminal_info","tab_id":"t0"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"block_events","tab_id":"t0","after":null,"limit":64}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"focus_set","tab_id":null}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"window_search","tab_id":"t0","query":"hello","after":null,"backwards":false}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"clipboard_events","tab_id":"t0","write":true,"read":false}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"clipboard_reply","tab_id":"t0","request_id":1,"data":"d29ybGQ="}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"history_runs","tab_ids":["t0"]}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"history_forget","command":"cargo test"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"history_saved","before":null}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"history_folders","folders":["/tmp"]}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"history_count","command":"cargo test"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"history_delete","command":"cargo test"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"server_stop"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"session_new","name":"work","cwd":"/tmp"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"session_get","name":"work"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"session_list"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"run_start","session":"build","new":true,"cwd":"/tmp","argv":["make"]}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"run_wait","session":"build","timeout_ms":1000}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"run_output","session":"build","run":"r1","offset":0,"limit":65536}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"profile_set","profile":"light"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"session_detach_others","tab_id":"t0"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"pane_commands_state"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"pane_commands_confirm","value":"verbs"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"session_access_list"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"session_access_end","tab_id":"t0"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"session_detach","tab_id":"t0"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"session_show","tab_id":"t0"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"session_value","tab_id":"t1","key":"task"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`

Request: `{"v":3,"id":"1","op":"session_handles"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"side_shell_open","tab_id":"t0"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"side_shell_cwds","tab_id":"t0"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`
Request: `{"v":3,"id":"1","op":"side_shell_close","tab_id":"t0"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"Owner authentication required"}}`

Request: `{"v":3,"id":"7","op":"update_server","end_shells":false}` Response: `{"id":"7","ok":false,"error":{"code":"update_refused","message":"An update is already running."}}`

| Operation | Successful use / result |
| --- | --- |
| workspace_get / workspace_set | Layout, focus, active group and revision; stale update revisions conflict. A window that named its window group in its hello gets only that group's tabs, in the global order, with the group's own `revision` and `active` counted in its own tabs; its `workspace_set` must hold exactly its own panes, each once, and is merged into the slots its tabs hold, so two windows never conflict with each other. Everyone else gets every tab, as before |
| windows_list | No arguments: `{windows: [{id, state, title, tabs, focused_at, closed_at, held, waiting_since}]}`, open windows in the order they were made, then closed ones, the last closed first. `tabs` names each tab by its first pane; `focused_at` and `closed_at` are Unix seconds (`closed_at` null while open); `focused_at` is when a window claimed it or last put its focus in one of its tabs (`focus_set`), never a read of its tabs; `title` comes from the tabs' projects. `held` is true for an open window a window holds (connected, or within the 10 s after its last connection dropped) and false otherwise; an open window that is not held waits for any window to claim it (made for a moved tab or a reopen, or open when the server stopped and restored at its start), and `waiting_since` is when it began to wait, in Unix seconds (for a restored one, when the state was saved), else null |
| window_close | `window`: marks the window closed now; its tabs and shells keep running. `{window, state: "closed"}` |
| tab_move | `tab_id` (any pane of the tab) and `window` (an open window's id, or `"new"` for a new window that waits 10 s for a window to claim it): the tab, with its splits and processes, joins that window, after the window's last tab (a tab moved to `"new"` keeps its place). `{window}`; a window left with no tab goes away. With `token` (from `tab_drag_token`, for a drag between windows) the move happens only when the token was made for this tab, is unspent and has not run out, else `permission_denied`; the token is spent |
| tab_drag_token | `tab_id` (any pane of the tab): `{token, instance, expires_in}`, a single-use token of 32 hex digits for moving that tab with `tab_move`, good for `expires_in` seconds (30). `instance` is the first 16 hex digits of the SHA-256 of the server's socket path: a window takes a dropped tab only from its own server. Tokens end with the server process (an update drops them) |
| tabs_move | `tabs` (1 to 1,024 pane ids; one or more per tab, each tab taken once, in the order given) and `window` (as for `tab_move`): all these tabs join that window in one step, together and in that order, or none does. Optional `before`, a pane of a tab of that window that is not moved itself: they go directly before that tab, else after the window's last tab; in a `"new"` window they take the places they had. Optional `token`, from `tabs_drag_token`: it must have been made for exactly these tabs, be unspent and not have run out, else `permission_denied`; the move spends it. Optional `parcel`, a finished parcel, which then waits for that window. `{window, from}`, `from` the window the first tab was in (null for none). A window that showed one of the tabs shows the next one it still has; a window left with no tab goes away. A server's hello lists the capability `tabs_move` when it takes this operation, `tabs_drag_token` and the parcels |
| tab_place | `tab_id` (any pane of the tab) and either `place` or `like`: the project or group the tab is listed under, whatever folder it works in. `place` is a project's top folder (an absolute path), a group's name after a colon (`:Gate tools`), or null for its own folder's project; `like` is a pane of another tab whose place it takes. `{place}`. Kept with the tab through updates and restores; `workspace_get` gives it as each group's `place`, left out when there is none, and a `workspace_set` that leaves it out keeps it. A server's hello lists the capability `tab_place` |
| tabs_drag_token | `tabs` (as for `tabs_move`) and optional `parcel`, a finished parcel to go along: `{token, instance, expires_in}` as `tab_drag_token` gives, for moving these tabs with `tabs_move` |
| parcel_put | `data` (text, at most 512 KiB; the request line's 1 MiB counts it with its JSON escapes), `last` (boolean) and optional `parcel`: starts a parcel, text one window hands another, or adds to the unfinished one named. `last: true` finishes it. `{id}`, 32 hex digits. At most 64 MiB in a parcel (one that would grow past it is dropped) and 8 parcels at once, else `resource_limit`. A parcel is only in the server's memory: never in a file, a log, an event or what an update hands over. It is let go 60 s after it was last added to, read or bound to a window |
| parcel_get | `at` (a byte offset, 0 first) and one of `parcel`, `token` (from `tabs_drag_token`, which stays unspent) and `window` (of the parcels that wait for that window, the one that has waited longest): `{data, next, id}`, at most 512 KiB, less when its JSON escapes would take the answer past 1 MiB; `next` is the next `at`, null at the end. `not_found` when there is none |
| parcel_state | `parcel`: `{state}`, `open` (not finished), `ready`, `bound` (it waits for a window), `taken` (kept 60 s) or `gone` (unknown, or it ran out) |
| parcel_done | `parcel`: the receiver has it; its text is let go at once. `{state: "taken"}` |
| windows_merge | `into`: every other open window's tabs join it, the windows focused last first. `{window, merged_windows, tabs}` |
| window_reopen | `window`, the id of a closed window: open again, waiting 10 s for a window to claim it. `{window}` |
| window_end | `window`, the id of a closed window: ends its tabs' shells and removes it. `{ended}` |
| workspace_wait | `after` (a workspace revision) and optional timeout_ms 0–30,000 (default 30,000); returns the workspace, as workspace_get, once its revision differs from `after` (another owner switched, opened or closed a tab), or as it is when the timeout ends. Windows wait on a connection of their own |
| update_server | Optional `end_shells` (boolean). Moves the server to the build installed at its own path, in its own process: the new build checks it can read the state (`boltty-server --check-state` answers `ok N`, N the version the state was written in, never the new build's own, so a server of an older format can hand over to a build that writes a newer one; a build reads every version back to the oldest it keeps), the reply `{"updating": true, "pid": PID, "panes": N, "from": VERSION, "to": VERSION}` is sent, and the server replaces itself; the connection then closes and the same pid answers again with every pane as it was. Refused with `update_refused` (nothing changes): "An agent in Blocks view is running in pane TAB; update between its turns.", "A command started by run is just starting. Nothing changed. Try again.", "The new server could not take over: REASON. Nothing changed.", "The new server reads state version N; this server wrote version M. Nothing changed.", "No PROGRAM at PATH. Nothing changed.", "An update is already running.", and with `keep_shells_on_upgrade` off and no `end_shells` "This update ends N shells (M with a running command).". With `end_shells` the panes end and the new build starts afresh in the same process. A server's hello lists the capability `handover` and `state_format` when it takes the operation |
| server_stop | No arguments. Answers `{"stopping": true, "server_pid": PID, "panes": N}` and then stops the server as SIGTERM does: every pane (shell or agent) ends at once and the socket goes. While it stops, workspace_get and workspace_wait answer `server_stopping`. The reply comes before the stop, so it is not a long wait; `boltty-cli server stop` watches the socket and the process itself. A server's hello says `"server_stop": true` when it takes the operation |
| status | `tab_ids` (at most 1,024); one look for a window's status tick: `look` (look_state), `agent_look`, `workspace_revision` and `panes`, by tab id, each `{info, input, allow_agent}` (its terminal_info, input_state and agent access) or `{error}` for a tab that is gone; an `info` the terminal cannot give is `{error}` too. Also `profile` (`"full"` or `"light"`) and `acp_agents`, the ACP agents running now (what a switch to Light would end) |
| tab_rename | `tab_id` (any pane of the tab), `name` (a string, or null) and optional `handle`; names the window tab that holds the pane, or clears its name; returns `{"name": saved or null}`. See below for what is kept of a name |
| session_new | `name` (or `handle` and `title` under `session_names` `title_and_handle`), optional `cwd`, `argv`, `rows`, `cols`: a new tab with that name running `argv` (the user's shell by default) in `cwd` (the home folder by default); returns `{tab_id}`. A name the rules would change or refuse is `invalid_request`, a taken one `conflict`, and nothing starts |
| session_get | `name`: `{tab_id}` of the session with exactly that name, handle or pane id; else `not_found` "no session named NAME" |
| session_list | The sessions in tab order, `{sessions: [{tab_id, name}]}`; with `session_list` `all` also unnamed tabs, `name` null and, for the owner only, `title`. Optional `windows: true` (owner): each entry gains `window`, its window's id or null for a tab in no window. Optional `facts: true` (owner): each entry gains `attached` (how many terminals `boltty-cli attach` or `connect` show it in), `program` (masked) and `cwd` of the foreground program of its focused pane (null when none runs), `log_folder` (null while nothing is logged) and `values`. Also v1 for programs in panes, never with titles |
| session_detach_others | `tab_id`: every other client showing the session gets it in its `detached` list; shells and layout stay. Returns `{detached: N}`; with `detached_window` `never`, `invalid_request` |
| side_shell_open | `tab_id` of a pane, `rows` and `cols`, optional `argv` (the user's shell by default) and `cwd` (the window gives the folder of the pane's program): starts the pane's side shell, the one behind the program in it (see agent-pane.md, "Commands behind an agent"); returns `{side_id, opened}`, `opened` false when it was already running. Owner only: no program in a pane, agent or not, can open, list, read or type into a side shell |
| side_shell_cwds | `tab_id`: `{agent, side}`, the folder of the pane's program and of its side shell (null when unknown); the window offers Sync folder while they differ |
| side_shell_close | `tab_id`: ends the pane's side shell and its command; returns `{"closed": true}`, also when there was none |
| session_detach | `tab_id`: every window showing the session gets it in its `detached` list, the asking client's too (`boltty-cli detach NAME`). Returns `{detached: N}`; with `detached_window` `never`, `invalid_request` |
| session_show | `tab_id`: takes the session out of this client's `detached` list and makes it its current tab; returns the workspace |
| session_value | `tab_id` (a pane of the session), `key`, optional `value`: sets the value when it is given (an empty one takes it away) and returns `{value}`, null when there is none. A key has 1 to 64 letters, digits, `.`, `_` and `-`, the first a letter or digit; a value has at most 4,096 bytes and no control characters; a 33rd key is `resource_limit`. Values follow the session through renames and updates |
| session_handles | The sessions' handles by tab id, `{handles}`, as the layout file saves them |
| profile_set | `profile` (`"full"` or `"light"`): writes the profile to the settings file and switches the server now; answers `{profile, post_ai, ended_agents}`. To Light it ends what turning AI features off ends (agent grants, waits and connections, ACP agents, AI streams) and counts the ACP agents in `ended_agents`; back to Full AI features follow the config again and grants stay off. `main` writes the top-level `profile`, another instance the `profile` of its entry |
| run_start | `session`, `argv` (a nonempty string array), `cwd` (an existing absolute folder), optional `new` (boolean), `env` (an object of at most 64 strings added to the server's environment), `rows` and `cols` (as for resize, 24 and 80 by default): and `key` (1 to 64 letters, digits or dashes, the caller's own name for this run): queues a run in the runner session `session`, made first with `new`, at `rows` and `cols`, when no session has that name; answers at once with `{run, tab_id}`, `run` an id that no other run of this server has, nor a later one after an update. A session that is not a runner is `not_runner` ("NAME is a shell session; run needs a runner session (boltty-cli run NAME --new makes one)"), a missing one `not_found`. While an update of the server is on its way nothing is queued or made and the answer is `server_updating`: ask the new build again. A `key` the server has seen (it knows the last 1,024, also after an update) queues nothing and gives the run it already has, so a caller that lost the answer can ask again. A session with 256 runs waiting, or whose waiting runs would have more than 16 MiB of words, is `resource_limit`, and nothing is queued. Runs in one session start in turn; `boltty-cli run` uses it |
| run_wait | `session`, optional `run` (its latest by default) and `timeout_ms` (0 to 30,000, default 0): `{run, tab_id, done, exit_code, failed}` once the run ended (`exit_code` is 128 + N for signal N), else `{run, tab_id, done: false, queued}`. With `run`, `session` may also be the runner's pane (`tab_id`), which a rename does not change. An id the session does not have is `not_found`; the server keeps a session's last 16 runs, also through an update |
| run_output | `session` (as for run_wait), `run`, `offset`, `limit` (1 to 1 MiB): a page of the run's masked output, base64 `data`, with `offset`, `start` (the server keeps the last 8 MiB), `total` and `log_file` (the pane's raw log, or null) |
| pane_commands_state / pane_commands_confirm | The `pane_commands` value in force and a loosening read from the file that waits (`{effective, pending, forward_clipboard, forward_clipboard_pending}`, the last two for the setting of that name); confirm `{value}` (and optional `forward_clipboard`) is the window's yes to it |
| session_access_list / session_access_end | The panes holding rights over their own session (`{panes}`); end `{tab_id}` takes a pane's rights back |
| shell_defaults | Server argv, startup cwd and home (home may be null) |
| window_changes | Owner-only change revision; after/timeout_ms (0–30,000, default 1,000); optional tab_id waits for that tab's own generation and adds `finished: true` once its window-started shell has finished; no terminal payload |
| snapshot | Owner-display-masked cells/cursor/images; unconfirmed prefixes remain visible; known_generation/known_images avoid retransfers; known_rows (one `boltty_core::row_hash` per held row) with known_cols, when both match the terminal's size, gets `delta: true` with empty `snapshot.cells` and `changed_rows` as `[row, cells]` pairs; `rows_format: "runs"` (when hello lists it in `rows_formats`) sends the rows compactly instead: `snapshot.cells` empty, no `changed_rows`, and `styles` (`[fg, bg, fg_source, bg_source, inverse, style]` each: colours as `0xRRGGBB` integers, a source `-1` default, `-2` truecolor or `0`..`255` indexed, both `null` with no source) and `rows` (`[row, text, [[count, style_index], ...]]`, `text` one character per cell, the counts adding up to the width; every row, or with known_rows only the changed ones and `delta: true`); any other `rows_format` is `invalid_request` "unknown rows_format"; block_anchors accompanies changed snapshots |
| history | Raw retained history with offset/limit (at most 4096, default 64), total and next_offset |
| scroll | Signed delta; returns display_offset |
| input | Base64 bytes, at most 64 KiB per request; returns {}. While an update of the server takes the terminals over, input waits, here and in `send_key`, `paste`, `session_send` and `clipboard_reply`. When the server is replaced the connection closes, and input without an answer was not typed: send it again to the new build. When the update is called off the input goes on. After 5 s it is `server_updating`, and nothing was typed |
| resize | rows/cols in 1–1000, product at most 250,000, optional `cell_width`/`cell_height`: this client's grid for the pane; returns the pane's `{rows, cols}` after `shared_pane_size` |
| notices | Programs' notifications (OSC 9 and OSC 777) numbered after `after`: `notices` as `{seq, tab_id, title, body}` with title and body masked like the screen, and `last`, the newest number; the newest 64 are kept |
| history_runs | `tab_ids` (at most 4096): the commands that finished in those terminals while this server ran, masked, oldest first, as `runs` of `{tab_id, command, cwd, actor, started_at, exit_code, masked}`, kept in memory (the newest 10,000) also with history off; and `saving`, whether history is saved. The window's history panel lists its own commands from here |
| history_forget | `command`: the server forgets every kept run of exactly that command (after the history panel deleted it from the file); returns {} |
| history_saved | `before` (`[started_at, id]`, or null for the newest): one page of the machine's saved history, newest first, masked, as `runs` of `{command, cwd, actor, started_at, exit_code, masked, instance}`, and `next`, the next page's `before`, null after the last (at most 5,000 runs and about 1 MiB of text a page). The history panel of a window on another machine lists these. A file that cannot be read is `history_failed` with the reason |
| history_folders | `folders` (at most 4096): `repositories`, each folder's repository on the server's machine (its main folder, null outside any), and `home`, the home folder there |
| history_count | `command`: `runs`, how many saved runs of exactly that command the machine's history file holds |
| history_delete | `command`: deletes every saved run of exactly that command from the machine's history file, its text overwritten, and forgets the kept ones; `runs` says how many there were |
| finished_shells | `tab_ids` of terminals whose process, started by the owner, has exited and been read to the end; the window closes their panes. A process an agent started is never listed, so its result stays readable |
| reset | The window's Reset terminal: modes off, text kept; `clear: true` is Reset and clear (full reset, screen and history emptied); returns {} |
| permission_get / permission_set | Read/set allow_agent on one terminal |
| pane_classic | The window's Classic pane: with `classic` (a boolean) the terminal's shell shows its own prompt (true) or none (false) from its next prompt on, whatever `command_input` says; without `classic` (or with `null`) it reads the current mode. Returns `classic`, the mode it has, and `own`, whether that is its own rather than every pane's. A restore after a restart keeps a pane's own mode |
| agent_tool_set | Name (1–256 bytes, no controls) of the agent tool the terminal was opened for; shown by the window as the pane title; returns {} |
| restore_program_check | Whether the command running in a terminal can go on `restore_programs`: `command`, the line as the list would hold it (null when it is not known), and `reason`, null when it can, else the first that applies of `nothing_running`, `agent`, `line_unknown`, `several_lines`, `control_character`, `too_long`, `secret`, `list_full`. A command on the list already has no reason. The window writes the list |
| run_again | Types the command of block `block_id` again, as it was typed, followed by Enter. The reply is empty: a screen gives a block's command with its secrets masked, so the window asks for the run by the block instead of typing the text it has |
| terminal_cwd | Absolute cwd or null; source osc7, proc or null; no guessed directory |
| close_info | `members`: every process in the terminal's session besides its shell, each `{pid, name, argv, state, foreground, seconds}` (`name` is the kernel's name for it, `argv` its first 8 arguments masked like the screen, `state` R, S, D or T, `foreground` whether it is in the terminal's foreground group); `title` the title a program set, or null; the window asks it before a close |
| focus_set | tab_id string or null; publish/clear this owner's focus claim, cleared on disconnect |
| terminal_info | Process cwd/exe and rows/cols, the foreground `program`, and `command_running` (true while a typed command's block is open: OSC 133 C seen, D not yet), and `place` (see `tab_place`) when the user put the tab in a project or group; no process or unavailable data is an error |
| block_events | Completion metadata, including duration/focus at completion; after/limit paging, no terminal text |
| window_search | Literal query up to 256 bytes, optional after {row,col}/backwards; total, selected, snapshot and highlights; joins soft wraps |
| clipboard_events | Drain at most one bounded event according to write/read booleans; write data is base64 |
| clipboard_reply | Single-use request_id and base64 data, up to 64 KiB; bound to original command; returns {} |

OSC 52 writes are capped at 1 MiB; reads require explicit window opt-in. The
headless server does not invoke desktop clipboard helpers. Config and first-owner
handling are described in [configuration](config.md). block_events cursors are
block IDs; evicted cursors return not_found, not the v4 events gap format.

`terminal_info` also returns nullable `program`: the validated foreground process
invocation name (argv[0] basename), so invoking sh through a bash symlink displays
sh. Other arguments are never read into this field. It also returns nullable `title`, the window title the
program set last (OSC 0 or 2), masked like `program`, and nullable
`agent_tool`, the name set by `agent_tool_set` ([agent pane](agent-pane.md)). The existing resolved `exe`
path remains unchanged for callers that need it.

#### Optional cell colour provenance

Existing snapshot fields, including each cell's `ch`, `fg` and `bg`, remain unchanged.
Cells may additionally contain `color_source`; it is omitted when unavailable:

```json
{"ch":"A","fg":[229,229,229],"bg":[0,0,0],"color_source":{"fg":"truecolor","bg":"default","inverse":false}}
```

Each source is `"default"`, `{"indexed":n}` (integer 0–255), or `"truecolor"`.
The source pair describes the original SGR choices; `inverse` records whether
foreground/background were swapped. The existing RGB fields already include that
swap and retain their legacy values. New clients use provenance only at draw time
for theme palettes; truecolour and indexed colours 16–255 keep their RGB values.
Clients without provenance support can keep reading the original RGB fields.
RGB-only cells are never classified by matching their colour values.

### Connection limits

Each connection is served by a thread of the session server's, so the server limits how many it holds at once.
Peers that are not owner-eligible (agents, and any program in a pane) share 32 connections on a Full server and 8 on a
Light one; a connection past them is closed as soon as it is accepted. Owner-eligible peers (the window, which keeps two connections per pane for its
updates) count only against the limit in all, four per terminal `max_terminals` allows plus 64 and never fewer than
1024, so windows can hold many tabs while agents connect. A refused connection is closed without a reply; a client sees the socket end.

### Light servers

A Light server (see [server instances](sessions.md#full-and-light)) offers agents nothing. Every hello names the
server's `profile` (`"full"` or `"light"`); on a Light server a non-owner's v1, v2 and v4 hello answers with
`"capabilities": []`, and every other request a non-owner makes is refused with `permission_denied` and `This server
is a Light instance (NAME): the agent API and AI help are off. Settings > Servers changes its profile.`, v4 `ask`
included, whatever `questions_in_post_ai` says. Commands typed in its panes (below) still work, and so do drivers. The
owner's `ai_models_set`, `ai_ask`, `ai_test` and `agent_start` get the same refusal, `agent_events` answers `{"events":
[], "light": true}`, and AI features stay off: `post_ai {enabled: false}` answers `post_ai: true`. Its v3 hello adds
`"profile": "light"` and `"post_ai": true`. The owner switches it with v3 `profile_set`.

### Drivers

A program in a live pane of another instance that this server lists under `driven_from` (see [Config](config.md#server-instances))
is a driver: without the owner token it may make the requests the session commands need (v3 `hello`, `session_new`,
`session_get`, `session_list`, `session_value`, `session_handles`, `session_detach`, `shell_defaults`, `tab_rename`, `workspace_get`,
`input`, `snapshot`, `history`, `rows`, `run_start`, `run_wait` and `run_output`; v1 `hello`, `list_tabs`,
`close_tab`, `wait`, `get_exit_code` and `get_output`; v4 `hello` and `wait_input`). Its v3 hello answers with
`"driver": true`; a hello that names a `client` or a `window` is refused, since windows are the owner's. Everything else is refused with `permission_denied`: the server, its profile, AI help, windows,
`workspace_set` and agent access. `driven_from` is read for every request, so taking an instance off it ends what an
open connection may do at once. Only the instance whose live pane the program runs in counts: a program that left its
pane (after `setsid`, or one whose pane closed) is no driver, and driving does not pass through a second instance.

An instance that is about to serve a driver asks the pane's own server about the program that leads the driver's
session, as the first line of a connection: `{"v": 3, "id": 1, "op": "pane_program", "pid": 4242, "start": 98765}`, with
`start` from field 22 of `/proc/PID/stat`. The answer is `{"in_pane": true}` when that server started a live pane with
exactly that program, else `{"in_pane": false}`, and the connection closes. Every client of the same user is answered,
and the question takes none of the places for agents. For that, at most 16 connections of programs in panes have their
first line awaited at once, for 1 s each; any other connection takes a place as usual, and this question is answered
there with the error `busy`. The instance that asks refuses its driver when it gets no answer within 1 s, `busy`, or
anything else it does not expect. Only `permission_denied`, which servers before 2.6.6 answer, lets the driver through.

### Commands from inside a pane

A program in a pane is never the owner. With `pane_commands` (see [configuration](config.md)) it may send these v4
operations, tied to the pane its processes come from (a program that left its pane gets none), also while AI features
are off:

| Operation | Use |
| --- | --- |
| session_list | Names and ids, never titles |
| session_rename_own | `name`, optional `current` (must name this pane's session): renames this pane's session |
| session_new | `name`, optional `cwd`, `argv`: a session with agent access off, marked as started from this pane; 8 a minute from all panes, and never the last 8 terminals |
| session_switch / session_detach_own | `name` / nothing: moves or detaches the window whose keyboard focus is in this pane; any other pane is refused |
| session_access | Asks the window, on the pane's question bar, for rights over this pane's session; `{granted}` after a click, no after 60 s |
| session_screen / session_send / session_split / session_close | With those rights, on another pane of the session (`tab_id`): its masked screen lines, base64 input up to 64 KiB, a new pane beside it (`direction` right or down), close it. Never on the asking pane itself |

The rights end when the window takes them back, on Ctrl+Shift+Escape, when the pane closes or leaves the session, on a
server restart and when `pane_commands` no longer allows them.

### Version 4: agent control, events and owner safety controls

input_state, wait_input, screen, send_key and paste require terminal permission.
events is permission-filtered. **audit, revoke_all, resume_agents and post_ai are owner-only**
(after v3 authentication on the same connection). With AI features off, agents are refused,
including at hello; owners authenticate before hello and keep access.

Request: `{"v":4,"id":"1","op":"hello"}` Response: `{"id":"1","ok":true,"result":{"version":4,"profile":"full","capabilities":["agent_control","events","masked_reads","audit","revoke"]}}`
Request: `{"v":4,"id":"1","op":"input_state","tab_id":"t0"}` Response: `{"id":"1","ok":false,"error":{"code":"not_found","message":"unknown tab"}}`
Request: `{"v":4,"id":"1","op":"wait_input","tab_id":"t0","timeout_ms":1000}` Response: `{"id":"1","ok":false,"error":{"code":"not_found","message":"unknown tab"}}`
Request: `{"v":4,"id":"1","op":"screen","tab_id":"t0","history_offset":0,"history_limit":64}` Response: `{"id":"1","ok":false,"error":{"code":"not_found","message":"unknown tab"}}`
Request: `{"v":4,"id":"1","op":"send_key","tab_id":"t0","key":"Enter"}` Response: `{"id":"1","ok":false,"error":{"code":"not_found","message":"unknown tab"}}`
Request: `{"v":4,"id":"1","op":"paste","tab_id":"t0","text":"hello"}` Response: `{"id":"1","ok":false,"error":{"code":"not_found","message":"unknown tab"}}`
Request: `{"v":4,"id":"1","op":"events","after":0,"limit":128,"timeout_ms":0}` Response: `{"id":"1","ok":true,"result":{"events":[],"next_cursor":0,"oldest_cursor":1,"gap":false}}`
Request: `{"v":4,"id":"1","op":"audit","tab_id":"t0","after":0,"limit":128}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"owner operation"}}`
Request: `{"v":4,"id":"1","op":"revoke_all"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"owner operation"}}`
Request: `{"v":4,"id":"1","op":"resume_agents"}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"owner operation"}}`
Request: `{"v":4,"id":"1","op":"post_ai","enabled":true}` Response: `{"id":"1","ok":false,"error":{"code":"permission_denied","message":"owner operation"}}`

| Operation | Successful use / result |
| --- | --- |
| input_state | state running/waiting/exited, waiting boolean, evidence pty_read/pty_poll/prompt/none, command_id, bracketed_paste, bell (the program rang the bell since the last input), alternate_screen (a full-screen program), attention (bells rung and notifications sent since the program started) and line_read: null, or while a program waits for input (pty_read or pty_poll), {program: its name from /proc/<pid>/comm, script: it was started with an argument that is not an option, canonical: the terminal's ICANON, echo: its ECHO}, and foreground: null, or the innermost process of the terminal's foreground group (from the group leader down through its youngest child in the group) as {pid, start: its start time in clock ticks after boot, names: its /proc/<pid>/comm, then the base names of its first argument and of its first argument that is not an option, masked} |
| wait_input | Same state plus timed_out; timeout_ms 0–30,000; revocation cancels the wait |
| screen | lines, cursor, rows, cols and history {total,offset,next_offset,lines}; optional history_offset and history_limit 1–64 |
| send_key | key: Enter, Ctrl-C, Up, Down, Left, Right, Escape, Tab, Backspace, Home, End, Delete, PageUp or PageDown; returns sent byte count |
| paste | UTF-8 text up to 64 KiB; bracketed only when terminal mode enables it; returns sent byte count |
| events | Required after cursor; optional tab_id, kinds (up to 32 event kinds: other events are passed over and do not end the wait), limit 1–128, timeout_ms 0–30,000; returns events, next_cursor, oldest_cursor, gap |
| audit | Required tab_id, optional after/limit 1–128; records, oldest_cursor, next_cursor, evicted |
| revoke_all | Revoke current agent grants, cancel waits and latch agent tab creation; returns revoked count and epoch |
| resume_agents | Clear creation latch only; returns resumed:true; refused while AI features are off |
| post_ai | Required boolean enabled; optional boolean force (default false); returns effective post_ai boolean |
| ask | tab_id, text (1–500 characters, no control characters), options (1–4 names of lower-case letters, digits, `-` and `_`), timeout_ms 1–600,000. Shows the question on that pane and waits; returns `{"answer": OPTION}` for the option the person clicked, or `{"answer": null}` on timeout, AI features turned off, the pane closing or the server stopping. Only a program running in that pane may ask (the connection's process descends from the pane's); refused with AI features off. Nothing answers by itself. `boltty-cli hook ask` is its command-line form |

`post_ai` set means AI features are off. An authenticated owner setting `enabled:true` receives
`{"post_ai":true}`. Turning AI features off revokes agent grants, cancels waits and disconnects agent sockets;
shells and owner connections stay alive. `force:true` keeps AI features off until the server restarts,
even with `enabled:false`. Later `force:false` or config changes cannot clear that force.
Turning AI features on again (without a force) does not restore permissions or clear the revoke latch:
call `resume_agents`, then explicitly grant the needed tab permissions. See [AI features](ai-features.md).

Waiting is observed after a quiet period (200 ms), using a blocked foreground
PTY read (`pty_read`, which includes `splice` from the terminal) or OSC prompt
evidence; silence/sleep alone is not proof of readiness. A foreground program
asleep in an event-loop wait (epoll) whose set watches the terminal for input,
as Node and Python asyncio programs do, counts as `pty_poll` once its output has
been quiet, and nothing typed, for 1 s: a working agent waits the same way
between spinner frames, and its frames come more often than that.
The background observer checks on command/input/output activity and one quiet-period
deadline, then parks. input_state and bounded wait_input calls refresh the evidence.
An events request probes at entry and timeout; a silent readiness transition without
PTY activity is detected on the next request/deadline, not by periodic idle scans.
The event ring retains 1,024 entries with ordered cursors and kinds such as
output_appended, command_finished, waiting_for_input, terminal_closed and agent_started.
A request with tab_id or kinds reports a gap only when an event it would have returned (that tab's, of those kinds)
left the ring before it was read: other tabs' events and kinds not asked for leaving the ring are no gap for it,
whether they came before the request or during its wait. A request with neither reports a gap when any unread event
left the ring.

Who reads the terminal's input is looked for in the pane's own process tree (the session leader's descendants),
not in every process on the machine. The answer is kept for up to 1 s while the terminal's foreground group and the
times of the pane's last output and last input stay the same, so a program that starts reading without any of them
changing is seen within that second.
Output events carry base64 data and offset; replay rechecks permissions. A gap
means lost/invalid cursor history, never silently complete replay.

#### Agents over the Agent Client Protocol

The session server can run a coding agent for a pane as a child process that speaks the Agent Client Protocol
(ACP) on its stdin and stdout. The server owns the process and its transcript, so the agent keeps running when the
window that started it closes, as shells do. Boltty offers the agent no file or terminal access (every ACP client
capability is false) and refuses such requests; the agent uses its own tools, and Boltty only keeps what it reports
and passes on the person's answers to its permission requests. It never answers one by itself.

| Operation | Who | Arguments and result |
| --- | --- | --- |
| agent_start | owner | tab_id, argv (the agent's ACP command, run as given, not through a shell), cwd (an absolute folder). Opens the session there, publishes an `agent_started` event {tab_id, pid} and returns pid. Fails with permission_denied "agents are off (AI features are turned off)" while AI features are off, and busy while the pane's agent still runs |
| agent_prompt | owner | tab_id, text, optional blocks: up to 16 {tab_id, command_id} of finished commands whose output goes into the prompt after the text. The text and the output are masked as for an agent before the agent gets them. Returns once the prompt is sent; fails with permission_denied "agents stopped" after revoke_all until resume_agents |
| agent_transcript | owner, or an agent connection with access to the pane | tab_id; returns entries, pid (null without an agent) and running. An agent connection reads every string masked; the owner reads the entries as they are |
| agent_answer | owner | tab_id, permission_id (the tool call the request is about), option_id (one of the options it offered) |
| agent_cancel | owner | tab_id; sends session/cancel and answers the waiting permission requests "cancelled" |

Entries are `{"kind": ...}` objects in the order they happened: user {text}, text {text} (the agent's message
chunks joined), tool {id, tool, title, status, output}, edit {id, title, status, path, added, removed, diff},
permission {id, title, options [{id, kind, label}], state {state: waiting, answered with option, cancelled or
withdrawn}}, stopped {exit, error} and turn_end {stop_reason}. Tool kinds, statuses, option kinds and stop reasons
use ACP's names. Every change publishes an `agent_update` event {tab_id, index, entry}: the entry at `index` of the
transcript, added or replaced; agent connections get it masked. revoke_all also cancels every agent's turn and
answers its permission requests "cancelled"; turning AI features off cancels every turn and ends every agent
process. Closing the pane ends its agent.

#### Agent events

`agent_events {after, timeout_ms}` (owner only) gives what the window's agent cards and notifications show, from
every pane, numbered from 1 in the order it happened: the events numbered after `after`, oldest first, and `next`,
the number of the last one returned. With none yet it waits up to `timeout_ms` (at most 1000) for one. The newest
256 are kept. Each event is `{id, kind, tab_id, agent, text}`, its text masked as an agent connection reads text:

- `needs_you`: an ACP permission request waits (`permission_id`, `options` [{id, name}], text its title), or a hook
  question opened (`question_id`, `options`, text the question).
- `resolved`: that is over, however it ended (answered, cancelled, withdrawn, timed out).
- `done`: an ACP turn ended (text the last line of its message), an ACP agent exited with status 0, or an agent
  tool's command (the first started in a pane after `agent_tool_set`) ended with status 0; `exit_code`.
- `stopped`: an agent exited otherwise, was killed, or the stop key ended its turn; `exit_code`.

A `stopped` event also says `restartable`: true for an ACP agent, which the owner's `agent_restart {tab_id}` starts again with its `agent_start` arguments (argv, cwd, name), false for an agent tool pane.

`agent` is agent_start's optional `name`, else the agent program's file name; for a hook question or an agent tool
pane, the pane's `agent_tool_set` name. With AI features off none are published.

#### AI help

The session server answers AI help's questions (Ask in the input and the help panel) through a model the user
configured, one conversation per pane. Conversations are saved masked, one private file per conversation, and come back
with a restored pane after a server restart or reboot; closing the pane deletes its file, and conversations unused for
`ai_conversation_days` (default 30) or past `ai_conversation_mib` (default 64 MiB) in all are removed oldest first. Every operation is the owner's: an
agent connection gets permission_denied "owner operation", and never receives `ai_update` events. With AI features off
every one fails with permission_denied "ai help is off (AI features are turned off)" and no model is asked; turning
AI features off, or
revoke_all, closes every open answer.

| Operation | Arguments and result |
| --- | --- |
| ai_models_set | The window's settings: ai_models (name, kind, server or provider, protocol, url, model; never a key), ai_default, ai_ask_model, ai_panel_model, and the [config](config.md#ai-help)'s other ai_* keys. Sent at start and on every change |
| ai_ask | tab_id, feature (ask or panel), text, attach (a command_id of the pane, or null), branch, model (null for the feature's own). Returns {turn}, the answer's index, at once; the answer streams |
| ai_cancel | tab_id; the answer stops and its turn becomes cancelled |
| ai_conversation | tab_id; {id, turns: [{role, feature, text, sent, model, state, error}], cache: {input, read, share}}. id is the conversation's 32 hex digits. A user turn's sent is {shell, folder, branch, lines, block, secrets_hidden}; state is streaming, waiting (a rate-limit wait, with wait {seconds_left, text}), done, failed, cancelled or cut. An answer also carries usage {input, output, cache_read} as the provider counted it, proposed (the command a propose_command call put in the input, or null), tool_calls [{name, input, result, error}] and, when the provider asked for a wait over 60 seconds, retry: true. A compaction shows as a turn {kind: "compaction", text, compaction_id, feature}. cache is the last answer's input and cache-read tokens and the share in percent |
| ai_compact | tab_id; Compact now, with the model that answered last (else the panel's); {id} of the new record once it is made. nothing_to_compact for fewer than two turns, busy while an answer is coming |
| ai_compactions | tab_id; {compactions: [record without its transcript], notice}: each record {format, id, time, trigger (auto, manual, idle or size), pane, cwd, route, window, window_source, levels, last_proposed {command, run}, tokens_before, tokens_after, summary, kept, usage}; notice is null or {kind: "window-full", text, button: "Compact now"} |
| ai_compaction_transcript | tab_id, compaction (a record's id); {turns}: the turns that compaction replaced, masked, read-only |
| ai_window | model; {tokens, source, detected}: the context window in force, source being user, detected or default, and the number the provider reported at its last Test (ai_test), or null |
| ai_clear | tab_id; empties the conversation |
| ai_test | model; {ms, models} from the model's server, or the error |
| ai_key_status | model; {stored, keyring}, keyring being available or missing. Never the key |
| ai_account_status | owner (anthropic, openai, xai, google or local), url, models (names); {stored, keyring, own}: whether the provider's key (or the endpoint's token) is stored for that address, and which named models have a key of their own. Never a key |
| ai_key_remove | owner, url; removes the stored key or endpoint token from the system keyring; returns `{}` |
| ai_provider_test | owner, url, kind (an endpoint's: LM Studio, Ollama or Other), model; one model list from the address with the stored key: {ms, models}, or an error whose code is rejected, refused, no_answer, token, down, failed, no_key or no_keyring and whose message is the card's text |
| ai_signin_start | Optional `provider` (`chatgpt` default, `anthropic`, or `xai`): starts a browser sign-in on a 127.0.0.1 callback listener (`{url, port}`, plus `redirect` for Anthropic) or an xAI device-code sign-in (`{user_code, verification_uri, verification_uri_complete, expires_in, interval}`) |
| ai_signin_code | `provider: "anthropic"`, `code`: finishes a waiting Anthropic sign-in using a pasted code |
| ai_signin_status | Optional `provider` (`chatgpt`, `anthropic`, or `xai`); `{state}`: `none` (with `keyring`), `waiting` (with xAI device fields when waiting on xAI), `signed_in` (with `email`), `ended` (with `email`), `refused` (with `reason`, for xAI accounts not allowed to sign in) or `failed` (with `reason`). Never a token |
| ai_signin_cancel, ai_signin_dismiss | Optional `provider`; ends a waiting attempt (its listener or poller stops), or puts a failed one away |
| ai_signout | Optional `provider`; forgets that provider's sign-in on this computer (its keyring record goes) |

What a request sends is built by the server and masked: the system text the window composed for the model and
feature (ai_systems), the tools when the model calls tools, the earlier turns exactly as they were sent, and the new
turn: the shell's name and the pane's folder in a `<context>` block (unless ai_send_shell_folder is off), the last
ai_context_lines lines of the pane through the strict projection agents get, or an attached block's masked output
instead, and the question. Terminal text goes inside `<terminal_output>` so the model can tell it from the question.
The folder is never in the system text, and earlier turns are never trimmed or rewritten, so each request's tools,
system text and earlier turns are a byte-for-byte prefix of the next one's and the provider's cache is read: Anthropic
requests carry a top-level `cache_control` and one on the last system block, xAI requests a `prompt_cache_key` that is
the conversation's id.

The tools are propose_command (puts one command in the input; nothing runs), read_screen, read_block (by number, 1 the
latest) and get_cwd, in that order. They only read the pane, masked, at most 16 KiB each; any other name gets
`error: no such tool`. After ai_tool_turns tool turns the next request sends `tool_choice` none. A 429 or 529 is
tried again after the reply's `retry-after`, else 1, 2, 4 and 8 seconds, at most ai_retry_max times, each second of a
wait published as `ai_wait` {tab_id, turn, seconds, retry, status, text}; a wait over 60 seconds is not waited. The
tokens in use are the provider's count of the last answer plus a token per four bytes of the new question. Before a
question that takes them to ai_compact_at percent of the model's window, when the saved conversation reached its size
limit, or when a conversation over ai_compact_idle_share percent is asked again after ai_compact_idle_minutes, the same
model writes a summary (the same tools and system, the instruction as the last turn, `tool_choice` none), and the
conversation goes on from the summary and its latest turns (up to ai_compact_keep_tokens). With ai_auto_compact off a
question that would pass the window is not sent and the window-full notice stands instead. The record is kept with the
conversation; `ai_compacted` {tab_id, id, turn, trigger, share, window, tokens_before, tokens_after} says it
happened. A command the model put in the input
is published as `ai_propose` {tab_id, turn, command, explain}. A cloud model's key is read from the system keyring
(the provider's item, url `boltty-ai:<provider>@<endpoint>`, else the model's own older item
`boltty-ai:<name>@<endpoint>`), masked from then on like any secret, and sent only to that endpoint, over https
unless the server is on this machine. A signed-in provider's model (ChatGPT, Anthropic or xAI) uses that provider's access token from its keyring record,
refreshed there by one refresher per provider, and sent only to the API it was issued for. Each change to an answer publishes `ai_update` {tab_id,
turn, text, state}, at most every 50 ms while it streams.

Audit is memory-only: 512 records per terminal, bounded history of at most 64
terminal rings plus an _connection ring. Records identify connection/peer ancestry,
Unix-millisecond timestamp, operation, masked arguments and result code. Arguments
are masked before the 8 KiB record limit; auth/capability fields are omitted.
Revoke stops API access, not the underlying command. Owners may explicitly regrant
individual terminals. These APIs are not authentication for a separate OS user.

## Agent-only MCP

Start `boltty-cli mcp [--socket PATH]` as an MCP stdio server. It uses newline-delimited
JSON-RPC, protocol 2024-11-05, initialize/ping/tools/list/tools/call and initialization
notifications. Frames are bounded to 1 MiB. Initialize before listing/calling tools.
Each tool opens a fresh agent connection; it never loads an owner capability.
No owner, v2 block-action, resource or sampling tools are advertised.

The tools are open_tab, run, wait, get_output, list_blocks, list_tabs, close_tab,
input_state, wait_input, screen, send_key, paste and events. Arguments match their
socket counterparts (without v/id/op). Screen/input/event tools use v4; the
others use v1. tools/list exposes exact required fields, limits and key enums.

The following pairs assume MCP initialization has completed and use the same
fresh-server/t0 assumptions as above. Tool results wrap JSON as text content;
socket failures set isError:true and retain a stable error code without echoing
request-bearing diagnostics.

Request: `{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"open_tab","arguments":{"allow_agent":true}}}` Response: `{"jsonrpc":"2.0","id":1,"result":{"content":[{"type":"text","text":"{\"allow_agent\":true,\"tab_id\":\"t1\"}"}],"isError":false}}`
Request: `{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"run","arguments":{"tab_id":"t0","argv":["printf","hello"],"cwd":"/"}}}` Response: `{"jsonrpc":"2.0","id":1,"result":{"content":[{"type":"text","text":"{\"error\":{\"code\":\"not_found\",\"message\":\"Agent operation failed\"}}"}],"isError":true}}`
Request: `{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"wait","arguments":{"tab_id":"t0","command_id":"c1","timeout_ms":1000}}}` Response: `{"jsonrpc":"2.0","id":1,"result":{"content":[{"type":"text","text":"{\"error\":{\"code\":\"not_found\",\"message\":\"Agent operation failed\"}}"}],"isError":true}}`
Request: `{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"get_output","arguments":{"tab_id":"t0","command_id":"c1","offset":0,"limit":64,"encoding":"utf8"}}}` Response: `{"jsonrpc":"2.0","id":1,"result":{"content":[{"type":"text","text":"{\"error\":{\"code\":\"not_found\",\"message\":\"Agent operation failed\"}}"}],"isError":true}}`
Request: `{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"list_blocks","arguments":{"tab_id":"t0","limit":64}}}` Response: `{"jsonrpc":"2.0","id":1,"result":{"content":[{"type":"text","text":"{\"error\":{\"code\":\"not_found\",\"message\":\"Agent operation failed\"}}"}],"isError":true}}`
Request: `{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"list_tabs","arguments":{}}}` Response: `{"jsonrpc":"2.0","id":1,"result":{"content":[{"type":"text","text":"{\"tabs\":[]}"}],"isError":false}}`
Request: `{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"close_tab","arguments":{"tab_id":"t0"}}}` Response: `{"jsonrpc":"2.0","id":1,"result":{"content":[{"type":"text","text":"{\"error\":{\"code\":\"not_found\",\"message\":\"Agent operation failed\"}}"}],"isError":true}}`
Request: `{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"input_state","arguments":{"tab_id":"t0"}}}` Response: `{"jsonrpc":"2.0","id":1,"result":{"content":[{"type":"text","text":"{\"error\":{\"code\":\"not_found\",\"message\":\"Agent operation failed\"}}"}],"isError":true}}`
Request: `{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"wait_input","arguments":{"tab_id":"t0","timeout_ms":1000}}}` Response: `{"jsonrpc":"2.0","id":1,"result":{"content":[{"type":"text","text":"{\"error\":{\"code\":\"not_found\",\"message\":\"Agent operation failed\"}}"}],"isError":true}}`
Request: `{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"screen","arguments":{"tab_id":"t0","history_offset":0,"history_limit":64}}}` Response: `{"jsonrpc":"2.0","id":1,"result":{"content":[{"type":"text","text":"{\"error\":{\"code\":\"not_found\",\"message\":\"Agent operation failed\"}}"}],"isError":true}}`
Request: `{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"send_key","arguments":{"tab_id":"t0","key":"Enter"}}}` Response: `{"jsonrpc":"2.0","id":1,"result":{"content":[{"type":"text","text":"{\"error\":{\"code\":\"not_found\",\"message\":\"Agent operation failed\"}}"}],"isError":true}}`
Request: `{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"paste","arguments":{"tab_id":"t0","text":"hello"}}}` Response: `{"jsonrpc":"2.0","id":1,"result":{"content":[{"type":"text","text":"{\"error\":{\"code\":\"not_found\",\"message\":\"Agent operation failed\"}}"}],"isError":true}}`
Request: `{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"events","arguments":{"after":0,"limit":128,"timeout_ms":0}}}` Response: `{"jsonrpc":"2.0","id":1,"result":{"content":[{"type":"text","text":"{\"events\":[],\"gap\":false,\"next_cursor\":0,\"oldest_cursor\":1}"}],"isError":false}}`

For wire details and safety decisions, see [M5/M6 design](design-m5.md).

<!-- sources: crates/boltty-api/src/lib.rs, crates/boltty-core/src/engine.rs, crates/boltty-core/src/agent.rs, crates/boltty-core/src/actions.rs, crates/boltty-core/src/sessions_pane.rs, crates/boltty-core/src/ai_help.rs, crates/boltty-core/src/ai_context.rs, crates/boltty-core/src/ai_signin.rs, crates/boltty-core/src/handover/mod.rs, crates/boltty-cli/src/mcp.rs -->
