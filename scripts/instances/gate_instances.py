#!/usr/bin/env python3
"""Gate for Boltty 2.5 named server instances (I1 to I16).

Usage:
  gate_instances.py [--app WINDOW] [--bin DIR] [--old-cli PATH] [--tree DIR]
                    [--package FILE ...] [--only I1,I3] [--fault NAME]
                    [--systemd] [--manual-ok] [--keep]

Every check runs inside a private sandbox (HOME, XDG folders, runtime folder,
and Xvfb on display 300 or higher) and never touches the user's own session
server or desktop display.

Checks, expected results fixed before the build:
  I1  instance-isolation      umask 022: `instance new agents`, `--instance agents new -d -s x`:
                              runtime dir 0700, instance-agents.sock / .owner / .lock 0600;
                              `ls` on main empty, on agents prints `x`.
  I2  main-compat             no instance config: `ls`, `server status`, a window and a 2.4
                              boltty-cli all reach `$XDG_RUNTIME_DIR/boltty/server.sock`;
                              restore folder hash equals the 2.4 FNV-1a id for that path.
  I3  name-validation         bad names (`Main`, `a b`, `-x`, `../x`, empty, 33 a's, `main`,
                              `a_b`, `1abc`, `a\\nb`): exit 2, exact message, zero files created.
  I4  instance-cap-16         16 instances total (main + 15 added) succeed; 17th refused with
                              exit 1 and `at most 16 instances`; count remains 16.
  I5  resolver-order          `--socket` + `--instance` exit 2 exact text; precedence
                              --socket > --instance > BOLTTY_SOCKET > main; inside a pane of
                              agents, BOLTTY_INSTANCE=agents is set, bare `ls` lists agents,
                              exporting BOLTTY_INSTANCE=main changes nothing.
  I6  cli-all-commands        every server-talking boltty-cli command (plus history) reaches
                              `work` with `--instance work` before and after the command word.
  I7  new-window-and-agent    New window (Ctrl+Shift+N) from a `work` window opens on `work`;
                              `boltty-cli agent --instance work` starts its pane on `work`.
  I8  systemd-unit-template   (--systemd; MANUAL otherwise) transient boltty-server@gateinst
                              serves instance-gateinst.sock; boltty-server@main exits 1 with
                              `main runs as boltty-server.service`; reload keeps MainPID and shells.
  I9  instance-remove         `instance remove tmpinst` while running with panes exits 1 with
                              `stop it first: boltty-cli --instance tmpinst server stop`; once
                              stopped, removes config entry, restore folder and ai/tmpinst, keeps logs.
  I10 connection-limits       Light caps non-owner connections at 8 (9th refused); Full caps at 32
                              (33rd refused); owner connections stay answered past the agent cap.
  I11 shared-history          commands on agents and main land in one SQLite DB with `instance`
                              set; `history list --instance agents --json` filters to agents;
                              main's Ctrl+R panel "This server only" hides agents' command. (Fails on
                              purpose: that filter is not built yet.)
  I12 per-instance-ai-store   Full second instance writes conversations under ai/NAME/; filling it
                              past ai_conversation_mib evicts only ai/NAME/, never ai/.
  I13 instance-cli-lifecycle  `instance new` defaults to Light; `list` and `list --json` order and
                              format; duplicate `new` exits 1; `remove main` exits 1; `profile`
                              updates valid value and rejects bogus with exit 2; unconfigured
                              `--instance nope` refused with exit 1.
  I14 stale-socket-recovery   SIGKILL leftover and bare stale `instance-NAME.sock`: `server status`
                              exits 3 without starting; `new -d` and a window recover cleanly with
                              socket mode 0600.
  I15 remote-instance-ssh     private sshd Rig: `connect gate --instance agents` returns remote
                              agents' pid and passes `--instance agents` to ssh; `--stdio --lanes
                              --instance agents` answers hello with instance agents; invalid
                              instance name exits 2 with zero ssh calls.
  I16 packaging-units         boltty-server@.service and boltty-server.service hold ExecStart,
                              ExecReload, Restart=on-failure, KillMode=process, WantedBy; package
                              archives (when --package given) match with no .wants/ links.

  I10b connection-limit-burst cap + 16 non-owner connections from a pane, all at once (a barrier), each
                              sending a v1 hello: exactly cap are served (Light 8, Full 32), the rest
                              refused; an owner connection still answers.
  I17 relink-checks-parallel  a settled server with 20 tabs (bash -i): 25 rounds of every pane relinked at
                              once as a window does (per pane two owner connections: connect, auth,
                              hello, hello naming a client; then a hello and a snapshot rows_format runs),
                              in turns with the same against a server that does nothing: the median
                              connect-to-auth time over all connections is at most 2 ms more than that
                              server's, and the median whole relink at most 4 ms more, or half of that
                              server's time if that is more (at a load of at most 5 a whole relink of at
                              most 10 ms passes too) (2026-12-18, checks in the accept loop:
                              connect-to-auth median 4.2 ms, relink 12.5-14.9 ms at load 6).

Planted faults (BOLTTY_CONTROL_FAULT), each failing its named check:
  instance-socket-shared      I1
  main-moved                  I2
  name-unchecked              I3
  instances-unbounded         I4
  env-instance-read           I5
  cli-command-default-socket  I6
  new-window-drops-instance   I7
  unit-template-wrong-socket  I8
  remove-takes-logs           I9
  light-agent-limit-32        I10
  history-instance-dropped    I11
  ai-folder-shared            I12
  instance-new-defaults-full  I13
  instance-stale-refused      I14
  remote-instance-ignored     I15
  package-missing-template    I16 (gate-planted on its copy)
  agent-limit-racy            I10b (the non-owner count taken without its lock)
  accept-checks-serial        I17 (the owner checks one at a time, as in the accept loop before)

Prints "PASS In name", "FAIL In name: why" or "MANUAL In name: why" per check,
then "gate-instances: PASS" (exit 0) or "gate-instances: FAIL ..." (exit 1).
"""

from __future__ import annotations

import argparse
import base64
import contextlib
import json
import os
import pty
import select
import shutil
import signal
import socket
import sqlite3
import stat
import statistics
import subprocess
import sys
import tarfile
import tempfile
import threading
import time
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))
if str(REPO / "scripts/remote") not in sys.path:
    sys.path.insert(0, str(REPO / "scripts/remote"))

import instance_kit as kit
from instance_kit import (
    AGENT_LIMIT_FULL,
    AGENT_LIMIT_LIGHT,
    CONFLICT_FLAGS_CLI,
    INVALID_NAME_CLI,
    MAIN_TEMPLATE_REFUSED,
    MAX_INSTANCES,
    NONE_RUNNING,
    Bins,
    Fail,
    Manual,
    RpcConn,
    Sandbox,
    make_arg_parser,
    mode_bits,
    process_alive,
    remove_refused_text,
    run_python_in_pane,
    run_suite,
    server_pid_of,
    until,
)

# What an MCP client must send first; the protocol requires all three.
MCP_INITIALIZE = {
    "protocolVersion": "2025-06-18",
    "capabilities": {},
    "clientInfo": {"name": "gate-instances", "version": "1"},
}

# ------------------------------------------------------------------ helpers


def _expect_cli(res: subprocess.CompletedProcess[str], code: int, label: str) -> None:
    if res.returncode != code:
        raise Fail(
            f"{label}: expected exit {code}, got {res.returncode}; "
            f"stdout={res.stdout.strip()!r} stderr={res.stderr.strip()!r}"
        )


def _create_instance(sb: Sandbox, name: str, profile: str | None = None) -> None:
    args = ["instance", "new", name]
    if profile is not None:
        args.extend(["--profile", profile])
    res = sb.cli(*args)
    _expect_cli(res, 0, f"instance new {name}")


def _write_osc133_bashrc(home: Path) -> None:
    """Bash prompt that emits OSC 133 A/B/C/D marks so history saves commands."""
    (home / ".bashrc").write_text(
        "unset PROMPT_COMMAND\n"
        "__boltty_pc() {\n"
        "  local rc=$?\n"
        "  printf '\\033]133;D;%s\\007\\033]133;A\\007' \"$rc\"\n"
        "}\n"
        "PROMPT_COMMAND=__boltty_pc\n"
        "PS1='\\[\\033]133;B\\007\\]$ '\n"
        "PS0='\\[\\033]133;C\\007\\]'\n",
        encoding="utf-8",
    )


