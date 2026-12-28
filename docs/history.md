# Saved history

Boltty keeps every command across restarts in one SQLite file: the command line,
where and when it ran, who ran it, its exit code and duration, and its output.

## The file

`$XDG_DATA_HOME/boltty/history.sqlite3`, or `$HOME/.local/share/boltty/history.sqlite3`
when XDG_DATA_HOME is unset or empty. The file is owner-only (0600) in an owner-only
directory (0700). `boltty-cli history path` prints it.

The session server is the only writer. It saves a command when its block ends (the
shell's end marker, a new prompt, or the shell exiting). When the server stops, running
commands are saved as interrupted (no exit code, no duration).

- **Secrets never reach the disk.** Commands and output are stored as the strict
  masking policy shows them: each secret becomes stars of the same length. The column
  `masked` is 1 for a command the masker changed; the history panel leaves those out.
  A file from before the column existed gets it on first opening, set where the command
  holds eight or more stars in a row.
- **Who ran it:** `you` for lines you typed, or the agent's `client_name` (from its v4
  hello) when the agent's paste or key submitted the line.
- **Agent actions:** the table `agent_events` keeps each acting agent request (paste,
  send_key, run and the like, not reads) with its masked arguments. Deleting a command
  also deletes the agent actions that led to it.
- **Output** is capped at `history_output_kib` KiB per command; `output_truncated`
  says when anything was cut.
- **Retention:** at server start and then daily, commands older than `history_days`
  days are deleted. 0 keeps everything.
- **Off:** `<history>false</history>` in `config.xml` creates no file and writes nothing. All three keys apply
  live; see [Configuration](config.md).
- **A broken file** (not a readable SQLite database) is renamed to
  `history.sqlite3.broken-<unix seconds>` unchanged, a fresh file is started, and Recent
  shows one notice. **A newer file** (written by a later Boltty) is left untouched for
  that run, with one notice.

The command input offers saved commands with Up and as grey text; see
[Command input](terminal.md#command-input). Ctrl+R searches all of them.

Agents have no access to saved history. A window on another machine reads and deletes the history of the machine it is
connected to, through that machine's session server, and never its own computer's.
It takes at most the newest 100,000 commands (16 MiB) and 20 seconds, and says when it shows only a part.

## Command line

The commands read the file directly; no server is needed.

| Command | Effect |
| --- | --- |
| `boltty-cli history path` | Prints the file path |
| `boltty-cli history [list] [--limit N] [--json]` | Newest N (default 50) commands, oldest first |
| `boltty-cli history search TEXT [--limit N] [--json]` | Commands whose command line or output contains TEXT as a phrase |
| `boltty-cli history show ID` | One command with its whole stored output |
| `boltty-cli history export [--format json\|csv\|markdown] [--output FILE]` | Every command; an output file is owner-only |
| `boltty-cli history delete ID...` | Deletes commands; their text is overwritten in the file |
| `boltty-cli history clear [--before YYYY-MM-DD]` | Deletes everything, or what started before that UTC date |

Exit codes: 0 done, 1 error, 2 bad arguments.

JSON rows (and the CSV header) have exactly these keys:
`id, session_id, started_at, cwd, actor, command, exit_code, duration_ms, complete,
output, output_truncated`. `started_at` is Unix milliseconds (UTC); `complete` and
`output_truncated` are booleans.

`delete` and `clear` rewrite the search index and checkpoint the write-ahead log, with
SQLite's `secure_delete` on, so deleted text is left neither in the database nor in its log.

## Other tools

Any SQLite tool can read the file: `sqlite3 "$(boltty-cli history path)"`. The tables are
`sessions`, `commands` and `agent_events`; `commands_fts` is an FTS5 index kept in step
by triggers. `PRAGMA user_version` is the schema version (2).

<!-- sources: crates/boltty-core/src/history.rs, crates/boltty-cli/src/history_cli.rs, crates/boltty-state/src/config.rs, crates/boltty-core/src/platform/linux.rs -->
