#!/usr/bin/env python3
"""The command list of the one-boltty parity check (P1), and a recorder that runs it on the 2.0 programs.

Usage: parity.py record --old-boltty PATH --old-gui PATH [--out FILE]

2.1 has three programs (Y216 A): `boltty` (the window only), `boltty-cli` (every command) and `boltty-server`.
Every command the 2.0 programs `boltty` and `boltty-gui` took is now `boltty-cli`'s.

Each command runs in a scratch folder with nothing but HOME, the XDG folders, LANG, TERM and a PATH of one private
folder holding only `true` in its environment (so what the machine has installed changes no answer, e.g. agent --list)
(no DISPLAY, no WAYLAND_DISPLAY, no BOLTTY_SOCKET), stdin as listed, 10 s at most. What is recorded for each: the exit
status, stdout and stderr after normalising: the scratch folder's path becomes <WORK>, and the 2.0 program's name
where it names the program (`boltty` or `boltty-gui` followed by a space or a colon, not inside a path) becomes
`boltty-cli`, since 2.1's usage and error texts name `boltty-cli`. The recording is the expected value of P1 for
`boltty-cli`: gate_one_boltty.py runs the same list with it and compares, except for the commands in EXCEPTIONS,
whose 2.1 results are fixed there instead.

The 2.0 programs recorded: the v2.0.2 package's /usr/bin/boltty and /usr/bin/boltty-gui. v2.0.2 to v2.0.3 changed
nothing under crates/, so they are the last 2.0 behaviour.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
RECORDING = HERE / "parity-2.0.json"
SECONDS = 10

# id: (which 2.0 program ran it, its arguments, stdin). "<WORK>" in an argument is the scratch folder.
COMMANDS: dict[str, tuple[str, list[str], str]] = {
    "history": ("boltty", ["history"], ""),
    "history-path": ("boltty", ["history", "path"], ""),
    "history-list": ("boltty", ["history", "list"], ""),
    "history-search": ("boltty", ["history", "search", "nothing-here"], ""),
    "history-bogus": ("boltty", ["history", "bogus"], ""),
    "agent": ("boltty", ["agent"], ""),
    "agent-list": ("boltty", ["agent", "--list"], ""),
    "terminal-colors": ("boltty", ["terminal-colors"], ""),
    "terminal-colors-missing": (
        "boltty",
        ["terminal-colors", "import", "<WORK>/none.palette"],
        "",
    ),
    "import-colors": ("boltty", ["import-colors"], ""),
    "import-colors-missing": ("boltty", ["import-colors", "<WORK>/none.conf"], ""),
    "mcp-post-ai": ("boltty", ["mcp", "--post-ai"], ""),
    "edit": ("boltty", ["edit"], ""),
    "server-status": ("gui", ["server", "status", "--socket", "<WORK>/none.sock"], ""),
    "server-stop": ("gui", ["server", "stop", "--socket", "<WORK>/none.sock"], ""),
    "hook-ask": ("gui", ["hook", "ask", "--pane", "x", "--text", "q"], ""),
    "size": ("gui", ["--size", "10x10"], ""),
    "logo": ("gui", ["+logo", "--then", "true"], ""),
    "print-defaults": ("gui", ["--print-defaults"], ""),
}

# The 2.1 program that takes a command, where it is not boltty-cli: only the window takes --size.
NEW_PROGRAM = {"size": "boltty"}

# Commands whose 2.1 result is fixed here rather than recorded (the contract's written list): id -> (program,
# arguments, the exit status, a regular expression stdout must match in full, one stderr must match in full).
EXCEPTIONS: dict[str, tuple[str, list[str], int, str, str]] = {
    # 2.5 adds instances (`--instance NAME`, `server start`) and `server reset`, with restart's `--end-shells`; the
    # usage line names them. The exit status is 2.0's.
    "server-usage": (
        "boltty-cli",
        ["server"],
        2,
        "",
        (
            r"boltty-cli server: say what to do\n"
            r"usage: boltty-cli \[--instance NAME\] server start\|stop\|restart \[--end-shells\] \[--drop-runs\]\|reset\|status"
            r" \[--socket PATH\]\n"
        ),
    ),
    "cli-version": ("boltty-cli", ["--version"], 0, r"boltty-cli \S+\n", ""),
    "cli-version-short": ("boltty-cli", ["-V"], 0, r"boltty-cli \S+\n", ""),
    "cli-unknown": (
        "boltty-cli",
        ["--bogus"],
        2,
        "",
        r"boltty-cli: unknown argument: --bogus\n",
    ),
    "cli-none": ("boltty-cli", [], 2, "", r"(?s).+"),
    # `connect HOST` (remote hosts, part 3) is the ssh gate's: its behaviour and refusals are fixed there, not here.
    # `attach NAME` (sessions P2b, the text client) exists since 2.1, so the earlier "attaching is not in this version"
    # no longer holds (a decision change, 2026-12-06, Y217 and the sessions plan). In this scratch run no session
    # server runs, so a name gets P2b's no-server refusal (designs/gates-sessions-p2b.md, TC7).
    "cli-attach": (
        "boltty-cli",
        ["attach", "host"],
        1,
        "",
        r"boltty-cli: no session named host\n",
    ),
    "window-version": ("boltty", ["--version"], 0, r"boltty \S+\n", ""),
    "window-unknown": (
        "boltty",
        ["--bogus"],
        2,
        "",
        r"boltty: unknown argument: --bogus\nCommands are in boltty-cli \(boltty-cli --help\)\.\n",
    ),
    "window-server": (
        "boltty",
        ["--server"],
        2,
        "",
        r"boltty: unknown argument: --server\nCommands are in boltty-cli \(boltty-cli --help\)\.\n",
    ),
    "window-command": (
        "boltty",
        ["history"],
        2,
        "",
        r"boltty: unknown argument: history\nCommands are in boltty-cli \(boltty-cli --help\)\.\n",
    ),
    "server-version": ("boltty-server", ["--version"], 0, r"boltty-server \S+\n", ""),
    "server-command": (
        "boltty-server",
        ["history"],
        2,
        "",
        r"boltty-server: unknown argument: history\n",
    ),
}
# The settings 2.1 adds to `--print-defaults`, by name: P1 checks the 2.0 keys and values and that the other keys are
# exactly these (each new setting's value is checked by its own feature's gate).
ADDED_DEFAULTS = (
    "keep_shells_on_upgrade",
    "scrollback_lines",
    "session_list",
    "session_names",
    "shared_pane_size",
    "max_terminals",
    "detached_window",
    "session_menu_entries",
    # Restore after a reboot (the Sessions page's "After a restart" group and the pane command list).
    "pane_commands",
    "restore_scrollback_lines",
    "restore_save_seconds",
    "restore_programs",
    "restore_when",
    "restore_agents",
    # The text client's settings (sessions P2b, Settings > Sessions, "Attached terminals"; 2.1, decided 2026-12-06).
    "attach_prefix",
    "attach_detach_key",
    "attach_split_pane",
    "attach_status_line",
    "attach_prefix_keys",
    "attach_forward_clipboard",
    # Copy mode and extended keys in sessions (2.2).
    "copy_keys",
    "extended_keys",
    "window_copy_mode",
    # The sign-in and prompts plan (2.3): Boltty's default prompt, the global prompt, tools, compaction, retries and
    # saved conversations. The Ask, panel and provider prompts have no default and are not printed.
    "ai_default_prompt",
    "ai_system_prompt",
    "ai_system_prompt_mode",
    "ai_tool_turns",
    "ai_auto_compact",
    "ai_compact_at",
    "ai_compact_keep_tokens",
    "ai_compact_idle_minutes",
    "ai_compact_idle_share",
    "ai_retry_max",
    "ai_conversation_days",
    "ai_conversation_mib",
    # Smooth scrolling (2.4, Settings > General).
    "smooth_scrolling",
    # Windows of one server (2.5): which tabs a window shows, and reopening closed windows at start.
    "window_tabs",
    "reopen_windows",
    # Session logs (2.5, Settings > Sessions): logging, its folder, file size and how long files are kept.
    "log",
    "log_folder",
    # main's own profile (2.5, named servers; docs/config.md).
    "profile",
    "log_file_mib",
    "log_keep_days",
    # Kept output (2.8, Settings > Sessions): of the shell, and of a pane's finished commands.
    "shell_output_mib",
    "finished_output_mib",
    # The window's own buttons where the desktop draws no frame (2.8.1, Settings > General).
    "window_buttons",
)
# 2.0 settings retired since, by name: P1 checks they are gone from `--print-defaults` and does not compare their 2.0
# values. The conversation keeps every turn since 2.3 (compaction instead of a turn and size limit), so the two limits on
# how much of it is sent went on 2026-12-09.
RETIRED_DEFAULTS = (
    "ai_history_turns",
    "ai_history_kib",
)

# boltty-cli --help names each of these (checked by gate_one_boltty.py).
HELP_WORDS = (
    "--socket",
    "--config",
    "--post-ai",
    "--version",
    "history",
    "agent",
    "terminal-colors",
    "import-colors",
    "edit",
    "mcp",
    "hook ask",
    "server stop",
    "server restart",
    "server status",
    "+logo",
    "--print-defaults",
)


def scratch_env(work: Path) -> dict[str, str]:
    for name in ("home", "config", "data", "state", "cache", "runtime", "bin"):
        (work / name).mkdir(parents=True, exist_ok=True)
    os.chmod(work / "runtime", 0o700)
    (work / "bin/true").symlink_to(shutil.which("true") or "/usr/bin/true")
    return {
        "HOME": str(work / "home"),
        "XDG_CONFIG_HOME": str(work / "config"),
        "XDG_DATA_HOME": str(work / "data"),
        "XDG_STATE_HOME": str(work / "state"),
        "XDG_CACHE_HOME": str(work / "cache"),
        "XDG_RUNTIME_DIR": str(work / "runtime"),
        "PATH": str(work / "bin"),
        "LANG": "C.UTF-8",
        "TERM": "dumb",
    }


def normalise(text: str, work: Path, rename_to: str | None) -> str:
    """The scratch path as <WORK>; with rename_to, the 2.0 program's name (boltty or boltty-gui followed by a space
    or a colon, not inside a path) as the 2.1 program that now takes the command."""
    text = text.replace(str(work), "<WORK>")
    if rename_to:
        text = re.sub(r"(?<![\w/.-])boltty(?:-gui)?(?=[ :])", rename_to, text)
    return text


def run_one(
    binary: Path,
    argv: list[str],
    stdin: str,
    rename_to: str | None = None,
    extra_env: dict[str, str] | None = None,
) -> dict:
    """Runs one command in a fresh scratch folder; returns {"exit", "stdout", "stderr"}, normalised."""
    work = Path(tempfile.mkdtemp(prefix="boltty-parity-"))
    try:
        env = {**scratch_env(work), **(extra_env or {})}
        args = [a.replace("<WORK>", str(work)) for a in argv]
        try:
            done = subprocess.run(
                [str(binary), *args],
                input=stdin,
                env=env,
                cwd=work / "home",
                capture_output=True,
                text=True,
                timeout=SECONDS,
                check=False,
            )
            code, out, err = done.returncode, done.stdout, done.stderr
        except subprocess.TimeoutExpired as late:
            code = "timeout"
            out = (
                (late.stdout or b"").decode()
                if isinstance(late.stdout, bytes)
                else (late.stdout or "")
            )
            err = (
                (late.stderr or b"").decode()
                if isinstance(late.stderr, bytes)
                else (late.stderr or "")
            )
        return {
            "exit": code,
            "stdout": normalise(out, work, rename_to),
            "stderr": normalise(err, work, rename_to),
        }
    finally:
        shutil.rmtree(work, ignore_errors=True)


def record(old_boltty: Path, old_gui: Path, out: Path) -> None:
    results = {}
    for ident, (which, argv, stdin) in COMMANDS.items():
        binary = old_boltty if which == "boltty" else old_gui
        program = NEW_PROGRAM.get(ident, "boltty-cli")
        results[ident] = {
            "program": program,
            "argv": argv,
            "stdin": stdin,
            **run_one(binary, argv, stdin, program),
        }
    data = {
        "recorded_from": {"boltty": old_boltty.name, "boltty-gui": old_gui.name},
        "commands": results,
    }
    out.write_text(
        json.dumps(data, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
    )


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Record the P1 parity list on the 2.0 programs."
    )
    sub = parser.add_subparsers(dest="what", required=True)
    rec = sub.add_parser("record")
    rec.add_argument("--old-boltty", type=Path, required=True)
    rec.add_argument("--old-gui", type=Path, required=True)
    rec.add_argument("--out", type=Path, default=RECORDING)
    args = parser.parse_args()
    record(args.old_boltty.resolve(), args.old_gui.resolve(), args.out)
    print(f"recorded {len(COMMANDS)} commands into {args.out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