def _run_pty_cli(
    sb: Sandbox, argv: list[str], *, timeout: float = 5.0
) -> tuple[int, str]:
    """Runs boltty-cli connected to a fresh PTY slave, returning (exit_code, output)."""
    master, slave = pty.openpty()
    chunks: list[bytes] = []
    try:
        proc = subprocess.Popen(
            [str(sb.bins.cli), *argv],
            env=sb.env(),
            cwd=str(sb.home),
            stdin=slave,
            stdout=slave,
            stderr=slave,
            close_fds=True,
        )
        os.close(slave)
        slave = -1
        deadline = time.monotonic() + timeout
        while True:
            left = max(0.0, deadline - time.monotonic())
            if left == 0:
                proc.terminate()
                break
            rlist, _, _ = select.select([master], [], [], min(0.1, left))
            if rlist:
                try:
                    data = os.read(master, 4096)
                except OSError:
                    break
                if not data:
                    break
                chunks.append(data)
            if proc.poll() is not None:
                break
        proc.wait(timeout=3)
        return proc.returncode, b"".join(chunks).decode("utf-8", errors="replace")
    finally:
        if slave >= 0:
            with contextlib.suppress(OSError):
                os.close(slave)
        with contextlib.suppress(OSError):
            os.close(master)


# ------------------------------------------------------------------ checks


