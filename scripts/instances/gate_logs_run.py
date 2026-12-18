#!/usr/bin/env python3
"""Gate for per-instance masked logs and `boltty-cli run` (G1 to G16).

Usage:
  gate_logs_run.py [--app WINDOW] [--bin DIR] [--only G1,G3] [--fault NAME]
                   [--cpu-warm SECONDS] [--cpu-duration SECONDS]
                   [--manual-ok] [--keep]

Every check runs inside a private sandbox (HOME, XDG folders, runtime folder)
and never touches the user's own session server or desktop display.

Checks, expected results fixed before the build:
  G1  run-exit-and-signal    `run s --new -- sh -c 'printf hello; exit 3'` prints
                             exact `hello` with exit 3; signal termination exits 128+N.
  G2  run-stdin-bash-cwd     `run s --new -c DIR -` runs `bash -c` in DIR with
                             stdin `/dev/null` (no keyboard).
  G3  run-per-session-queue  two runs on one session serialize in start order;
                             two runs on separate sessions run in parallel.
  G4  run-timeout-and-result `-t 1` on `sleep 3` exits 124 with `[still running ...]`
                             and keeps child alive; `--result` collects output and exit 0;
                             `--no-wait` returns 0 immediately.
  G5  run-refuses-shell      `run` on an interactive shell session exits 2 with exact
                             message and leaves the shell PID alive and unchanged.
  G6  logs-masked-always     `commands.log` records exit 0, exit 1 and masked secrets;
                             `raw/t*.log` keeps output with secrets masked; 50 ms scanner
                             finds zero unmasked secrets in any log file at any moment.
  G7  logs-rotate-and-keep   `log_file_mib=1` rotates `.1`, `.2` without deleting;
                             `log_keep_days=1` removes a 3-day-old folder at start and
                             keeps today's folder.
  G8  logs-rename-and-modes  renaming a session renames its log folder and keeps writing
                             there; folders are mode 0700 and files mode 0600 under umask 022.
  G9  logs-cpu-overhead      20-pane redraw+flood load (8 busy: 1 flood + 7 at 30 Hz):
                             server CPU with `commands_and_output` within 10% of `log=off`.
  G10 logs-low-disk-pause    under 1 GiB free (unprivileged tmpfs), logging pauses with
                             notice while server and shells keep running and no file is
                             deleted; remounting above 2 GiB resumes logging.
  G11 run-limits-and-env     rejects bad `-t`, missing command, >1 MiB stdin (exit 2);
                             caps stdout at 8 MiB with notice while log keeps full output;
                             forwards only PATH, HOME, LANG from caller env.
  G12 logs-symlink-and-auth  symlinks planted at log dir or `commands.log` are never
                             followed (`O_NOFOLLOW`); non-owner pane on another instance
                             is refused `run` with `permission_denied`.

  G13 run-git-log-no-pager   (Y321 A) `git log --oneline --color=auto` over a 2,000-commit scratch repository
                             through `run -t 20` exits 0 within 10 s, prints no ESC byte and exactly
                             2,000 lines, the first `... commit 2000`.
  G14 run-pagers-are-cat     inside a run PAGER, GIT_PAGER, MANPAGER, SYSTEMD_PAGER and GH_PAGER are
                             each exactly `cat` and TERM is `dumb`.
  G15 run-tty-keeps-terminal with `run --tty` none of the five is set and TERM is `xterm-256color`.
  G16 run-note-last-line     `run -t 1` exits 124 and its last stdout line is exactly
                             `[still running after 1 s; last line: TEXT; boltty-cli run --result S]`, TEXT the
                             last non-empty line so far as a terminal shows it: `echo first; printf 'step 2 of
                             3\\r'; printf (bold) 'step 3 of 3\\n'` gives `step 3 of 3`; a 254-character line
                             gives its last 200 characters; `printf 'abcdef\\rXY'` gives `XYcdef`; with nothing
                             printed the note is `[still running after 1 s; boltty-cli run --result S]`.

Planted faults (BOLTTY_CONTROL_FAULT), each failing its named check:
  run-exit-lost              G1
  run-has-stdin              G2
  run-queue-global           G3
  run-timeout-kills          G4
  run-replaces-shell         G5
  log-unmasked               G6
  log-deletes-old            G7
  log-folder-not-renamed     G8
  log-sync-per-byte          G9
  log-fills-disk             G10
  run-env-leaked             G11
  log-follows-link           G12
  run-allows-non-owner       G12
  run-keeps-pager            G13, G14 (a run gets no pager variables and the panes' TERM, as before Y321)
  run-tty-ignored            G15 (--tty runs as a plain run)
  run-note-no-last-line      G16 (the note without the last line)

Prints "PASS Gn name", "FAIL Gn name: why" or "MANUAL Gn name: why" per check,
then "gate-logs-run: PASS" (exit 0) or "gate-logs-run: FAIL ..." (exit 1).
"""

from __future__ import annotations

import argparse
import concurrent.futures
import os
import re
import subprocess
import sys
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import instance_kit as kit
from instance_kit import Bins, Fail, Manual, RpcConn, Sandbox, mode_bits, private_dir, process_alive, until

# ------------------------------------------------------------------ shared helpers

TOKEN_SECRET = "ghp_" + "AbCdEfGhIjKlMnOpQrStUvWxYz0123456789"
ENV_SECRET = "boltty_gate_env_secret_987654321"
ONE_MIB = 1 << 20
EIGHT_MIB = 8 << 20

# Embedded redraw + flood generator matching the CPU rig workload.
LOAD_SCRIPT = r"""
import os, random, sys, time

WORDS = ("reading", "src/main.rs", "tool_call", "Edit", "cargo", "test", "passed", "diff", "+42", "-7", "agent", "ok")
COLOURS = ("\x1b[0m", "\x1b[1;32m", "\x1b[33m", "\x1b[36m", "\x1b[2m", "\x1b[7m")

def redraw(rate):
    rng = random.Random(1)
    out = sys.stdout
    out.write("\x1b[?25l\x1b[2J")
    period, number = 1.0 / rate, 0
    next_at = time.monotonic()
    while True:
        parts = ["\x1b[H", f"\x1b[7m frame {number} \x1b[0m\x1b[K\r\n"]
        for row in range(1, 24):
            line, width = [], 0
            while width < 68:
                word = rng.choice(WORDS)
                line.append(rng.choice(COLOURS) + word)
                width += len(word) + 1
            parts.append(" ".join(line) + "\x1b[0m\x1b[K")
            if row < 23:
                parts.append("\r\n")
        out.write("".join(parts))
        out.flush()
        number += 1
        next_at += period
        pause = next_at - time.monotonic()
        if pause > 0:
            time.sleep(pause)
        else:
            next_at = time.monotonic()

def flood():
    out = sys.stdout
    number = 0
    while True:
        out.write("".join(f"flood line {number + i} {(number + i) * 7919 % 100003}\n" for i in range(64)))
        out.flush()
        number += 64

mode = sys.argv[1]
if mode == "redraw":
    redraw(float(sys.argv[2]))
elif mode == "flood":
    flood()
"""


def _write_light_config(
    sb: Sandbox,
    instance: str = "agents",
    *,
    log: str = "commands_and_output",
    log_folder: Path | None = None,
    log_file_mib: int | None = None,
    log_keep_days: int | None = None,
    extra_instances: list[dict[str, object]] | None = None,
) -> Path:
    cfg: dict[str, object] = {}
    if log_folder is not None:
        cfg["log_folder"] = str(log_folder)
    if log_file_mib is not None:
        cfg["log_file_mib"] = log_file_mib
    if log_keep_days is not None:
        cfg["log_keep_days"] = log_keep_days
    instances: list[dict[str, object]] = [{"name": instance, "profile": "light", "log": log}]
    if extra_instances:
        instances.extend(extra_instances)
    return sb.write_config(cfg, instances=instances)


def _find_session_dirs(base: Path, suffix: str | None = None) -> list[Path]:
    if not base.is_dir():
        return []
    dirs = [p for p in sorted(base.iterdir()) if p.is_dir()]
    if suffix is not None:
        dirs = [p for p in dirs if p.name.endswith(f"-{suffix}")]
    return dirs


def _server_cpu_seconds(pid: int) -> float:
    """Reads total user+system CPU seconds of `pid` from /proc/<pid>/stat."""
    stat_text = Path(f"/proc/{pid}/stat").read_text(encoding="utf-8")
    fields = stat_text.rsplit(")", 1)[1].split()
    utime = int(fields[11])
    stime = int(fields[12])
    ticks_per_sec = float(os.sysconf("SC_CLK_TCK"))
    return (utime + stime) / ticks_per_sec


def _unshare_tmpfs_works() -> bool:
    """Returns True if unprivileged `unshare -r -m` can mount tmpfs."""
    cmd = (
        'd=$(mktemp -d) && mount -t tmpfs -o size=16M,mode=0700 tmpfs "$d" '
        '&& umount -l "$d" && mount -t tmpfs -o size=2500M,mode=0700 tmpfs "$d" '
        '&& umount -l "$d" && rmdir "$d"'
    )
    probe = subprocess.run(
        ["unshare", "-r", "-m", "sh", "-c", cmd],
        capture_output=True,
        text=True,
        timeout=10,
        check=False,
    )
    return probe.returncode == 0


# ------------------------------------------------------------------ G1 to G5: boltty-cli run