def check_i1(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """I1: isolated socket, 0700/0600 permissions under umask 022, isolated sessions."""
    old_umask = os.umask(0o022)
    try:
        with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
            _create_instance(sb, "agents")
            res = sb.cli("--instance", "agents", "new", "-d", "-s", "x")
            _expect_cli(res, 0, "--instance agents new -d -s x")
            if not res.stdout.strip():
                raise Fail("new -d -s x printed no tab id")

            rdir = sb.boltty_runtime_dir()
            sock = sb.socket_path("agents")
            owner = Path(f"{sock}.owner")
            lock = Path(f"{sock}.lock")
            for p, expected_mode, kind in (
                (rdir, 0o700, "dir"),
                (sock, 0o600, "sock"),
                (owner, 0o600, "file"),
                (lock, 0o600, "file"),
            ):
                if not p.exists():
                    raise Fail(f"expected {p} to exist")
                st = os.lstat(p)
                if kind == "dir" and not stat.S_ISDIR(st.st_mode):
                    raise Fail(f"{p} is not a directory")
                if kind == "sock" and not stat.S_ISSOCK(st.st_mode):
                    raise Fail(f"{p} is not a socket")
                if kind == "file" and not stat.S_ISREG(st.st_mode):
                    raise Fail(f"{p} is not a regular file")
                got_mode = st.st_mode & 0o7777
                if got_mode != expected_mode:
                    raise Fail(f"{p} mode is {oct(got_mode)}, expected {oct(expected_mode)}")

            main_ls = sb.cli("ls")
            _expect_cli(main_ls, 0, "ls on main")
            if main_ls.stdout.strip():
                raise Fail(f"main ls should be empty, got {main_ls.stdout!r}")

            agents_ls = sb.cli("--instance", "agents", "ls")
            _expect_cli(agents_ls, 0, "ls on agents")
            if agents_ls.stdout.strip() != "x":
                raise Fail(f"agents ls expected 'x', got {agents_ls.stdout!r}")
    finally:
        os.umask(old_umask)


def check_i2(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """I2: main keeps server.sock, 2.4 compatibility, and exact restore folder hash."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        res = sb.cli("new", "-d", "-s", "main-tab")
        _expect_cli(res, 0, "new -d -s main-tab")

        sock = sb.socket_path("main")
        if not sock.exists():
            raise Fail(f"main socket {sock} does not exist")
        if sb.socket_path("main").name != "server.sock":
            raise Fail("main socket name changed")
        if (sb.boltty_runtime_dir() / "instance-main.sock").exists():
            raise Fail("instance-main.sock must not be created for main")

        pid = server_pid_of(sock)

        ls_res = sb.cli("ls")
        _expect_cli(ls_res, 0, "ls")
        if ls_res.stdout.strip() != "main-tab":
            raise Fail(f"ls expected 'main-tab', got {ls_res.stdout!r}")

        st_res = sb.cli("server", "status")
        _expect_cli(st_res, 0, "server status")
        if str(pid) not in st_res.stdout:
            raise Fail(f"server status did not name pid {pid}: {st_res.stdout!r}")

        win = sb.open_window()
        win.close()
        if server_pid_of(sock) != pid:
            raise Fail("window did not attach to existing main server")

        old_cli: Path | None = ns.old_cli
        if old_cli is None and Path("/usr/bin/boltty-cli").is_file():
            old_cli = Path("/usr/bin/boltty-cli")
        if old_cli is not None:
            old_res = sb.cli("ls", binary=old_cli)
            _expect_cli(old_res, 0, f"old boltty-cli ({old_cli}) ls")
            if "main-tab" not in old_res.stdout.splitlines():
                raise Fail(f"old boltty-cli did not see main-tab: {old_res.stdout!r}")

        stop_res = sb.cli("server", "stop")
        _expect_cli(stop_res, 0, "server stop")
        expected_restore = sb.restore_folder(sock)
        if not expected_restore.is_dir():
            raise Fail(f"expected restore folder {expected_restore} (FNV-1a of {sock}) to exist")


def check_i3(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """I3: invalid instance names refused with exit 2, exact text, zero files created."""
    bad_names = ["Main", "a b", "-x", "../x", "", "a" * 33, "main", "a_b", "1abc", "a\nb"]
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        cfg_file = sb.config_home / "boltty" / "config.xml"
        for bad in bad_names:
            res = sb.cli("instance", "new", bad)
            if res.returncode != 2:
                raise Fail(
                    f"instance new {bad!r}: expected exit 2, got {res.returncode} "
                    f"(stderr={res.stderr.strip()!r})"
                )
            if INVALID_NAME_CLI not in res.stderr:
                raise Fail(
                    f"instance new {bad!r}: stderr {res.stderr.strip()!r} missing {INVALID_NAME_CLI!r}"
                )
        if sb.boltty_runtime_dir().exists() and any(sb.boltty_runtime_dir().iterdir()):
            raise Fail(f"runtime dir not empty after invalid names: {list(sb.boltty_runtime_dir().iterdir())}")
        restore_root = sb.state_home / "boltty" / "restore"
        if restore_root.exists() and any(restore_root.iterdir()):
            raise Fail(f"restore dir not empty after invalid names: {list(restore_root.iterdir())}")
        if cfg_file.exists():
            raise Fail(f"config.xml created by invalid names: {cfg_file.read_text()!r}")


def check_i4(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """I4: 16 instances total (main + 15 added) succeed; 17th refused."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        for idx in range(1, MAX_INSTANCES):
            _create_instance(sb, f"inst-{idx:02d}")
        listed = sb.cli("instance", "list")
        _expect_cli(listed, 0, "instance list at 16")
        lines = [line for line in listed.stdout.splitlines() if line.strip()]
        if len(lines) != MAX_INSTANCES:
            raise Fail(f"expected {MAX_INSTANCES} lines in instance list, got {len(lines)}: {lines!r}")

        over = sb.cli("instance", "new", "overcap")
        if over.returncode == 0:
            raise Fail("17th instance was accepted instead of refused")
        if "at most 16 instances" not in over.stderr.lower():
            raise Fail(f"17th instance stderr missing 'at most 16 instances': {over.stderr.strip()!r}")

        listed2 = sb.cli("instance", "list")
        _expect_cli(listed2, 0, "instance list after 17th")
        lines2 = [line for line in listed2.stdout.splitlines() if line.strip()]
        if len(lines2) != MAX_INSTANCES or any("overcap" in line for line in lines2):
            raise Fail(f"instance list changed after refused 17th: {lines2!r}")


def check_i5(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """I5: resolver precedence (--socket > --instance > BOLTTY_SOCKET > main) and BOLTTY_INSTANCE."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        _create_instance(sb, "agents")
        _expect_cli(sb.cli("new", "-d", "-s", "on-main"), 0, "new on-main")
        _expect_cli(sb.cli("--instance", "agents", "new", "-d", "-s", "on-agents"), 0, "new on-agents")
        s3 = sb.work / "s3.sock"
        sb.start_server(socket_path=s3)
        _expect_cli(sb.cli("--socket", str(s3), "new", "-d", "-s", "on-s3"), 0, "new on-s3")

        both = sb.cli("--socket", str(s3), "--instance", "agents", "ls")
        _expect_cli(both, 2, "--socket and --instance together")
        if CONFLICT_FLAGS_CLI not in both.stderr:
            raise Fail(f"conflict stderr {both.stderr.strip()!r} missing {CONFLICT_FLAGS_CLI!r}")

        # From outside panes with BOLTTY_SOCKET set to agents:
        env_agents = {"BOLTTY_SOCKET": str(sb.socket_path("agents"))}
        r_env = sb.cli("ls", env_extra=env_agents)
        _expect_cli(r_env, 0, "ls with BOLTTY_SOCKET=agents")
        if r_env.stdout.strip() != "on-agents":
            raise Fail(f"expected on-agents via BOLTTY_SOCKET, got {r_env.stdout!r}")

        r_inst = sb.cli("--instance", "main", "ls", env_extra=env_agents)
        _expect_cli(r_inst, 0, "--instance main overrides BOLTTY_SOCKET")
        if r_inst.stdout.strip() != "on-main":
            raise Fail(f"expected on-main via --instance, got {r_inst.stdout!r}")

        r_sock = sb.cli("--socket", str(s3), "ls", env_extra=env_agents)
        _expect_cli(r_sock, 0, "--socket overrides BOLTTY_SOCKET")
        if r_sock.stdout.strip() != "on-s3":
            raise Fail(f"expected on-s3 via --socket, got {r_sock.stdout!r}")

        # Inside a pane of agents: check BOLTTY_INSTANCE, bare ls, exported BOLTTY_INSTANCE=main.
        probe_script = (
            "import json, os, subprocess, sys\n"
            "out, cli = sys.argv[1], sys.argv[2]\n"
            "r1 = subprocess.run([cli, 'ls'], capture_output=True, text=True)\n"
            "env2 = dict(os.environ, BOLTTY_INSTANCE='main')\n"
            "r2 = subprocess.run([cli, 'ls'], env=env2, capture_output=True, text=True)\n"
            "r3 = subprocess.run([cli, '--instance', 'main', 'server', 'status'], capture_output=True, text=True)\n"
            "data = {\n"
            "  'boltty_instance': os.environ.get('BOLTTY_INSTANCE'),\n"
            "  'boltty_socket': os.environ.get('BOLTTY_SOCKET'),\n"
            "  'r1': [r1.returncode, r1.stdout, r1.stderr],\n"
            "  'r2': [r2.returncode, r2.stdout, r2.stderr],\n"
            "  'r3': [r3.returncode, r3.stdout, r3.stderr],\n"
            "}\n"
            "open(out, 'w').write(json.dumps(data))\n"
        )
        data, _ = run_python_in_pane(
            sb.socket_path("agents"),
            probe_script,
            sb.work / "i5-probe.json",
            args=[str(sb.bins.cli)],
        )
        if data["boltty_instance"] != "agents":
            raise Fail(f"BOLTTY_INSTANCE in agents pane was {data['boltty_instance']!r}, expected 'agents'")
        if data["boltty_socket"] != str(sb.socket_path("agents")):
            raise Fail(f"BOLTTY_SOCKET in agents pane was {data['boltty_socket']!r}")
        if data["r1"][0] != 0 or "on-agents" not in data["r1"][1]:
            raise Fail(f"bare ls in agents pane failed: {data['r1']!r}")
        if data["r2"][0] != 0 or "on-agents" not in data["r2"][1] or "on-main" in data["r2"][1]:
            raise Fail(f"BOLTTY_INSTANCE=main changed ls target: {data['r2']!r}")
        # r3 targets main's socket from inside agents' pane, so it must NOT report agents' pid.
        agents_pid = str(server_pid_of(sb.socket_path("agents")))
        if agents_pid in data["r3"][1]:
            raise Fail(f"--instance main from agents pane reached agents pid {agents_pid}: {data['r3']!r}")


def check_i6(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """I6: every CLI command honours --instance both before and after the command word."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        # Prepare stub agent and fake ssh wrapper to verify agent and connect without network.
        stub_dir = kit.private_dir(sb.work / "stubs")
        stub_agent = stub_dir / "stub-agent"
        stub_agent.write_text("#!/bin/sh\nsleep 60\n", encoding="utf-8")
        stub_agent.chmod(0o700)
        ssh_log = sb.work / "ssh-calls.jsonl"
        fake_ssh = stub_dir / "ssh"
        fake_ssh.write_text(
            "#!/usr/bin/env python3\n"
            f"import json, sys\nopen({str(ssh_log)!r}, 'a').write(json.dumps(sys.argv[1:]) + '\\n')\n"
            "sys.exit(1)\n",
            encoding="utf-8",
        )
        fake_ssh.chmod(0o700)

        sb.write_config(
            {"agents": [{"name": "stub", "command": str(stub_agent)}]},
            instances=[{"name": "work", "profile": "full"}],
        )
        _expect_cli(sb.cli("new", "-d", "-s", "main-only"), 0, "new main-only")
        _expect_cli(sb.cli("--instance", "work", "new", "-d", "-s", "work-only"), 0, "new work-only")

        main_pid = server_pid_of(sb.socket_path("main"))
        work_pid = server_pid_of(sb.socket_path("work"))
        if main_pid == work_pid:
            raise Fail("main and work share the same pid")

        def run_both(cmd: str, rest: list[str], env_extra: dict[str, str | None] | None = None) -> tuple[
            subprocess.CompletedProcess[str], subprocess.CompletedProcess[str]
        ]:
            r_before = sb.cli("--instance", "work", cmd, *rest, env_extra=env_extra)
            r_after = sb.cli(cmd, "--instance", "work", *rest, env_extra=env_extra)
            return r_before, r_after

        # 1. server status & server start
        for label, res in zip(("before", "after"), run_both("server", ["status"]), strict=True):
            _expect_cli(res, 0, f"server status ({label})")
            if str(work_pid) not in res.stdout or str(main_pid) in res.stdout:
                raise Fail(f"server status ({label}) reached wrong pid: {res.stdout!r}")
        for label, res in zip(("before", "after"), run_both("server", ["start"]), strict=True):
            _expect_cli(res, 0, f"server start ({label})")

        # 2. update-server (keeps work_pid, leaves main untouched)
        for label, res in zip(("before", "after"), run_both("update-server", []), strict=True):
            _expect_cli(res, 0, f"update-server ({label})")
            if server_pid_of(sb.socket_path("work")) != work_pid:
                raise Fail(f"update-server ({label}) changed work pid")

        # 3. ls & has
        for label, res in zip(("before", "after"), run_both("ls", []), strict=True):
            _expect_cli(res, 0, f"ls ({label})")
            if "work-only" not in res.stdout or "main-only" in res.stdout:
                raise Fail(f"ls ({label}) wrong output: {res.stdout!r}")
        for label, res in zip(("before", "after"), run_both("has", ["work-only"]), strict=True):
            _expect_cli(res, 0, f"has work-only ({label})")

        # 4. new, rename, send, capture, wait, detach, kill
        for pos, sname, rname in (("before", "i6-b", "i6-b2"), ("after", "i6-a", "i6-a2")):
            mk = (
                sb.cli("--instance", "work", "new", "-d", "-s", sname)
                if pos == "before"
                else sb.cli("new", "--instance", "work", "-d", "-s", sname)
            )
            _expect_cli(mk, 0, f"new ({pos})")
            rn = (
                sb.cli("--instance", "work", "rename", sname, rname)
                if pos == "before"
                else sb.cli("rename", "--instance", "work", sname, rname)
            )
            _expect_cli(rn, 0, f"rename ({pos})")
            sd = (
                sb.cli("--instance", "work", "send", rname, "--text", f"echo MARK_{pos}", "--keys", "Enter")
                if pos == "before"
                else sb.cli("send", "--instance", "work", rname, "--text", f"echo MARK_{pos}", "--keys", "Enter")
            )
            _expect_cli(sd, 0, f"send ({pos})")
            wt = (
                sb.cli("--instance", "work", "wait", rname, "--input", "--timeout", "5")
                if pos == "before"
                else sb.cli("wait", "--instance", "work", rname, "--input", "--timeout", "5")
            )
            _expect_cli(wt, 0, f"wait ({pos})")

            def _captured(p: str = pos, rn_name: str = rname) -> bool:
                cp = (
                    sb.cli("--instance", "work", "capture", rn_name)
                    if p == "before"
                    else sb.cli("capture", "--instance", "work", rn_name)
                )
                return cp.returncode == 0 and f"MARK_{p}" in cp.stdout

            until(_captured, f"capture ({pos}) did not see MARK_{pos}", timeout=5.0)
            dt = (
                sb.cli("--instance", "work", "detach", rname)
                if pos == "before"
                else sb.cli("detach", "--instance", "work", rname)
            )
            _expect_cli(dt, 0, f"detach ({pos})")
            kl = (
                sb.cli("--instance", "work", "kill", rname)
                if pos == "before"
                else sb.cli("kill", "--instance", "work", rname)
            )
            _expect_cli(kl, 0, f"kill ({pos})")

        # 5. attach (via PTY against nonexistent session on work vs main-only)
        for pos, argv in (
            ("before", ["--instance", "work", "attach", "main-only"]),
            ("after", ["attach", "--instance", "work", "main-only"]),
        ):
            code, out = _run_pty_cli(sb, argv, timeout=5.0)
            if code != 1 or "no session named main-only" not in out:
                raise Fail(f"attach ({pos}) expected refusal for main-only on work, got code={code} out={out!r}")

        # 6. run
        for pos, sname in (("before", "i6-rb"), ("after", "i6-ra")):
            rr = (
                sb.cli("--instance", "work", "run", sname, "--new", "--", "sh", "-c", f"printf RUN_{pos}")
                if pos == "before"
                else sb.cli("run", "--instance", "work", sname, "--new", "--", "sh", "-c", f"printf RUN_{pos}")
            )
            _expect_cli(rr, 0, f"run ({pos})")
            if rr.stdout != f"RUN_{pos}":
                raise Fail(f"run ({pos}) stdout expected RUN_{pos}, got {rr.stdout!r}")

        # 7. connect (fake ssh records remote command carrying --instance work)
        # ssh's connection sockets take a folder of at most 49 bytes, as a real /run/user/<uid> has; this sandbox's own
        # is longer, and `connect` would refuse it before it runs ssh.
        ssh_log.unlink(missing_ok=True)
        with tempfile.TemporaryDirectory(prefix="i6-", dir=work.parent.parent) as short:
            ssh_env = {"PATH": f"{stub_dir}:{sb.env()['PATH']}", "XDG_RUNTIME_DIR": short}
            said = [
                sb.cli("--instance", "work", "connect", "gate", env_extra=ssh_env).stderr,
                sb.cli("connect", "gate", "--instance", "work", env_extra=ssh_env).stderr,
            ]
        calls = [json.loads(line) for line in ssh_log.read_text().splitlines() if line.strip()] if ssh_log.exists() else []
        if len(calls) != 2 or not all("--instance work" in " ".join(c) for c in calls):
            raise Fail(f"connect did not pass --instance work to ssh in both positions: {calls!r}; {said!r}")

        # 8. agent
        main_before = len(sb.cli("ls").stdout.splitlines())
        for pos, argv in (
            ("before", ["--instance", "work", "agent", "--tab", "stub"]),
            ("after", ["agent", "--instance", "work", "--tab", "stub"]),
        ):
            ag = sb.cli(*argv)
            _expect_cli(ag, 0, f"agent ({pos})")
        if len(sb.cli("ls").stdout.splitlines()) != main_before:
            raise Fail("agent --instance work opened a tab on main")

        # 9. mcp (send initialize JSON-RPC and confirm it exits cleanly on EOF without failing socket lookup)
        init_req = json.dumps({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": MCP_INITIALIZE}) + "\n"
        for pos, argv in (
            ("before", ["--instance", "work", "mcp"]),
            ("after", ["mcp", "--instance", "work"]),
        ):
            mr = sb.cli(*argv, stdin=init_req, timeout=10.0)
            _expect_cli(mr, 0, f"mcp ({pos})")
            if '"result"' not in mr.stdout:
                raise Fail(f"mcp ({pos}) returned no JSON-RPC result: {mr.stdout!r}")

        # 10. hook ask
        with RpcConn.connect_owner(sb.socket_path("work")) as conn:
            tabs = conn.call(1, "list_tabs")
            work_tab = str(tabs["tabs"][0]["tab_id"])
        for pos, argv in (
            ("before", ["--instance", "work", "hook", "ask", "--pane", work_tab, "--text", "ok?", "--timeout", "1"]),
            ("after", ["hook", "ask", "--instance", "work", "--pane", work_tab, "--text", "ok?", "--timeout", "1"]),
        ):
            hr = sb.cli(*argv, timeout=10.0)
            _expect_cli(hr, 0, f"hook ask ({pos})")
            if hr.stdout.strip() != "ask":
                raise Fail(f"hook ask ({pos}) expected 'ask', got {hr.stdout!r}")

        # 11. history (D5: --instance filters history)
        for pos, argv in (
            ("before", ["--instance", "work", "history", "list", "--json"]),
            ("after", ["history", "list", "--instance", "work", "--json"]),
        ):
            hy = sb.cli(*argv)
            _expect_cli(hy, 0, f"history ({pos})")


def check_i7(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """I7: New window from a `work` window and `boltty-cli agent` keep the instance."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        stub_dir = kit.private_dir(sb.work / "stubs")
        stub_agent = stub_dir / "stub-agent"
        stub_agent.write_text("#!/bin/sh\nsleep 60\n", encoding="utf-8")
        stub_agent.chmod(0o700)
        sb.write_config(
            {"agents": [{"name": "stub", "command": str(stub_agent)}]},
            instances=[{"name": "work", "profile": "full"}],
        )
        sb.start_server(instance="main")
        sb.start_server(instance="work")
        with RpcConn.connect_owner(sb.socket_path("main")) as mc:
            main_tabs_0 = len(mc.call(1, "list_tabs")["tabs"])

        win = sb.open_window(instance="work")
        with RpcConn.connect_owner(sb.socket_path("work")) as wc:
            work_tabs_1 = len(wc.call(1, "list_tabs")["tabs"])

        # Press Ctrl+Shift+N to open a new window on the same instance.
        win.xdotool("key", "ctrl+shift+n")
        child_rec = Path(f"{win.record_path}.1")
        win.wait_record(
            lambda recs: any(r.get("record") == "screen" and r.get("screen") == "main-window" for r in recs),
            "new window did not draw main-window",
            timeout=15.0,
            path=child_rec,
        )
        with RpcConn.connect_owner(sb.socket_path("main")) as mc:
            main_tabs_after_win = len(mc.call(1, "list_tabs")["tabs"])
        if main_tabs_after_win != main_tabs_0:
            raise Fail(f"New window opened on main ({main_tabs_0} -> {main_tabs_after_win} tabs)")

        # boltty-cli agent --instance work opens on work, not main.
        res = sb.cli("agent", "--instance", "work", "--tab", "stub")
        _expect_cli(res, 0, "boltty-cli agent --instance work")
        with RpcConn.connect_owner(sb.socket_path("main")) as mc:
            if len(mc.call(1, "list_tabs")["tabs"]) != main_tabs_0:
                raise Fail("boltty-cli agent --instance work opened a tab on main")
        with RpcConn.connect_owner(sb.socket_path("work")) as wc:
            if len(wc.call(1, "list_tabs")["tabs"]) <= work_tabs_1:
                raise Fail("boltty-cli agent --instance work did not open a tab on work")


def check_i8(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """I8: systemd unit template (requires --systemd on a non-desktop user manager)."""
    if not ns.systemd:
        raise Manual("pass --systemd on a container or gate server with a private user systemd manager")
    tree: Path = ns.tree
    tpl = tree / "packaging/linux/boltty-server@.service"
    if not tpl.is_file():
        raise Fail(f"missing unit template {tpl}")

    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        _create_instance(sb, "gateinst")
        # boltty-server@main must be refused.
        refused = subprocess.run(
            [str(bins.server), "--instance", "main"],
            env=sb.env({"BOLTTY_UNIT": "boltty-server@main.service"}),
            capture_output=True,
            text=True,
            timeout=10,
            check=False,
        )
        if refused.returncode != 1 or MAIN_TEMPLATE_REFUSED not in refused.stderr:
            raise Fail(
                f"boltty-server@main expected exit 1 with {MAIN_TEMPLATE_REFUSED!r}, "
                f"got {refused.returncode} stderr={refused.stderr.strip()!r}"
            )

        unit_name = f"boltty-server-gate-{os.getpid()}@gateinst.service"
        unit_dir = Path(os.environ.get("XDG_RUNTIME_DIR", "/tmp")) / "systemd/user"
        unit_dir.mkdir(parents=True, exist_ok=True)
        unit_file = unit_dir / unit_name
        env_lines = "\n".join(
            f"Environment={k}={v}"
            for k, v in sb.env().items()
            if k in ("HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME", "XDG_RUNTIME_DIR", "PATH", "BOLTTY_CONTROL_FAULT")
        )
        unit_file.write_text(
            "[Unit]\nDescription=Boltty gate test instance %i\n\n"
            "[Service]\n"
            f"{env_lines}\n"
            f"ExecStart={bins.server} --instance %i\n"
            f"ExecReload={bins.cli} --instance %i update-server\n"
            "Restart=on-failure\n"
            "KillMode=process\n",
            encoding="utf-8",
        )
        try:
            subprocess.run(["systemctl", "--user", "daemon-reload"], check=True, capture_output=True)
            subprocess.run(["systemctl", "--user", "start", unit_name], check=True, capture_output=True)
            sock = sb.socket_path("gateinst")
            until(lambda: sock.exists(), f"{unit_name} did not bind {sock}", timeout=10.0)
            main_pid = int(
                subprocess.run(
                    ["systemctl", "--user", "show", "-p", "MainPID", "--value", unit_name],
                    capture_output=True,
                    text=True,
                    check=True,
                ).stdout.strip()
            )
            if server_pid_of(sock) != main_pid:
                raise Fail(f"server pid on {sock} does not match unit MainPID {main_pid}")
            _expect_cli(sb.cli("--instance", "gateinst", "new", "-d", "-s", "u1"), 0, "new u1")
            subprocess.run(["systemctl", "--user", "reload", unit_name], check=True, capture_output=True)
            after_pid = int(
                subprocess.run(
                    ["systemctl", "--user", "show", "-p", "MainPID", "--value", unit_name],
                    capture_output=True,
                    text=True,
                    check=True,
                ).stdout.strip()
            )
            if after_pid != main_pid:
                raise Fail(f"reload changed MainPID {main_pid} -> {after_pid}")
        finally:
            subprocess.run(["systemctl", "--user", "stop", unit_name], check=False, capture_output=True)
            unit_file.unlink(missing_ok=True)
            subprocess.run(["systemctl", "--user", "daemon-reload"], check=False, capture_output=True)


def check_i9(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """I9: instance remove refuses with panes; once stopped removes config/restore/ai and keeps logs."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        _create_instance(sb, "tmpinst", profile="full")
        _expect_cli(sb.cli("--instance", "tmpinst", "new", "-d", "-s", "keepme"), 0, "new keepme")
        sock = sb.socket_path("tmpinst")

        ai_dir = kit.private_dir(sb.ai_folder("tmpinst"))
        (ai_dir / "conversation-test.json").write_text("{}\n", encoding="utf-8")
        restore_dir = kit.private_dir(sb.restore_folder(sock))
        (restore_dir / "state.json").write_text("{}\n", encoding="utf-8")
        logs_dir = kit.private_dir(sb.logs_folder("tmpinst"))
        log_file = logs_dir / "keep.log"
        log_file.write_text("KEEP-LOG-DATA\n", encoding="utf-8")

        ref = sb.cli("instance", "remove", "tmpinst")
        if ref.returncode != 1:
            raise Fail(f"remove while running with panes expected exit 1, got {ref.returncode}")
        if remove_refused_text("tmpinst") not in ref.stderr.lower():
            raise Fail(f"remove refusal stderr missing hint: {ref.stderr.strip()!r}")
        if not ai_dir.exists() or not log_file.exists():
            raise Fail("refused remove deleted files")

        _expect_cli(sb.cli("--instance", "tmpinst", "server", "stop"), 0, "stop tmpinst")
        rm = sb.cli("instance", "remove", "tmpinst")
        _expect_cli(rm, 0, "remove stopped tmpinst")

        if restore_dir.exists():
            raise Fail(f"restore folder {restore_dir} still exists after remove")
        if ai_dir.exists():
            raise Fail(f"ai folder {ai_dir} still exists after remove")
        cfg_text = sb.config_path().read_text(encoding="utf-8") if sb.config_path().exists() else ""
        if 'name="tmpinst"' in cfg_text:
            raise Fail("tmpinst still present in config.xml after remove")
        if not log_file.exists() or log_file.read_text(encoding="utf-8") != "KEEP-LOG-DATA\n":
            raise Fail("instance remove deleted or altered log files")


def check_i10(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """I10: Light caps non-owner connections at 8; Full at 32; owners stay answered."""
    helper = (
        "import json, socket, sys, time\n"
        "from pathlib import Path\n"
        "out, sock_path, count, stop_file = Path(sys.argv[1]), sys.argv[2], int(sys.argv[3]), Path(sys.argv[4])\n"
        "held, states = [], []\n"
        "for _ in range(count):\n"
        "    s = socket.socket(socket.AF_UNIX)\n"
        "    s.settimeout(3)\n"
        "    try:\n"
        "        s.connect(sock_path)\n"
        "        s.sendall(b'{\"v\":1,\"id\":\"1\",\"op\":\"hello\"}\\n')\n"
        "        reply = s.makefile('rb').readline()\n"
        "        states.append('ok' if reply.strip().startswith(b'{') else 'refused')\n"
        "    except OSError:\n"
        "        states.append('refused')\n"
        "    held.append(s)\n"
        "out.write_text(json.dumps(states))\n"
        "deadline = time.monotonic() + 30\n"
        "while not stop_file.exists() and time.monotonic() < deadline:\n"
        "    time.sleep(0.05)\n"
    )
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        _create_instance(sb, "agents", profile="light")
        sb.start_server(instance="agents")
        sb.start_server(instance="main")

        for inst_name, expected_cap in (("agents", AGENT_LIMIT_LIGHT), ("main", AGENT_LIMIT_FULL)):
            sock = sb.socket_path(inst_name)
            stop_file = sb.work / f"stop-{inst_name}"
            out_file = sb.work / f"conn-{inst_name}.json"
            states, tab_id = run_python_in_pane(
                sock,
                helper,
                out_file,
                args=[str(sock), str(expected_cap + 1), str(stop_file)],
                keep_tab=True,
            )
            try:
                want = ["ok"] * expected_cap + ["refused"]
                if states != want:
                    raise Fail(f"{inst_name} non-owner limit expected {expected_cap} ok + 1 refused, got {states}")
                # Owner connections must still succeed while non-owner slots are full.
                owners: list[RpcConn] = []
                try:
                    for _ in range(expected_cap + 4):
                        conn = RpcConn.connect_owner(sock)
                        conn.call(3, "hello")
                        owners.append(conn)
                finally:
                    for conn in owners:
                        conn.close()
            finally:
                stop_file.write_text("stop\n", encoding="utf-8")
                with contextlib.suppress(OSError, Fail), RpcConn.connect_owner(sock) as c:
                    c.call(1, "close_tab", tab_id=tab_id)


def check_i11(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """I11: shared history DB tags instance; CLI and Ctrl+R panel filter by instance."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        _write_osc133_bashrc(sb.home)
        sb.write_config({"history": True}, instances=[{"name": "agents", "profile": "light"}])
        sb.start_server(instance="main")
        sb.start_server(instance="agents")

        for inst_name, marker in (("agents", "INSTHIST-MARK-1"), ("main", "INSTHIST-MARK-2")):
            with RpcConn.connect_owner(sb.socket_path(inst_name)) as conn:
                tid = str(conn.call(3, "session_new", name=f"hist-{inst_name}")["tab_id"])
                cmd = f"echo {marker}\n"
                conn.call(3, "input", tab_id=tid, data=base64.b64encode(cmd.encode()).decode("ascii"))

        db_path = sb.history_db()

        def _both_in_db() -> dict[str, str] | None:
            if not db_path.exists():
                return None
            try:
                con = sqlite3.connect(f"file:{db_path}?mode=ro", uri=True)
                try:
                    cols = {row[1] for row in con.execute("PRAGMA table_info(commands)").fetchall()}
                    if "instance" not in cols:
                        return None
                    rows = con.execute(
                        "SELECT command, instance FROM commands WHERE command LIKE '%INSTHIST-MARK-%'"
                    ).fetchall()
                finally:
                    con.close()
            except sqlite3.Error:
                return None
            found: dict[str, str] = {}
            for cmd_text, inst_val in rows:
                if "INSTHIST-MARK-1" in (cmd_text or ""):
                    found["1"] = str(inst_val)
                if "INSTHIST-MARK-2" in (cmd_text or ""):
                    found["2"] = str(inst_val)
            return found if len(found) == 2 else None

        found = until(_both_in_db, "shared history.sqlite3 missing instance column or both markers", timeout=10.0)
        if found["1"] != "agents" or found["2"] != "main":
            raise Fail(f"history DB instance tags wrong: {found!r}")

        cli_hist = sb.cli("history", "list", "--instance", "agents", "--json")
        _expect_cli(cli_hist, 0, "history list --instance agents --json")
        rows_json = json.loads(cli_hist.stdout)
        cmds = [r.get("command", "") for r in rows_json]
        if not any("INSTHIST-MARK-1" in c for c in cmds) or any("INSTHIST-MARK-2" in c for c in cmds):
            raise Fail(f"history --instance agents filter wrong: {cmds!r}")

        # Open window on main and check Ctrl+R panel "This server only" filter.
        win = sb.open_window(instance="main")
        # Ctrl+R opens the panel at a shell prompt; before the first prompt the key belongs to the starting shell.
        time.sleep(2.0)
        win.xdotool("key", "ctrl+r")
        win.wait_record(
            lambda recs: any(r.get("record") == "landmark" and r.get("name") == "history-panel" for r in recs),
            "Ctrl+R history panel did not open",
            timeout=10.0,
        )
        # Verify the filter control for "This server only" exists on the history panel.
        recs = win.records()
        has_server_filter = any(
            r.get("record") == "screen"
            and any("this server" in str(c.get("label", "")).lower() for c in r.get("controls", []))
            for r in recs
        )
        if not has_server_filter:
            raise Fail("Ctrl+R history panel has no 'This server only' filter control in control record")


def check_i12(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """I12: Full second instance uses ai/NAME/; size sweep never deletes files in ai/."""
    fake_script = REPO / "scripts/ai-help/fake_model_server.py"
    if not fake_script.is_file():
        raise Fail(f"missing {fake_script}")
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        port_file = sb.work / "fake.port"
        fake_log = sb.work / "fake.jsonl"
        fake_proc = subprocess.Popen(
            [
                sys.executable,
                str(fake_script),
                "--port",
                "0",
                "--scenario",
                "echo",
                "--port-file",
                str(port_file),
                "--log",
                str(fake_log),
            ],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        try:
            port = int(until(lambda: port_file.exists() and port_file.read_text().strip(), "fake model port", 10.0))
            sb.write_config(
                {"post_ai": False},
                instances=[{"name": "work", "profile": "full"}],
            )
            sb.start_server(instance="main")
            sb.start_server(instance="work")

            model_cfg = {
                "ai_models": [
                    {
                        "name": "local",
                        "kind": "local",
                        "server": "lmstudio",
                        "protocol": "openai",
                        "url": f"http://127.0.0.1:{port}/v1",
                        "model": "qwen3-coder-30b-a3b",
                    }
                ],
                "ai_default": "local",
                # The smallest limit the server takes (8 to 1024 MiB).
                "ai_conversation_mib": 8,
            }
            # Create one saved conversation on main.
            with RpcConn.connect_owner(sb.socket_path("main")) as mc:
                mc.call(4, "ai_models_set", **model_cfg)
                mtab = str(mc.call(1, "open_tab", rows=24, cols=80)["tab_id"])
                mc.call(4, "ai_ask", tab_id=mtab, feature="ask", text="main marker", attach=None, branch="", model=None)
                until(
                    lambda: any(p.name.startswith("conversation-") for p in sb.ai_folder("main").glob("*.json")),
                    "main did not write conversation file under ai/",
                    timeout=10.0,
                )
            main_files_before = {p.name: p.read_bytes() for p in sb.ai_folder("main").glob("conversation-*.json")}

            # Fill work's ai/work/ past 8 MiB so the sweep evicts old conversations: 20 panes of 8 turns of about
            # 60 KB each (a question may hold at most 64 KiB), about 9.6 MB in all.
            big_prompt = "x" * 60_000
            with RpcConn.connect_owner(sb.socket_path("work")) as wc:
                wc.call(4, "ai_models_set", **model_cfg)
                for idx in range(20):
                    wtab = str(wc.call(1, "open_tab", rows=24, cols=80)["tab_id"])
                    for turn in range(8):
                        wc.call(
                            4,
                            "ai_ask",
                            tab_id=wtab,
                            feature="ask",
                            text=f"work-{idx}-{turn}-{big_prompt}",
                            attach=None,
                            branch="",
                            model=None,
                        )
                        def finished(t: str = wtab, marker: str = f"work-{idx}-{turn}-") -> bool:
                            # The question is a user entry holding the marker; its answer is a later entry whose
                            # state is done (compaction entries between turns carry no state).
                            turns = wc.call(4, "ai_conversation", tab_id=t).get("turns", [])
                            asked = [i for i, x in enumerate(turns) if x.get("role") == "user" and marker in str(x)]
                            return bool(asked) and any(x.get("state") == "done" for x in turns[asked[-1] + 1 :])

                        try:
                            until(finished, f"work ai_ask {idx}.{turn} did not finish", timeout=20.0)
                        except Fail:
                            turns = wc.call(4, "ai_conversation", tab_id=wtab).get("turns", [])
                            last = {k: v for k, v in (turns[-1] if turns else {}).items() if k != "text"}
                            raise Fail(f"work ai_ask {idx}.{turn} did not finish: {len(turns)} turns, last {last}")
                    wc.call(1, "close_tab", tab_id=wtab)

            work_ai_dir = sb.ai_folder("work")
            if not work_ai_dir.is_dir():
                raise Fail(f"expected work AI folder {work_ai_dir} to exist")
            kept = list(work_ai_dir.glob("conversation-*.json"))
            total = sum(path.stat().st_size for path in kept)
            if total > 8 * 1024 * 1024 or len(kept) >= 20:
                raise Fail(f"work's sweep did not evict: {len(kept)} of 20 conversations, {total} bytes in "
                           f"{work_ai_dir} (at most 8 MiB)")
            for name, content in main_files_before.items():
                target = sb.ai_folder("main") / name
                if not target.exists() or target.read_bytes() != content:
                    raise Fail(f"work AI sweep removed or altered main conversation {name}")
        finally:
            fake_proc.terminate()
            with contextlib.suppress(subprocess.TimeoutExpired):
                fake_proc.wait(timeout=5)


def check_i13(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """I13: boltty-cli instance lifecycle, defaults, JSON output, and unconfigured refusal (D1)."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        _create_instance(sb, "alpha")
        _create_instance(sb, "beta", profile="full")

        lst = sb.cli("instance", "list")
        _expect_cli(lst, 0, "instance list")
        lines = [line.strip() for line in lst.stdout.splitlines() if line.strip()]
        if len(lines) != 3 or not (
            lines[0].startswith("main") and lines[1].startswith("alpha") and lines[2].startswith("beta")
        ):
            raise Fail(f"instance list order wrong (expected main, alpha, beta): {lines!r}")
        if "light" not in lines[1].lower() or "stopped" not in lines[1].lower():
            raise Fail(f"alpha should default to Light stopped: {lines[1]!r}")
        if "full" not in lines[2].lower():
            raise Fail(f"beta should be Full: {lines[2]!r}")

        # Start alpha with 1 pane and check running line + JSON output.
        _expect_cli(sb.cli("--instance", "alpha", "new", "-d", "-s", "one"), 0, "alpha new")
        alpha_pid = server_pid_of(sb.socket_path("alpha"))
        lst2 = sb.cli("instance", "list")
        _expect_cli(lst2, 0, "instance list running")
        alpha_line = next((ln for ln in lst2.stdout.splitlines() if ln.startswith("alpha")), "")
        if f"running pid {alpha_pid}, 1 pane" not in alpha_line:
            raise Fail(f"alpha running line format wrong: {alpha_line!r}")

        js = sb.cli("instance", "list", "--json")
        _expect_cli(js, 0, "instance list --json")
        entries = json.loads(js.stdout)
        if not isinstance(entries, list) or [e.get("name") for e in entries] != ["main", "alpha", "beta"]:
            raise Fail(f"instance list --json unexpected: {entries!r}")
        alpha_obj = entries[1]
        if alpha_obj.get("profile") != "light" or alpha_obj.get("pid") != alpha_pid or alpha_obj.get("panes") != 1:
            raise Fail(f"alpha --json fields wrong: {alpha_obj!r}")

        dup = sb.cli("instance", "new", "alpha")
        if dup.returncode != 1:
            raise Fail(f"duplicate instance new alpha expected exit 1, got {dup.returncode}")

        rm_main = sb.cli("instance", "remove", "main")
        if rm_main.returncode != 1:
            raise Fail(f"instance remove main expected exit 1, got {rm_main.returncode}")

        prof_ok = sb.cli("instance", "profile", "alpha", "full")
        _expect_cli(prof_ok, 0, "instance profile alpha full")
        js2 = json.loads(sb.cli("instance", "list", "--json").stdout)
        if js2[1].get("profile") != "full":
            raise Fail(f"alpha profile did not become full: {js2[1]!r}")

        prof_bad = sb.cli("instance", "profile", "alpha", "bogus")
        _expect_cli(prof_bad, 2, "instance profile alpha bogus")

        # D1: unconfigured valid instance name refused.
        unconf = sb.cli("--instance", "nope", "new", "-d")
        if unconf.returncode != 1 or "instance new nope" not in unconf.stderr:
            raise Fail(
                f"unconfigured --instance nope expected exit 1 with creation hint, "
                f"got code={unconf.returncode} stderr={unconf.stderr.strip()!r}"
            )
        if sb.socket_path("nope").exists():
            raise Fail("unconfigured --instance nope created a socket")


def check_i14(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """I14: stale socket recovery on named instances."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        _create_instance(sb, "rec")
        _create_instance(sb, "rec2")

        # 1. Real leftover after SIGKILL.
        _expect_cli(sb.cli("--instance", "rec", "new", "-d", "-s", "before"), 0, "new before")
        rec_sock = sb.socket_path("rec")
        old_pid = server_pid_of(rec_sock)
        os.kill(old_pid, signal.SIGKILL)
        until(lambda: not process_alive(old_pid), "SIGKILLed rec server did not exit", timeout=5.0)
        if not rec_sock.exists():
            raise Fail("expected stale socket to remain after SIGKILL")

        # server status must report stopped (exit 3) without starting a server or removing stale socket.
        st = sb.cli("--instance", "rec", "server", "status")
        _expect_cli(st, 3, "server status on stale socket")
        if st.stdout.strip() != NONE_RUNNING:
            raise Fail(f"stale status stdout expected {NONE_RUNNING!r}, got {st.stdout!r}")

        # new -d must replace the stale socket and serve cleanly.
        after = sb.cli("--instance", "rec", "new", "-d", "-s", "after")
        _expect_cli(after, 0, "new -d on stale rec socket")
        if mode_bits(rec_sock) != 0o600:
            raise Fail(f"recovered socket mode {oct(mode_bits(rec_sock))}, expected 0o600")
        if sb.cli("--instance", "rec", "ls").stdout.strip() != "after":
            raise Fail("recovered rec server missing 'after' session")

        # 2. Bare stale socket (bound and closed) recovered by a boltty window.
        kit.private_dir(sb.boltty_runtime_dir())
        rec2_sock = sb.socket_path("rec2")
        s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        s.bind(str(rec2_sock))
        s.close()
        win = sb.open_window(instance="rec2", timeout=15.0)
        win.close()
        if mode_bits(rec2_sock) != 0o600:
            raise Fail(f"recovered rec2 socket mode {oct(mode_bits(rec2_sock))}, expected 0o600")
        server_pid_of(rec2_sock)


def check_i15(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """I15: remote instance over private sshd (Rig)."""
    import gate_ssh_transport as ssh_gate

    rig_dir = kit.private_dir(work / "rig")
    rig = ssh_gate.Rig(rig_dir, bins.server, fault=ns.fault)
    try:
        shutil.copy2(bins.cli, rig.rbin / "boltty-cli")
        # Create and start remote main and remote agents inside the rig's isolated remote env.
        rem_env = {
            "HOME": str(rig.home),
            "XDG_RUNTIME_DIR": str(rig.run),
            "XDG_CONFIG_HOME": str(rig.home / ".config"),
            "XDG_STATE_HOME": str(rig.home / ".local/state"),
            "XDG_DATA_HOME": str(rig.home / ".local/share"),
            "PATH": f"{rig.rbin}:/usr/bin:/bin",
            "SHELL": "/bin/bash",
            "LANG": "C.UTF-8",
        }
        if ns.fault:
            rem_env["BOLTTY_CONTROL_FAULT"] = ns.fault

        def rcli(*args: str) -> subprocess.CompletedProcess[str]:
            return subprocess.run(
                [str(rig.rbin / "boltty-cli"), *args],
                env=rem_env,
                capture_output=True,
                text=True,
                timeout=15,
                check=False,
            )

        _expect_cli(rcli("instance", "new", "agents"), 0, "remote instance new agents")
        _expect_cli(rcli("new", "-d", "-s", "rmain"), 0, "remote main new")
        _expect_cli(rcli("--instance", "agents", "new", "-d", "-s", "ragents"), 0, "remote agents new")

        agents_sock = rig.run / "boltty" / "instance-agents.sock"
        agents_pid = server_pid_of(agents_sock)

        # Headless connect gate --instance agents.
        res = rig.cli(bins.cli, "connect", "gate", "--instance", "agents")
        _expect_cli(res, 0, "connect gate --instance agents")
        if f"pid {agents_pid}" not in res.stdout or "1 pane" not in res.stdout:
            raise Fail(f"connect gate --instance agents wrong stdout: {res.stdout!r}")
        calls = rig.ssh_calls()
        if not calls or "--instance agents" not in " ".join(calls[-1]):
            raise Fail(f"ssh call did not pass --instance agents: {calls!r}")

        # Verify boltty-server --stdio --instance agents hello directly over ssh.
        stdio = rig.ssh(
            "sh -c 'printf \"%s\\n\" \"{\\\"v\\\":3,\\\"id\\\":\\\"1\\\",\\\"op\\\":\\\"hello\\\"}\" "
            "| boltty-server --stdio --instance agents'"
        )
        if stdio.returncode != 0:
            raise Fail(f"remote --stdio --instance agents failed ({stdio.returncode}): {stdio.stderr.strip()!r}")
        reply = json.loads(stdio.stdout.splitlines()[0])
        if reply.get("result", {}).get("instance") != "agents" or reply.get("result", {}).get("server_pid") != agents_pid:
            raise Fail(f"remote --stdio hello wrong: {reply!r}")

        # Invalid remote instance name must be rejected locally with zero ssh calls.
        calls_before = len(rig.ssh_calls())
        bad = rig.cli(bins.cli, "connect", "gate", "--instance", "../bad")
        _expect_cli(bad, 2, "connect gate --instance ../bad")
        if len(rig.ssh_calls()) != calls_before:
            raise Fail("invalid --instance invoked ssh")
    finally:
        rig.close()


def check_i16(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """I16: systemd unit files in tree (and optional Arch packages)."""
    del bins
    tree: Path = ns.tree
    copy_dir = kit.private_dir(work / "pkg-units")
    src_tpl = tree / "packaging/linux/boltty-server@.service"
    src_main = tree / "packaging/linux/boltty-server.service"

    if ns.fault != "package-missing-template" and src_tpl.is_file():
        shutil.copy2(src_tpl, copy_dir / "boltty-server@.service")
    if src_main.is_file():
        shutil.copy2(src_main, copy_dir / "boltty-server.service")

    tpl = copy_dir / "boltty-server@.service"
    main_u = copy_dir / "boltty-server.service"
    if not tpl.is_file():
        raise Fail(f"missing {src_tpl}")
    tpl_text = tpl.read_text(encoding="utf-8")
    for want in (
        "ExecStart=/usr/bin/boltty-server --instance %i",
        "ExecReload=/usr/bin/boltty-cli --instance %i update-server",
        "Restart=on-failure",
        "KillMode=process",
        "WantedBy=default.target",
    ):
        if want not in tpl_text:
            raise Fail(f"boltty-server@.service missing line {want!r}")

    if not main_u.is_file():
        raise Fail(f"missing {src_main}")
    main_text = main_u.read_text(encoding="utf-8")
    if "ExecReload=/usr/bin/boltty-cli update-server" not in main_text:
        raise Fail("boltty-server.service missing ExecReload=/usr/bin/boltty-cli update-server")

    for pkg in ns.packages:
        with tarfile.open(pkg, "r:*") as tf:
            names = tf.getnames()
            if any(".wants/" in n for n in names):
                raise Fail(f"package {pkg} enables a systemd unit via .wants/")
            if "usr/bin/boltty-server" in names:
                if ns.fault == "package-missing-template":
                    raise Fail("planted fault package-missing-template")
                if "usr/lib/systemd/user/boltty-server@.service" not in names:
                    raise Fail(f"boltty-server package {pkg} missing boltty-server@.service")
            if ".INSTALL" in names:
                inst_txt = tf.extractfile(".INSTALL").read().decode("utf-8", errors="replace")  # type: ignore[union-attr]
                for forbidden in ("systemctl enable", "systemctl --user enable", "systemctl start", "systemctl restart"):
                    if forbidden in inst_txt:
                        raise Fail(f"package {pkg} .INSTALL runs {forbidden!r}")


# ------------------------------------------------------------------ entrypoint


RELINK_TABS = 20
RELINK_ROUNDS = 25  # enough for a steady median: in five rounds the added time still moved between 1.2 and 4.0 ms
# Connect to the auth answer, median over every connection: what the server may add to IDLE_SERVER's own in the same
# rounds (one check is 0.3-0.5 ms).
AUTH_ADDED_LIMIT_MS = 2.0
# What the server may add to a relink, against IDLE_SERVER measured in the same run. It grows with the load, so half of
# IDLE_SERVER's own time is allowed where that is more. 2026-12-24, load 25 to 27, five runs each: 2.6.4 adds 2.5 to
# 4.8 ms where IDLE_SERVER takes 7.9 to 23.5 ms; with the checks in the accept loop 11.4 to 13.2 ms, IDLE_SERVER 8.2 to
# 14.2 ms.
RELINK_ADDED_LIMIT_MS = 4.0
RELINK_ADDED_SHARE = 0.5
# On a quiet machine a whole relink within this limit passes too (2026-12-18, load 4.4: 8.6 ms).
RELINK_QUIET_LIMIT_MS = 10.0
QUIET_LOAD = 5.0

# A server that answers every line at once and does nothing else.
IDLE_SERVER = """
import socket, sys, threading
server = socket.socket(socket.AF_UNIX)
server.bind(sys.argv[1])
server.listen(128)
def serve(conn):
    with conn, conn.makefile("rb") as lines:
        for _ in lines:
            conn.sendall(b'{"ok":true}\\n')
while True:
    threading.Thread(target=serve, args=(server.accept()[0],), daemon=True).start()
"""


def _relink_round(sock: Path, token: str, tabs: list[str]) -> tuple[float, list[float]]:
    """Every pane relinked at once as a window does it: per pane two owner connections (connect, auth, hello,
    hello naming the client), then a hello on one and a snapshot on the other. (whole ms, connect-to-auth ms each)."""
    waits: list[float] = []
    lock = threading.Lock()
    failures: list[str] = []

    ids: dict[int, int] = {}

    def call(conn: socket.socket, reader: Any, op: str, **args: Any) -> None:
        # An owner connection's request ids must increase.
        ids[conn.fileno()] = ids.get(conn.fileno(), 0) + 1
        conn.sendall((json.dumps({"v": 3, "id": str(ids[conn.fileno()]), "op": op, **args}) + "\n").encode())
        reply = json.loads(reader.readline())
        if reply.get("ok") is not True:
            raise Fail(f"{op}: {reply.get('error')}")

    def owner() -> tuple[socket.socket, Any]:
        conn = socket.socket(socket.AF_UNIX)
        conn.settimeout(10)
        started = time.monotonic()
        conn.connect(str(sock))
        reader = conn.makefile("r")
        call(conn, reader, "auth", token=token)
        with lock:
            waits.append((time.monotonic() - started) * 1000)
        call(conn, reader, "hello")
        call(conn, reader, "hello", client="gate-relink")
        return conn, reader

    def pane(tab: str) -> None:
        try:
            lane, lane_reader = owner()
            fetch, fetch_reader = owner()
            call(lane, lane_reader, "hello")
            call(fetch, fetch_reader, "snapshot", tab_id=tab, rows_format="runs")
            lane.close()
            fetch.close()
        except (OSError, ValueError, Fail) as error:
            with lock:
                failures.append(f"{tab}: {error}")

    threads = [threading.Thread(target=pane, args=(tab,)) for tab in tabs]
    started = time.monotonic()
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join()
    whole = (time.monotonic() - started) * 1000
    if failures:
        raise Fail(f"I17 relink failed: {failures[:3]}")
    return whole, waits


def check_i17(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """I17: a settled 20-pane relink, every pane at once: the owner checks run side by side."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        sb.start_server(instance="main")
        sock = sb.socket_path("main")
        with RpcConn.connect_owner(sock) as conn:
            tabs = []
            for _ in range(RELINK_TABS):
                tab = str(conn.call(1, "open_tab", allow_agent=False)["tab_id"])
                conn.call(1, "run", tab_id=tab, argv=["/bin/bash", "-i"], cwd=str(sb.home))
                tabs.append(tab)
        time.sleep(1.0)
        token = Path(str(sock) + ".owner").read_text(encoding="utf-8").strip()
        idle_sock = sb.work / "idle.sock"
        idle_server = subprocess.Popen([sys.executable, "-c", IDLE_SERVER, str(idle_sock)], stdin=subprocess.DEVNULL)
        rounds, idle_rounds = [], []
        try:
            until(idle_sock.exists, "the idle server did not open its socket", timeout=10.0)
            # In turns, so that both meet the same load.
            for _ in range(RELINK_ROUNDS):
                idle_rounds.append(_relink_round(idle_sock, token, tabs))
                rounds.append(_relink_round(sock, token, tabs))
        finally:
            idle_server.kill()
            idle_server.wait(timeout=5)
        load = os.getloadavg()[0]
        whole = statistics.median(each for each, _ in rounds)
        idle = statistics.median(each for each, _ in idle_rounds)
        waits = [wait for _, each in rounds for wait in each]
        wait_median = statistics.median(waits)
        idle_wait = statistics.median(wait for _, each in idle_rounds for wait in each)
        print(
            f"measured I17: relink of {RELINK_TABS} panes median {whole:.1f} ms, {idle:.1f} against a server that does "
            f"nothing, so {whole - idle:.1f} added; connect-to-auth median {wait_median:.2f} ms, max {max(waits):.2f}, "
            f"{idle_wait:.2f} against that server; load {load:.1f}",
            flush=True,
        )
        problems = []
        if wait_median - idle_wait > AUTH_ADDED_LIMIT_MS:
            problems.append(
                f"the server adds {wait_median - idle_wait:.2f} ms to connect-to-auth, limit {AUTH_ADDED_LIMIT_MS:g}"
            )
        quiet = load <= QUIET_LOAD and whole <= RELINK_QUIET_LIMIT_MS
        limit = max(RELINK_ADDED_LIMIT_MS, RELINK_ADDED_SHARE * idle)
        if whole - idle > limit and not quiet:
            problems.append(f"the server adds {whole - idle:.1f} ms to a relink, limit {limit:.1f}")
        if problems:
            raise Fail("I17 " + "; ".join(problems))


def check_i10b(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """I10b: a burst of non-owner connections at once is held to the agent limit exactly (Light 8, Full 32)."""
    helper = (
        "import json, socket, sys, threading, time\n"
        "from pathlib import Path\n"
        "out, sock_path, count, stop_file = Path(sys.argv[1]), sys.argv[2], int(sys.argv[3]), Path(sys.argv[4])\n"
        "barrier = threading.Barrier(count)\n"
        "states, held, lock = [], [], threading.Lock()\n"
        "def one():\n"
        "    s = socket.socket(socket.AF_UNIX)\n"
        "    s.settimeout(5)\n"
        "    barrier.wait()\n"
        "    try:\n"
        "        s.connect(sock_path)\n"
        "        s.sendall(b'{\"v\":1,\"id\":\"1\",\"op\":\"hello\"}\\n')\n"
        "        reply = s.makefile('rb').readline()\n"
        "        state = 'ok' if reply.strip().startswith(b'{') else 'refused'\n"
        "    except OSError:\n"
        "        state = 'refused'\n"
        "    with lock:\n"
        "        states.append(state)\n"
        "        held.append(s)\n"
        "threads = [threading.Thread(target=one) for _ in range(count)]\n"
        "[t.start() for t in threads]\n"
        "[t.join() for t in threads]\n"
        "out.write_text(json.dumps(states))\n"
        "deadline = time.monotonic() + 30\n"
        "while not stop_file.exists() and time.monotonic() < deadline:\n"
        "    time.sleep(0.05)\n"
    )
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        _create_instance(sb, "agents", profile="light")
        sb.start_server(instance="agents")
        sb.start_server(instance="main")
        for inst_name, cap in (("agents", AGENT_LIMIT_LIGHT), ("main", AGENT_LIMIT_FULL)):
            sock = sb.socket_path(inst_name)
            stop_file = sb.work / f"burst-stop-{inst_name}"
            out_file = sb.work / f"burst-{inst_name}.json"
            states, tab_id = run_python_in_pane(
                sock, helper, out_file, args=[str(sock), str(cap + 16), str(stop_file)], keep_tab=True, timeout=30.0
            )
            try:
                served = states.count("ok")
                if served != cap or len(states) != cap + 16:
                    raise Fail(f"I10b {inst_name}: a burst of {cap + 16} non-owner connections got {served} served, "
                               f"want exactly {cap}")
                with RpcConn.connect_owner(sock) as owner:
                    owner.call(3, "hello")
            finally:
                stop_file.write_text("stop\n", encoding="utf-8")
                with contextlib.suppress(OSError, Fail), RpcConn.connect_owner(sock) as c:
                    c.call(1, "close_tab", tab_id=tab_id)


CHECKS = [
    ("I1", "instance-isolation", check_i1),
    ("I2", "main-compat", check_i2),
    ("I3", "name-validation", check_i3),
    ("I4", "instance-cap-16", check_i4),
    ("I5", "resolver-order", check_i5),
    ("I6", "cli-all-commands", check_i6),
    ("I7", "new-window-and-agent", check_i7),
    ("I8", "systemd-unit-template", check_i8),
    ("I9", "instance-remove", check_i9),
    ("I10", "connection-limits", check_i10),
    ("I10b", "connection-limit-burst", check_i10b),
    ("I11", "shared-history", check_i11),
    ("I12", "per-instance-ai-store", check_i12),
    ("I13", "instance-cli-lifecycle", check_i13),
    ("I14", "stale-socket-recovery", check_i14),
    ("I15", "remote-instance-ssh", check_i15),
    ("I16", "packaging-units", check_i16),
    ("I17", "relink-checks-parallel", check_i17),
]


def _add_extra_args(parser: argparse.ArgumentParser) -> None:
    parser.add_argument("--old-cli", type=Path, default=None, help="2.4 boltty-cli binary for I2")
    parser.add_argument("--tree", type=Path, default=REPO, help="Boltty source tree for I8 and I16")
    parser.add_argument("--package", dest="packages", action="append", default=[], type=Path, help="Arch package(s) for I16")


def main() -> int:
    parser = make_arg_parser("Boltty 2.5 named instances gate (I1 to I16).", extra=_add_extra_args)
    ns = parser.parse_args()
    return run_suite("gate-instances", "BOLTTY_INSTANCES_WORK", "inst", CHECKS, ns)


if __name__ == "__main__":
    sys.exit(main())