def check_g1(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """G1: `run s --new -- sh -c 'printf hello; exit 3'` prints exact `hello` and exits 3; signal exits 128+N."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        _write_light_config(sb, "agents")
        res = sb.cli("--instance", "agents", "run", "s", "--new", "--", "sh", "-c", "printf hello; exit 3")
        if res.returncode != 3:
            raise Fail(f"expected exit 3, got {res.returncode} (stdout={res.stdout!r}, stderr={res.stderr!r})")
        if res.stdout != "hello":
            raise Fail(f"expected stdout 'hello', got {res.stdout!r}")

        sig = sb.cli("--instance", "agents", "run", "s", "--", "sh", "-c", "kill -TERM $$")
        if sig.returncode != 143:
            raise Fail(f"expected signal exit 143 (128+15), got {sig.returncode} (stderr={sig.stderr!r})")


def check_g2(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """G2: `run s -` runs bash -c in caller/specified dir with stdin /dev/null."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        _write_light_config(sb, "agents")
        target_dir = private_dir(sb.work / "g2dir")
        script = 'echo "$0"; pwd; read x; echo "[$x]"\n'

        res_c = sb.cli("--instance", "agents", "run", "s", "--new", "-c", str(target_dir), "-", stdin=script)
        if res_c.returncode != 0:
            raise Fail(f"run -c failed ({res_c.returncode}): {res_c.stderr!r}")
        lines = [line.strip() for line in res_c.stdout.strip().splitlines()]
        if len(lines) != 3 or not lines[0].endswith("bash") or lines[1] != str(target_dir) or lines[2] != "[]":
            raise Fail(f"unexpected stdout for run -c -: {lines!r}")

        res_cwd = sb.cli("--instance", "agents", "run", "s", "-", stdin=script, cwd=target_dir)
        if res_cwd.returncode != 0:
            raise Fail(f"run from cwd failed ({res_cwd.returncode}): {res_cwd.stderr!r}")
        lines2 = [line.strip() for line in res_cwd.stdout.strip().splitlines()]
        if len(lines2) != 3 or not lines2[0].endswith("bash") or lines2[1] != str(target_dir) or lines2[2] != "[]":
            raise Fail(f"unexpected stdout for run from cwd: {lines2!r}")


def check_g3(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """G3: Per-session queue serializes within one session and runs separate sessions in parallel."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        _write_light_config(sb, "agents")
        # Warm up the instance so startup latency does not skew queue timing.
        warm = sb.cli("--instance", "agents", "run", "q", "--new", "--", "true")
        if warm.returncode != 0:
            raise Fail(f"warmup run failed ({warm.returncode}): {warm.stderr!r}")

        def _timed_run(session: str, label: str, *, create: bool = False) -> tuple[int, str, float]:
            argv = ["--instance", "agents", "run", session]
            if create:
                argv.append("--new")
            argv.extend(["--", "sh", "-c", f"sleep 1; printf {label}"])
            r = sb.cli(*argv, timeout=15.0)
            return r.returncode, r.stdout, time.monotonic()

        with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
            f1 = pool.submit(_timed_run, "q", "1")
            time.sleep(0.05)
            f2 = pool.submit(_timed_run, "q", "2")
            rc1, out1, end1 = f1.result()
            rc2, out2, end2 = f2.result()

        if rc1 != 0 or rc2 != 0 or out1 != "1" or out2 != "2":
            raise Fail(f"same-session runs failed: ({rc1}, {out1!r}), ({rc2}, {out2!r})")
        gap = end2 - end1
        if gap < 0.8:
            raise Fail(f"same-session runs overlapped (second finished {gap:.2f}s after first, expected >= 0.8s)")

        # Create s1 and s2 first so both exist, then run concurrently.
        for name in ("s1", "s2"):
            r = sb.cli("--instance", "agents", "run", name, "--new", "--", "true")
            if r.returncode != 0:
                raise Fail(f"creating runner session {name} failed ({r.returncode}): {r.stderr!r}")

        t0 = time.monotonic()
        with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
            p1 = pool.submit(_timed_run, "s1", "A")
            p2 = pool.submit(_timed_run, "s2", "B")
            rc_a, out_a, end_a = p1.result()
            rc_b, out_b, end_b = p2.result()

        if rc_a != 0 or rc_b != 0 or out_a != "A" or out_b != "B":
            raise Fail(f"parallel runs failed: ({rc_a}, {out_a!r}), ({rc_b}, {out_b!r})")
        elapsed = max(end_a, end_b) - t0
        if elapsed > 1.8:
            raise Fail(f"separate sessions serialized (took {elapsed:.2f}s, expected <= 1.8s)")


def check_g4(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """G4: `-t 1` exits 124 and leaves child running; `--result` collects output; `--no-wait` returns immediately."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        _write_light_config(sb, "agents")
        t0 = time.monotonic()
        res = sb.cli(
            "--instance",
            "agents",
            "run",
            "t",
            "--new",
            "-t",
            "1",
            "--",
            "sh",
            "-c",
            "sleep 3; printf done-after-wait",
            timeout=10.0,
        )
        dt = time.monotonic() - t0
        if res.returncode != 124:
            raise Fail(f"expected exit 124 on timeout, got {res.returncode} (out={res.stdout!r}, err={res.stderr!r})")
        if dt > 2.8:
            raise Fail(f"-t 1 waited too long ({dt:.2f}s)")
        combined = res.stdout + res.stderr
        if "[still running after 1 s;" not in combined or "--result t]" not in combined:
            raise Fail(f"missing timeout hint in output: {combined!r}")

        collect = sb.cli("--instance", "agents", "run", "--result", "t", timeout=10.0)
        if collect.returncode != 0 or collect.stdout != "done-after-wait":
            raise Fail(
                f"--result failed: rc={collect.returncode}, stdout={collect.stdout!r}, stderr={collect.stderr!r}"
            )

        t1 = time.monotonic()
        nw = sb.cli(
            "--instance",
            "agents",
            "run",
            "t",
            "--no-wait",
            "--",
            "sh",
            "-c",
            "sleep 1; printf nowait-ok; exit 5",
            timeout=10.0,
        )
        nw_dt = time.monotonic() - t1
        if nw.returncode != 0 or nw_dt > 0.8:
            raise Fail(f"--no-wait failed: rc={nw.returncode}, dt={nw_dt:.2f}s, stderr={nw.stderr!r}")

        collect2 = sb.cli("--instance", "agents", "run", "--result", "t", timeout=10.0)
        if collect2.returncode != 5 or collect2.stdout != "nowait-ok":
            raise Fail(
                f"--result after --no-wait failed: rc={collect2.returncode}, "
                f"stdout={collect2.stdout!r}, stderr={collect2.stderr!r}"
            )


def check_g5(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """G5: `run` on an interactive shell session exits 2 with exact message and leaves shell PID alive."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        _write_light_config(sb, "agents")
        created = sb.cli("--instance", "agents", "new", "-d", "-s", "work")
        if created.returncode != 0:
            raise Fail(f"creating shell session work failed ({created.returncode}): {created.stderr!r}")

        pid_file = sb.work / "shell.pid"
        sb.cli("--instance", "agents", "send", "work", "--text", f"echo $$ > {pid_file}", "--keys", "Enter")
        until(lambda: pid_file.exists() and pid_file.read_text().strip().isdigit(), "shell did not write its PID")
        shell_pid = int(pid_file.read_text().strip())

        refused = sb.cli("--instance", "agents", "run", "work", "--", "echo", "nope")
        expected = "work is a shell session; run needs a runner session (boltty-cli run work --new makes one)"
        if refused.returncode != 2:
            raise Fail(f"expected exit 2 on shell session, got {refused.returncode} (stderr={refused.stderr!r})")
        if expected not in refused.stderr:
            raise Fail(f"expected refusal text {expected!r}, got {refused.stderr!r}")
        if not process_alive(shell_pid):
            raise Fail(f"shell PID {shell_pid} died after refused run")


# ------------------------------------------------------------------ G6 to G10: logs


def check_g6(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """G6: `commands.log` and `raw/` record commands/output with secrets masked at every 50 ms sample."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        _write_light_config(sb, "agents", log="commands_and_output")
        sb.start_server(instance="agents", env_extra={"BOLTTY_GATE_SECRET": ENV_SECRET})
        log_root = sb.logs_folder("agents")

        leaks: list[str] = []
        stop_scan = threading.Event()

        def _scanner() -> None:
            while not stop_scan.is_set():
                if log_root.is_dir():
                    for path in log_root.rglob("*"):
                        if path.is_file():
                            try:
                                data = path.read_bytes()
                            except OSError:
                                continue
                            if TOKEN_SECRET.encode() in data:
                                leaks.append(f"TOKEN_SECRET leaked in {path}")
                            if ENV_SECRET.encode() in data:
                                leaks.append(f"ENV_SECRET leaked in {path}")
                time.sleep(0.05)

        thread = threading.Thread(target=_scanner, daemon=True)
        thread.start()
        try:
            r1 = sb.cli("--instance", "agents", "run", "sec", "--new", "--", "echo", "one")
            r2 = sb.cli("--instance", "agents", "run", "sec", "--", "false")
            r3 = sb.cli(
                "--instance",
                "agents",
                "run",
                "sec",
                "--",
                "sh",
                "-c",
                f"printf '%s %s\\n' '{TOKEN_SECRET}' '{ENV_SECRET}'",
            )
            # Also exercise a pane without OSC 133 marks (quiet for 2 s, then exits).
            with RpcConn.connect_owner(sb.socket_path("agents")) as conn:
                opened = conn.call(1, "open_tab", rows=24, cols=80)
                plain_tab = str(opened["tab_id"])
                conn.call(
                    1,
                    "run",
                    tab_id=plain_tab,
                    argv=["sh", "-c", "printf 'plain-no-osc\\n'; sleep 2.5"],
                    cwd=str(sb.home),
                )
            time.sleep(3.0)
        finally:
            stop_scan.set()
            thread.join(timeout=3.0)

        if r1.returncode != 0 or r2.returncode != 1 or r3.returncode != 0:
            raise Fail(f"unexpected exit codes: r1={r1.returncode}, r2={r2.returncode}, r3={r3.returncode}")
        if leaks:
            raise Fail(f"unmasked secret observed during 50 ms scan: {leaks[0]}")

        session_dirs = _find_session_dirs(log_root, "sec")
        if len(session_dirs) != 1:
            raise Fail(f"expected 1 session log dir ending in -sec under {log_root}, found {session_dirs}")
        sdir = session_dirs[0]
        cmd_log = sdir / "commands.log"
        if not cmd_log.is_file():
            raise Fail(f"missing {cmd_log}")
        cmd_text = cmd_log.read_text(encoding="utf-8", errors="replace")

        if TOKEN_SECRET in cmd_text or ENV_SECRET in cmd_text:
            raise Fail("unmasked secret found in commands.log")
        if "typed by run" not in cmd_text:
            raise Fail(f"commands.log missing 'typed by run': {cmd_text[:300]!r}")
        if "== exit 0 in " not in cmd_text or "== exit 1 in " not in cmd_text:
            raise Fail(f"commands.log missing exit 0 / exit 1 records: {cmd_text[:400]!r}")
        if "*****" not in cmd_text:
            raise Fail("commands.log does not contain masked star runs")

        raw_dir = sdir / "raw"
        raw_files = sorted(raw_dir.glob("*.log")) if raw_dir.is_dir() else []
        if not raw_files:
            raise Fail(f"expected raw/*.log under {raw_dir}")
        raw_bytes = b"".join(p.read_bytes() for p in raw_files)
        if b"one" not in raw_bytes:
            raise Fail("raw log missing 'one'")
        if TOKEN_SECRET.encode() in raw_bytes or ENV_SECRET.encode() in raw_bytes:
            raise Fail("unmasked secret found in raw log")

        all_cmds = "\n".join(
            p.read_text(encoding="utf-8", errors="replace") for p in log_root.rglob("commands.log") if p.is_file()
        )
        if "output without a command" not in all_cmds or "plain-no-osc" not in all_cmds:
            raise Fail("missing 'output without a command' record for pane without OSC 133 marks")


def check_g7(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """G7: `log_file_mib=1` rotates `.1`, `.2` without deleting; `log_keep_days=1` prunes 3-day-old folder."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        _write_light_config(sb, "agents", log="commands_and_output", log_file_mib=1, log_keep_days=0)
        sb.start_server(instance="agents")

        # Write ~3.2 MiB of plain lines so raw log rotates at least twice (.1 and .2).
        gen = (
            "python3 -c \"import sys; line='x'*1023+'\\n'; "
            "[sys.stdout.write(line) for _ in range(3300)]\""
        )
        res = sb.cli("--instance", "agents", "run", "rot", "--new", "--", "sh", "-c", gen, timeout=30.0)
        if res.returncode != 0:
            raise Fail(f"3 MiB generator run failed ({res.returncode}): {res.stderr!r}")

        log_root = sb.logs_folder("agents")
        sdirs = _find_session_dirs(log_root, "rot")
        if len(sdirs) != 1:
            raise Fail(f"expected 1 session folder for rot under {log_root}, found {sdirs}")
        raw_dir = sdirs[0] / "raw"

        def _rotated() -> list[Path]:
            if not raw_dir.is_dir():
                return []
            base_logs = sorted(raw_dir.glob("*.log"))
            if not base_logs:
                return []
            base = base_logs[0]
            r1 = Path(f"{base}.1")
            r2 = Path(f"{base}.2")
            return [base, r1, r2] if (r1.is_file() and r2.is_file()) else []

        rotated = until(_rotated, f"expected rotated raw logs (.log, .log.1, .log.2) in {raw_dir}", timeout=5.0)
        max_allowed = ONE_MIB + (64 << 10)
        for path in rotated:
            sz = path.stat().st_size
            if sz > max_allowed:
                raise Fail(f"rotated file {path.name} exceeded 1 MiB + 64 KiB slack ({sz} bytes)")

        # Now stop server, plant a 3-day-old folder and a today folder, set log_keep_days=1, restart server.
        sb.cli("--instance", "agents", "server", "stop")
        old_dir = private_dir(log_root / "2020-01-01-0000-ancient")
        (old_dir / "commands.log").write_text("old\n", encoding="utf-8")
        three_days_ago = time.time() - (3 * 86400)
        os.utime(old_dir / "commands.log", (three_days_ago, three_days_ago))
        os.utime(old_dir, (three_days_ago, three_days_ago))

        non_date_dir = private_dir(log_root / "keep-non-date")
        (non_date_dir / "note.txt").write_text("keep\n", encoding="utf-8")
        os.utime(non_date_dir / "note.txt", (three_days_ago, three_days_ago))
        os.utime(non_date_dir, (three_days_ago, three_days_ago))

        today_dir = private_dir(log_root / "2099-01-01-0000-fresh")
        (today_dir / "commands.log").write_text("fresh\n", encoding="utf-8")

        _write_light_config(sb, "agents", log="commands_and_output", log_file_mib=1, log_keep_days=1)
        sb.start_server(instance="agents")

        until(lambda: not old_dir.exists(), f"3-day-old folder {old_dir} was not removed at start", timeout=5.0)
        if not today_dir.is_dir():
            raise Fail(f"today's folder {today_dir} was wrongly removed by log_keep_days=1")
        if not non_date_dir.is_dir():
            raise Fail(f"non-date-named folder {non_date_dir} was wrongly removed by log_keep_days=1")


def check_g8(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """G8: Session rename renames log folder and keeps writing there; folders 0700 and files 0600 under umask 022."""
    old_umask = os.umask(0o022)
    try:
        with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
            _write_light_config(sb, "agents", log="commands_and_output")
            sb.start_server(instance="agents")

            r1 = sb.cli("--instance", "agents", "run", "alpha", "--new", "--", "echo", "before")
            if r1.returncode != 0:
                raise Fail(f"initial run failed ({r1.returncode}): {r1.stderr!r}")

            ren = sb.cli("--instance", "agents", "rename", "alpha", "beta")
            if ren.returncode != 0:
                raise Fail(f"rename alpha -> beta failed ({ren.returncode}): {ren.stderr!r}")

            r2 = sb.cli("--instance", "agents", "run", "beta", "--", "echo", "after")
            if r2.returncode != 0:
                raise Fail(f"post-rename run failed ({r2.returncode}): {r2.stderr!r}")

            log_root = sb.logs_folder("agents")
            alpha_dirs = _find_session_dirs(log_root, "alpha")
            beta_dirs = _find_session_dirs(log_root, "beta")
            if alpha_dirs:
                raise Fail(f"old alpha log folder still exists after rename: {alpha_dirs}")
            if len(beta_dirs) != 1:
                raise Fail(f"expected 1 renamed beta log folder, found {beta_dirs}")

            cmd_log = beta_dirs[0] / "commands.log"
            text = until(
                lambda: cmd_log.read_text(encoding="utf-8", errors="replace")
                if cmd_log.is_file() and "after" in cmd_log.read_text(encoding="utf-8", errors="replace")
                else "",
                "commands.log in renamed folder did not record post-rename output",
                timeout=5.0,
            )
            if "before" not in text or "after" not in text:
                raise Fail(f"commands.log missing before/after entries: {text!r}")

            for folder in (log_root, beta_dirs[0], beta_dirs[0] / "raw"):
                if not folder.is_dir():
                    raise Fail(f"expected log folder {folder}")
                if mode_bits(folder) != 0o700:
                    raise Fail(f"folder {folder} mode is {oct(mode_bits(folder))}, expected 0o700")
            for file_path in [cmd_log, *(beta_dirs[0] / "raw").glob("*.log")]:
                if mode_bits(file_path) != 0o600:
                    raise Fail(f"file {file_path} mode is {oct(mode_bits(file_path))}, expected 0o600")
    finally:
        os.umask(old_umask)


def _measure_cpu_arm(
    sb: Sandbox,
    instance: str,
    log_mode: str,
    warm_s: float,
    duration_s: float,
) -> tuple[float, int]:
    """Runs the 20-pane (8 busy: 1 flood + 7 redraw 30 Hz) CPU load and returns (cpu_seconds, raw_bytes)."""
    _write_light_config(sb, instance, log=log_mode)
    srv = sb.start_server(instance=instance)
    script_path = sb.work / "load_gen.py"
    script_path.write_text(LOAD_SCRIPT, encoding="utf-8")

    # Quick probe so a build without logging fails immediately instead of waiting warm + duration.
    if log_mode != "off":
        probe = sb.cli("--instance", instance, "run", "probe", "--new", "--", "echo", "cpu-probe")
        if probe.returncode != 0:
            raise Fail(f"CPU arm probe run failed ({probe.returncode}): {probe.stderr!r}")
        log_root = sb.logs_folder(instance)
        until(
            lambda: any(log_root.rglob("*.log")) if log_root.is_dir() else False,
            f"logging ({log_mode}) wrote zero log files under {log_root}",
            timeout=3.0,
        )

    sock = sb.socket_path(instance)
    with RpcConn.connect_owner(sock) as conn:
        for idx in range(20):
            opened = conn.call(1, "open_tab", rows=24, cols=80)
            tab_id = str(opened["tab_id"])
            if idx == 0:
                conn.call(1, "run", tab_id=tab_id, argv=[sys.executable, str(script_path), "flood"], cwd=str(sb.home))
            elif idx < 8:
                conn.call(
                    1,
                    "run",
                    tab_id=tab_id,
                    argv=[sys.executable, str(script_path), "redraw", "30"],
                    cwd=str(sb.home),
                )

    # The spawned pid may be the server's reaper (a server without a systemd unit of its own runs below one), whose
    # CPU is near zero; measure the server itself, as its hello names it.
    server_pid = kit.server_pid_of(sock)
    time.sleep(warm_s)
    c0 = _server_cpu_seconds(server_pid)
    time.sleep(duration_s)
    c1 = _server_cpu_seconds(server_pid)
    srv.stop()
    # Eight busy panes keep a real server well above this; less means the wrong process was measured.
    floor = 0.05 * duration_s
    if c1 - c0 < floor:
        raise Fail(
            f"server pid {server_pid} used {c1 - c0:.2f} s CPU in {duration_s:g} s under load "
            f"(log={log_mode}), below {floor:.2f} s: not the session server's CPU"
        )

    raw_bytes = 0
    log_root = sb.logs_folder(instance)
    if log_root.is_dir():
        raw_bytes = sum(p.stat().st_size for p in log_root.rglob("raw/*.log*") if p.is_file())
    return max(c1 - c0, 0.001), raw_bytes


def check_g9(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """G9: Server CPU with `commands_and_output` is within 10% of `log=off` under redraw+flood load."""
    warm_s = float(ns.cpu_warm)
    duration_s = float(ns.cpu_duration)

    # Run logging-on arm first so builds lacking logging fail in ~3 s instead of waiting a full baseline arm.
    with Sandbox(work / "arm_on", bins, ns.fault, keep=ns.keep) as sb_on:
        cpu_on, raw_bytes = _measure_cpu_arm(sb_on, "agents", "commands_and_output", warm_s, duration_s)
    if raw_bytes == 0:
        raise Fail("logging arm wrote 0 bytes to raw/ during CPU load")

    with Sandbox(work / "arm_off", bins, ns.fault, keep=ns.keep) as sb_off:
        cpu_off, _ = _measure_cpu_arm(sb_off, "agents", "off", warm_s, duration_s)

    ratio = cpu_on / cpu_off
    if ratio > 1.10:
        raise Fail(
            f"logging CPU overhead exceeded 10%: log=on {cpu_on:.3f}s vs log=off {cpu_off:.3f}s "
            f"(ratio {ratio:.3f}x > 1.10x, raw_bytes={raw_bytes})"
        )


def check_g10(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """G10: Free space below 1 GiB pauses logging with notice and deletes nothing; >2 GiB resumes."""
    if not _unshare_tmpfs_works():
        raise Manual("unprivileged unshare -r -m tmpfs mount unavailable on this host")

    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        mount_point = private_dir(sb.work / "small-logs")
        _write_light_config(sb, "agents", log="commands_and_output", log_folder=mount_point)

        # Drive the entire check inside one user+mount namespace so the server sees the 64 MiB tmpfs,
        # then remounts the same tmpfs to 2500 MiB (> 2 GiB free) to verify resume.
        driver = f"""
set -eu
mount -t tmpfs -o size=64M,mode=0700 tmpfs "{mount_point}"
mkdir -m 0700 -p "{mount_point}/agents/2026-01-01-0000-keep"
printf 'keep-me\\n' > "{mount_point}/agents/2026-01-01-0000-keep/commands.log"
chmod 0600 "{mount_point}/agents/2026-01-01-0000-keep/commands.log"

"{bins.server}" --instance agents 2>"{sb.work}/g10-srv.err" &
spid=$!
trap 'kill "$spid" 2>/dev/null || true' EXIT

for _ in $(seq 1 80); do
    [ -S "{sb.socket_path("agents")}" ] && break
    sleep 0.05
done

out1=$("{bins.cli}" --instance agents run low --new -- echo still-works)
[ "$out1" = "still-works" ] || {{ echo "ERR:run1=$out1"; exit 11; }}
[ -f "{mount_point}/agents/2026-01-01-0000-keep/commands.log" ] || {{ echo "ERR:sentinel-deleted"; exit 12; }}

if find "{mount_point}/agents" -path '*-low/*' -size +0c | grep -q .; then
    echo "ERR:wrote-while-below-1gib"
    exit 13
fi

if ! grep -qi "logging paused" "{sb.work}/g10-srv.err"; then
    echo "ERR:no-pause-notice"
    exit 14
fi

umount -l "{mount_point}"
mount -t tmpfs -o size=2500M,mode=0700 tmpfs "{mount_point}"
out2=$("{bins.cli}" --instance agents run low -- echo after-resume)
[ "$out2" = "after-resume" ] || {{ echo "ERR:run2=$out2"; exit 15; }}
sleep 0.4
if ! grep -rq "after-resume" "{mount_point}/agents"; then
    echo "ERR:did-not-resume"
    exit 16
fi
echo "G10_OK"
"""
        proc = subprocess.run(
            ["unshare", "-r", "-m", "bash", "-c", driver],
            env=sb.env(),
            capture_output=True,
            text=True,
            timeout=25.0,
            check=False,
        )
        if proc.returncode != 0 or "G10_OK" not in proc.stdout:
            srv_err = (sb.work / "g10-srv.err").read_text(errors="replace")[-300:] if (sb.work / "g10-srv.err").exists() else ""
            raise Fail(
                f"low-disk check failed (rc={proc.returncode}): "
                f"stdout={proc.stdout.strip()!r} stderr={proc.stderr.strip()!r} srv_err={srv_err!r}"
            )


# ------------------------------------------------------------------ G11 and G12: bad input, limits, attacks


def check_g11(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """G11: Bad flags/stdin >1 MiB exit 2; stdout capped at 8 MiB with notice; caller env isolated."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        _write_light_config(sb, "agents", log="commands_and_output")
        sb.start_server(instance="agents")

        for bad_args in (
            ("--instance", "agents", "run", "b", "--new", "-t", "0", "--", "true"),
            ("--instance", "agents", "run", "b", "--new", "-t", "86401", "--", "true"),
            ("--instance", "agents", "run", "b", "--new"),
        ):
            r = sb.cli(*bad_args)
            if r.returncode != 2:
                raise Fail(f"expected exit 2 for {bad_args}, got {r.returncode} (stderr={r.stderr!r})")

        missing = sb.cli("--instance", "agents", "run", "--result", "does-not-exist")
        if missing.returncode == 0:
            raise Fail("expected non-zero exit for --result on unknown session")

        oversize = "a" * (ONE_MIB + 1024)
        big_in = sb.cli("--instance", "agents", "run", "b", "--new", "-", stdin=oversize)
        if big_in.returncode != 2:
            raise Fail(f"expected exit 2 for >1 MiB stdin script, got {big_in.returncode} (stderr={big_in.stderr!r})")

        env_chk = sb.cli(
            "--instance",
            "agents",
            "run",
            "envtest",
            "--new",
            "--",
            "sh",
            "-c",
            'printf "LEAK=%s\\nHOME=%s\\nLANG=%s\\n" "${BOLTTY_LEAK_TEST:-}" "$HOME" "$LANG"',
            env_extra={"BOLTTY_LEAK_TEST": "should-not-pass"},
        )
        if env_chk.returncode != 0:
            raise Fail(f"env isolation run failed ({env_chk.returncode}): {env_chk.stderr!r}")
        if "LEAK=should-not-pass" in env_chk.stdout:
            raise Fail(f"caller env leaked into run: {env_chk.stdout!r}")
        if f"HOME={sb.home}" not in env_chk.stdout or "LANG=C.UTF-8" not in env_chk.stdout:
            raise Fail(f"PATH/HOME/LANG not preserved in run: {env_chk.stdout!r}")

        # 9 MiB stdout cap check: stdout capped at 8 MiB with notice line, log keeps full output.
        gen9 = (
            "python3 -c \"import sys; chunk='z'*1023+'\\n'; "
            "[sys.stdout.write(chunk) for _ in range(9216)]\""
        )
        big_out = sb.cli("--instance", "agents", "run", "cap", "--new", "--", "sh", "-c", gen9, timeout=30.0)
        if big_out.returncode != 0:
            raise Fail(f"9 MiB output run failed ({big_out.returncode}): {big_out.stderr!r}")
        last_line = big_out.stdout.rstrip("\n").splitlines()[-1] if big_out.stdout else ""
        if not re.match(r"^\[output cut at 8 MiB; the whole of it is in .+\]$", last_line):
            raise Fail(f"missing 8 MiB cut notice on last line, got {last_line!r} (len={len(big_out.stdout)})")
        if len(big_out.stdout.encode("utf-8")) > EIGHT_MIB + 1024:
            raise Fail(f"stdout exceeded 8 MiB cap ({len(big_out.stdout.encode('utf-8'))} bytes)")


def check_g12(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """G12: Symlinks at log paths are never followed (`O_NOFOLLOW`); non-owner pane is refused `run`."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        _write_light_config(
            sb,
            "agents",
            log="commands_and_output",
            extra_instances=[{"name": "other", "profile": "light", "log": "off"}],
        )

        # (a) Plant a symlink at logs/agents pointing to an outside canary folder.
        canary_dir = private_dir(sb.work / "canary-dir")
        logs_base = private_dir(sb.state_home / "boltty" / "logs")
        os.symlink(canary_dir, logs_base / "agents")

        sb.start_server(instance="agents")
        r = sb.cli("--instance", "agents", "run", "sym", "--new", "--", "echo", "hello-sym")
        if r.returncode != 0:
            raise Fail(f"run failed when log dir was symlinked ({r.returncode}): {r.stderr!r}")
        if list(canary_dir.iterdir()):
            raise Fail(f"server followed symlinked log dir into canary: {list(canary_dir.iterdir())}")

        # (b) From inside a pane of non-driver instance `other`, try `boltty-cli --instance agents run`.
        sb.start_server(instance="other")
        helper = f"""
import json, subprocess, sys
out_path = sys.argv[1]
proc = subprocess.run(
    [{str(bins.cli)!r}, "--instance", "agents", "run", "pwn", "--new", "--", "echo", "pwned"],
    capture_output=True, text=True, timeout=10, check=False,
)
with open(out_path, "w", encoding="utf-8") as fh:
    json.dump({{"rc": proc.returncode, "stdout": proc.stdout, "stderr": proc.stderr}}, fh)
"""
        data, _ = kit.run_python_in_pane(sb.socket_path("other"), helper, sb.work / "non_owner_run.json")
        if data["rc"] == 0 or "pwned" in data["stdout"]:
            raise Fail(f"non-owner pane was allowed to run on agents: {data}")
        listed = sb.cli("--instance", "agents", "ls")
        if "pwn" in listed.stdout.splitlines():
            raise Fail("non-owner run created session 'pwn' on agents")


# ------------------------------------------------------------------ entrypoint


PAGER_VARS = ("PAGER", "GIT_PAGER", "MANPAGER", "SYSTEMD_PAGER", "GH_PAGER")
G13_COMMITS = 2000
G13_SECONDS = 10.0
SHOW_PAGERS = (
    'printf "%s|%s|%s|%s|%s|%s\\n" '
    + " ".join(f'"${{{name}-unset}}"' for name in PAGER_VARS)
    + ' "${TERM-unset}"'
)


def _commit_repo(path: Path, commits: int) -> None:
    """A git repository with `commits` commits on master, written by fast-import (no identity or hooks needed)."""
    env = {
        "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
        "HOME": str(path.parent),
        "GIT_CONFIG_NOSYSTEM": "1",
        "GIT_CONFIG_GLOBAL": os.devnull,
    }
    subprocess.run(["git", "init", "-q", "-b", "master", str(path)], env=env, check=True)
    stream = []
    for n in range(1, commits + 1):
        message = f"commit {n}\n"
        stream.append(
            f"commit refs/heads/master\nmark :{n}\ncommitter Gate <gate@example.invalid> {1700000000 + n} +0000\n"
            f"data {len(message)}\n{message}" + (f"from :{n - 1}\n" if n > 1 else "") + "\n"
        )
    subprocess.run(
        ["git", "-C", str(path), "fast-import", "--quiet"], input="".join(stream).encode(), env=env, check=True
    )


def check_g13(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """G13: `git log` over 2,000 commits through run returns at once, plain, whole (no pager waits, no colour)."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        _write_light_config(sb, "agents")
        sb.start_server(instance="agents")
        repo = sb.work / "g13repo"
        _commit_repo(repo, G13_COMMITS)
        started = time.monotonic()
        log = sb.cli(
            "--instance", "agents", "run", "g", "--new", "-t", "20", "-c", str(repo), "--",
            "git", "log", "--oneline", "--color=auto",
            timeout=40.0,
        )
        took = time.monotonic() - started
        if log.returncode != 0:
            raise Fail(f"git log through run: exit {log.returncode} after {took:.1f} s (a pager waiting?): "
                       f"{log.stdout[-200:]!r}")
        if took > G13_SECONDS:
            raise Fail(f"git log through run took {took:.1f} s, limit {G13_SECONDS:g} s")
        if "\x1b" in log.stdout:
            raise Fail(f"git log through run printed escape codes: {log.stdout[:120]!r}")
        lines = log.stdout.rstrip("\n").split("\n")
        if len(lines) != G13_COMMITS or not lines[0].endswith(f"commit {G13_COMMITS}"):
            raise Fail(f"git log through run gave {len(lines)} lines, first {lines[0][:60]!r}, want {G13_COMMITS}")


def check_g14(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """G14: inside a run the five pager variables are exactly `cat` and TERM is `dumb`."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        _write_light_config(sb, "agents")
        got = sb.cli("--instance", "agents", "run", "e", "--new", "--", "sh", "-c", SHOW_PAGERS)
        want = "|".join(["cat"] * len(PAGER_VARS)) + "|dumb"
        if (got.returncode, got.stdout.strip()) != (0, want):
            raise Fail(f"pagers and TERM in a run: exit {got.returncode}, {got.stdout.strip()!r}, want {want!r}")


def check_g15(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """G15: `run --tty` keeps the full terminal: TERM=xterm-256color and none of the five pager variables set."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        _write_light_config(sb, "agents")
        got = sb.cli("--instance", "agents", "run", "t", "--new", "--tty", "--", "sh", "-c", SHOW_PAGERS)
        want = "|".join(["unset"] * len(PAGER_VARS)) + "|xterm-256color"
        if (got.returncode, got.stdout.strip()) != (0, want):
            raise Fail(f"pagers and TERM in a --tty run: exit {got.returncode}, {got.stdout.strip()!r}, want {want!r}")


G16_CASES = (
    # (session, the run's script, the note's last-line text or None for the old form)
    ("s16a", "echo first; printf 'step 2 of 3\\r'; printf '\\033[1mstep 3 of 3\\033[0m\\n'; sleep 5", "step 3 of 3"),
    ("s16b", "sleep 5", None),
    ("s16c", "printf '%s\\n' \"$(printf 'a%.0s' $(seq 250))TAIL\"; sleep 5", "a" * 196 + "TAIL"),
    ("s16d", "printf 'abcdef\\rXY'; sleep 5", "XYcdef"),
)


def check_g16(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """G16: -t's note names the run's last line so far: escapes out, a carriage return overwriting, the last 200
    characters; with nothing printed it keeps the old form."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        _write_light_config(sb, "agents")
        sb.start_server(instance="agents")
        problems = []
        for session, script, last in G16_CASES:
            got = sb.cli("--instance", "agents", "run", session, "--new", "-t", "1", "--", "sh", "-c", script,
                         timeout=30.0)
            if last is None:
                want = f"[still running after 1 s; boltty-cli run --result {session}]"
            else:
                want = f"[still running after 1 s; last line: {last}; boltty-cli run --result {session}]"
            note = got.stdout.rstrip("\n").split("\n")[-1] if got.stdout else ""
            if got.returncode != 124 or note != want:
                problems.append(f"{session}: exit {got.returncode}, note {note[:240]!r}, want {want[:240]!r}")
        if problems:
            raise Fail("G16 " + "; ".join(problems))


CHECKS = [
    ("G1", "run-exit-and-signal", check_g1),
    ("G2", "run-stdin-bash-cwd", check_g2),
    ("G3", "run-per-session-queue", check_g3),
    ("G4", "run-timeout-and-result", check_g4),
    ("G5", "run-refuses-shell", check_g5),
    ("G6", "logs-masked-always", check_g6),
    ("G7", "logs-rotate-and-keep", check_g7),
    ("G8", "logs-rename-and-modes", check_g8),
    ("G9", "logs-cpu-overhead", check_g9),
    ("G10", "logs-low-disk-pause", check_g10),
    ("G11", "run-limits-and-env", check_g11),
    ("G12", "logs-symlink-and-auth", check_g12),
    ("G13", "run-git-log-no-pager", check_g13),
    ("G14", "run-pagers-are-cat", check_g14),
    ("G15", "run-tty-keeps-terminal", check_g15),
    ("G16", "run-note-last-line", check_g16),
]


def _extra_args(parser: argparse.ArgumentParser) -> None:
    parser.add_argument("--cpu-warm", type=float, default=5.0, help="G9 warmup seconds per arm (default 5)")
    parser.add_argument("--cpu-duration", type=float, default=15.0, help="G9 measurement seconds per arm (default 15)")


def main() -> int:
    parser = kit.make_arg_parser("Gate for Boltty 2.5 logs and boltty-cli run (G1 to G16)", extra=_extra_args)
    ns = parser.parse_args()
    return kit.run_suite("gate-logs-run", "BOLTTY_LOGS_RUN_WORK", "boltty-logs-run-", CHECKS, ns)


if __name__ == "__main__":
    sys.exit(main())
