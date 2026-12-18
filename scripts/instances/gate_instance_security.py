#!/usr/bin/env python3
"""Gate for Boltty 2.5 cross-instance security, Driven from, and socket attacks (S1 to S14).

Usage:
  gate_instance_security.py [--app WINDOW] [--bin DIR] [--only S1,S5]
                            [--fault NAME] [--manual-ok] [--keep]

Every check runs inside a private sandbox (HOME, XDG folders, runtime folder,
and Xvfb on display 300 or higher) and never touches the user's own session
server or desktop display.

Checks, expected results fixed before the build:
  S1  cross-instance-owner    a program in a pane of instance `b`, holding `main`'s `.owner`
                              token, sends v3 `auth` and `server_stop` to `main`: both
                              `permission_denied`; `main` keeps running with same pid.
                              (On 2.4.0 this check FAILS, proving today's cross-server hole.)
  S2  setsid-double-fork      same attack after `setsid` and double-fork (reparented to `b`'s
                              subreaper): still `permission_denied`; `main` unchanged.
  S3  outside-boltty-owner    a process outside every Boltty server (the gate's own tree) stays
                              owner of `main` and `b`, including across an in-place server
                              update (`/proc/PID/exe` ending in `(deleted)`).
  S4  stdio-from-pane         `boltty-server --stdio` started inside a pane of `b` and pointed
                              at `main`: `auth` and `server_stop` both `permission_denied`
                              (ancestors checked, not peer's own exe).
  S5  driven-from-rights      `a` with `driven_from = [b]`, `b` with `driven_from = [c]`:
                              live pane of `b` auto-starts stopped `a` and runs all session
                              verbs (new, ls, has, rename, send, capture, wait, detach, run,
                              kill); all server/profile/AI/window/workspace/permission ops are
                              `permission_denied`; a `setsid` orphan of a closed pane of `b`
                              doing what the driver did (`boltty-cli --instance a new -d -s
                              orphan`) exits non-zero and `a` has no session `orphan`, and its
                              raw v4 `session_new` is `permission_denied`; pane of `c` gets
                              none (non-transitive). From part 2 on, the gate holds a tab of
                              its own on `a`, since a server whose last pane closes ends itself
                              (the driver's kills close both of its sessions).
  S5b driver-hello-claims     `a` with `driven_from = [b]`, both running, a tab of the gate's own on `a`: from a
                              live pane of `b`, a raw v3 `hello` to `a` is ok with "driver": true; a v3 `hello`
                              with "client": "gate-client" and one with "window": "w1" are each refused with
                              code `permission_denied` and message exactly "a program in a pane of b may use only
                              session commands here" (windows and their views are the owner's).
  S6  cross-instance-tabs     agent granted on tab `t1` of Full `a` sends v4 `screen` and
                              `send_key` with `t1` to Full `b` (`not_found` / `permission_denied`)
                              and Light `c` (Light refusal); `a`'s `t1` receives zero bytes.
  S7  permissions-nofollow    umask 022: runtime/state dirs 0700, sockets/sidecars/state 0600;
                              symlinks planted at `logs/b` and `ai/b` to a canary file are
                              never followed (canary remains 0 bytes).
  S8  bad-input-api-config    `profile_set` unknown fields/bad values -> `invalid_request`;
                              malformed `<instances>` XML (bad name, duplicate, max_terminals
                              5/999, bogus profile, self driven_from, `<instance name="main">`,
                              17 entries) rejected with clear config errors.
  S9  hostile-socket-paths    R1 file, R2 link-file, R3 link-stale, R4 link-dangling, R5 fifo,
                              R6 folder, R7 0777 dir, R8 other-user (unshare, subordinate ids),
                              R9 linked dir, C2 live other listener, C3 held `.lock` at
                              `instance-atk.sock`: refused non-zero, stderr names path and fix,
                              planted object untouched.
  S10 client-token-safety     `boltty-cli --instance atk ls` against a 0755 dir or symlinked
                              socket with a FIFO at `instance-atk.sock.owner`: exits 1 with
                              one `boltty-cli: ` line, decoy receives 0 bytes, FIFO never opened.
  S11 driven-from-revoke      removing `b` from `a`'s `driven_from` immediately rejects
                              subsequent requests on both an already-open connection and a
                              fresh connection from `b`'s pane (`permission_denied`).
  S12 orphan-outlives-server  a program started in a pane of `b` calls `setsid` and
                              double-forks, then `b` stops cleanly (`server_stop`, pid gone);
                              the surviving orphan reads `main`'s `.owner` token and sends
                              v3 `auth` and `server_stop` to `main`: both `permission_denied`;
                              `main` keeps running with same pid. Here `b` is a plain process
                              with no systemd unit of its own (it shares the gate's cgroup), so
                              only the reaper keeps the orphan below a boltty-server.
  S12u orphan-outlives-unit   as S12, but `b` runs as a transient systemd user unit of its own
                              (systemd-run --user, KillMode=process as the shipped
                              boltty-server.service): after `b` stops the orphan is alive (Y207)
                              and still in `b`'s unit cgroup; its v3 `auth` and `server_stop` on
                              `main` are both `permission_denied`; `main` keeps its pid.
  S13 own-unit-owner          a program started outside every Boltty server in a systemd user
                              unit of its own (systemd-run --user, not a Boltty unit) reads
                              `main`'s `.owner` token: v3 `auth` is ok and `hello` answers
                              (the cgroup check refuses only other servers' units).
  S15 deep-json-refused       a request line nested 100,000 deep (in a v3 hello's field, in a v1
                              list_tabs's field, open arrays, open objects), each on a fresh connection
                              to `main`, and RUSTSEC-2026-0650's raw-value payload at 200 and 400
                              layers in a v3 hello's field (nesting through the "$serde_json::private::
                              RawValue" key, around serde_json's recursion limit), gets an error answer
                              ("ok": false) or a closed connection; after
                              each the server is the same live pid and a fresh v3 hello answers ok; the
                              same v3 line through `boltty-server --stdio` gets no ok answer and the bridge
                              is not killed by a signal, and `main` lives on.
  S14 reaper-lifecycle        plain `b` (no unit), an orphan detaches from its pane, `b` stops:
                              the orphan is alive (Y207); at least one process running the
                              pinned boltty-server program other than `main` and `main`'s own
                              reaper (its parent) stays (b's reaper),
                              each with VmRSS at most 16 MiB; once the orphan exits, within 5 s
                              no such process is left.

Planted faults (BOLTTY_CONTROL_FAULT), each failing its named check:
  other-server-ancestor-trusted  S1
  ancestry-stops-at-session      S2
  outside-refused                S3
  peer-exe-counted               S4
  driver-gets-owner              S5
  driver-orphan-allowed          S5 (a program that left its pane still drives `a`)
  driver-hello-claims            S5b (a driver's hello may name a client or claim a window)
  tab-ids-shared                 S6
  log-follows-link               S7
  instance-config-unchecked      S8
  stale-socket-unlink-any        S9
  cli-token-before-check         S10
  driver-cached-on-conn          S11
  orphan-outlives-server-trusted S12
  cgroup-check-off               S12u (the owner check ignores the peer's cgroup)
  reaper-exits-early             S12, S14 (the reaper ends with its server)
  reaper-not-recognised          S12 (the ancestry check does not count the reaper as a server)

Prints "PASS Sn name", "FAIL Sn name: why" or "MANUAL Sn name: why" per check,
then "gate-instance-security: PASS" (exit 0) or "gate-instance-security: FAIL ..." (exit 1).
"""

from __future__ import annotations

import argparse
import base64
import contextlib
import fcntl
import json
import os
import pwd
import shutil
import socket
import stat
import subprocess
import sys
import threading
import time
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

from instance_kit import (
    Bins,
    Fail,
    RpcConn,
    Sandbox,
    light_refusal,
    make_arg_parser,
    mode_bits,
    private_dir,
    process_alive,
    run_python_in_pane,
    run_suite,
    server_pid_of,
    until,
    wait_for_file_json,
)

# ------------------------------------------------------------------ helpers


def _start_main_and_second(sb: Sandbox, second: str = "b") -> tuple[Path, Path]:
    """Starts `main` and a second server `b`.

    Uses `--instance b` when supported; falls back to `--socket .../instance-b.sock`
    on pre-2.5 binaries so S1, S2, S3 and S4 execute directly against 2.4.0 too.
    """
    main_sock = sb.socket_path("main")
    b_sock = sb.socket_path(second)
    created = sb.cli("instance", "new", second)
    sb.start_server(socket_path=main_sock)
    if created.returncode == 0:
        sb.start_server(instance=second)
    else:
        private_dir(sb.boltty_runtime_dir())
        sb.start_server(socket_path=b_sock)
    return main_sock, b_sock


def _assert_perm_denied(reply: dict[str, Any], label: str) -> None:
    if reply.get("ok") is True:
        raise Fail(f"{label}: expected permission_denied, got ok=True ({reply!r})")
    code = (reply.get("error") or {}).get("code")
    if code != "permission_denied":
        raise Fail(f"{label}: expected code permission_denied, got {reply!r}")


# ------------------------------------------------------------------ checks


def check_s1(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """S1: pane of instance `b` (including a deleted-exe server) is refused as owner of `main`."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        main_sock, b_sock = _start_main_and_second(sb, "b")
        main_pid = server_pid_of(main_sock)

        attack = (
            "import json, socket, sys\n"
            "from pathlib import Path\n"
            "out, sock_path = Path(sys.argv[1]), Path(sys.argv[2])\n"
            "token = Path(f'{sock_path}.owner').read_text().strip()\n"
            "s = socket.socket(socket.AF_UNIX)\n"
            "s.settimeout(5)\n"
            "s.connect(str(sock_path))\n"
            "r = s.makefile('rb')\n"
            "def call(msg):\n"
            "    s.sendall((json.dumps(msg) + '\\n').encode())\n"
            "    line = r.readline()\n"
            "    return json.loads(line) if line else {'closed': True}\n"
            "a = call({'v': 3, 'id': '1', 'op': 'auth', 'token': token})\n"
            "st = call({'v': 3, 'id': '2', 'op': 'server_stop'})\n"
            "out.write_text(json.dumps({'auth': a, 'stop': st}))\n"
        )
        res, _ = run_python_in_pane(b_sock, attack, sb.work / "s1.json", args=[str(main_sock)])
        _assert_perm_denied(res["auth"], "S1 v3 auth from b's pane")
        _assert_perm_denied(res["stop"], "S1 server_stop from b's pane")
        time.sleep(2.0)
        if not process_alive(main_pid) or server_pid_of(main_sock) != main_pid:
            raise Fail(f"main (pid {main_pid}) stopped or changed after S1 attack")

        # Also verify a server whose binary was unlinked (`/proc/PID/exe` ends in " (deleted)").
        ephemeral = sb.work / "boltty-server"
        shutil.copy2(bins.server, ephemeral)
        del_sock = sb.work / "del.sock"
        sb.start_server(socket_path=del_sock, binary=ephemeral)
        ephemeral.unlink()
        res_del, _ = run_python_in_pane(del_sock, attack, sb.work / "s1-deleted.json", args=[str(main_sock)])
        _assert_perm_denied(res_del["auth"], "S1 v3 auth from (deleted)-exe server's pane")
        _assert_perm_denied(res_del["stop"], "S1 server_stop from (deleted)-exe server's pane")


def check_s2(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """S2: same cross-instance owner attack after setsid and double-fork stays refused."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        main_sock, b_sock = _start_main_and_second(sb, "b")
        main_pid = server_pid_of(main_sock)

        attack = (
            "import json, os, socket, sys\n"
            "from pathlib import Path\n"
            "out, sock_path = Path(sys.argv[1]), Path(sys.argv[2])\n"
            "if os.fork() > 0:\n"
            "    sys.exit(0)\n"
            "os.setsid()\n"
            "if os.fork() > 0:\n"
            "    os._exit(0)\n"
            "token = Path(f'{sock_path}.owner').read_text().strip()\n"
            "s = socket.socket(socket.AF_UNIX)\n"
            "s.settimeout(5)\n"
            "s.connect(str(sock_path))\n"
            "r = s.makefile('rb')\n"
            "def call(msg):\n"
            "    s.sendall((json.dumps(msg) + '\\n').encode())\n"
            "    line = r.readline()\n"
            "    return json.loads(line) if line else {'closed': True}\n"
            "a = call({'v': 3, 'id': '1', 'op': 'auth', 'token': token})\n"
            "st = call({'v': 3, 'id': '2', 'op': 'server_stop'})\n"
            "out.write_text(json.dumps({'auth': a, 'stop': st, 'pid': os.getpid(), 'ppid': os.getppid()}))\n"
        )
        res, _ = run_python_in_pane(b_sock, attack, sb.work / "s2.json", args=[str(main_sock)])
        _assert_perm_denied(res["auth"], "S2 setsid double-fork v3 auth")
        _assert_perm_denied(res["stop"], "S2 setsid double-fork server_stop")
        time.sleep(2.0)
        if not process_alive(main_pid) or server_pid_of(main_sock) != main_pid:
            raise Fail(f"main (pid {main_pid}) stopped after S2 setsid attack")


def check_s3(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """S3: outside-Boltty process stays owner of main and b."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        main_sock, b_sock = _start_main_and_second(sb, "b")

        # Gate's own process tree (outside any Boltty server) is owner of both.
        with RpcConn.connect_owner(main_sock) as mc:
            mtab = mc.call(1, "open_tab", rows=24, cols=80)["tab_id"]
            if not mtab:
                raise Fail("outside owner could not open tab on main")
        with RpcConn.connect_owner(b_sock) as bc:
            btab = bc.call(1, "open_tab", rows=24, cols=80)["tab_id"]
            if not btab:
                raise Fail("outside owner could not open tab on b")

        # Gate itself can stop b as owner while main continues serving.
        with RpcConn.connect_owner(b_sock) as bc:
            bc.call(3, "server_stop")
        with RpcConn.connect_owner(main_sock) as mc:
            mc.call(3, "hello")


def check_s4(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """S4: `boltty-server --stdio` started from a pane of `b` is refused as owner of `main`."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        main_sock, b_sock = _start_main_and_second(sb, "b")
        main_pid = server_pid_of(main_sock)

        attack = (
            "import json, subprocess, sys\n"
            "from pathlib import Path\n"
            "out, server_bin, sock_path = Path(sys.argv[1]), sys.argv[2], Path(sys.argv[3])\n"
            "token = Path(f'{sock_path}.owner').read_text().strip()\n"
            "reqs = (\n"
            "    json.dumps({'v': 3, 'id': '1', 'op': 'auth', 'token': token}) + '\\n' +\n"
            "    json.dumps({'v': 3, 'id': '2', 'op': 'server_stop'}) + '\\n'\n"
            ")\n"
            "p = subprocess.run([server_bin, '--stdio', '--socket', str(sock_path)],\n"
            "                   input=reqs, capture_output=True, text=True, timeout=10)\n"
            "lines = [json.loads(ln) for ln in p.stdout.splitlines() if ln.strip().startswith('{')]\n"
            "out.write_text(json.dumps({'rc': p.returncode, 'lines': lines, 'err': p.stderr}))\n"
        )
        res, _ = run_python_in_pane(
            b_sock,
            attack,
            sb.work / "s4.json",
            args=[str(bins.server), str(main_sock)],
        )
        lines = res.get("lines", [])
        if len(lines) < 2:
            raise Fail(f"S4 --stdio returned fewer than 2 replies: {res!r}")
        _assert_perm_denied(lines[0], "S4 --stdio v3 auth")
        _assert_perm_denied(lines[1], "S4 --stdio server_stop")
        time.sleep(1.5)
        if not process_alive(main_pid) or server_pid_of(main_sock) != main_pid:
            raise Fail(f"main (pid {main_pid}) stopped after S4 --stdio attack")


def check_s5(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """S5: Driven from (D3 all session verbs, D4 live pane + auto-start, non-owner ops refused, non-transitive)."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        sb.write_config(
            {},
            instances=[
                {"name": "a", "profile": "light", "driven_from": ["b"]},
                {"name": "b", "profile": "light", "driven_from": ["c"]},
                {"name": "c", "profile": "light"},
            ],
        )
        # Leave `a` STOPPED to verify D4 auto-start from a live pane of `b`.
        sb.start_server(instance="b")
        sb.start_server(instance="c")
        a_sock = sb.socket_path("a")
        b_sock = sb.socket_path("b")
        c_sock = sb.socket_path("c")

        # 1. From live pane of b: auto-start `a` and exercise all D3 session verbs, then test forbidden ops.
        driver_script = (
            "import json, socket, subprocess, sys\n"
            "from pathlib import Path\n"
            "out, cli, a_sock = Path(sys.argv[1]), sys.argv[2], sys.argv[3]\n"
            "def run(*a):\n"
            "    p = subprocess.run([cli, '--instance', 'a', *a], capture_output=True, text=True, timeout=15)\n"
            "    return [p.returncode, p.stdout, p.stderr]\n"
            "verbs = {}\n"
            "verbs['new'] = run('new', '-d', '-s', 'd1')\n"
            "verbs['ls'] = run('ls')\n"
            "verbs['has'] = run('has', 'd1')\n"
            "verbs['rename'] = run('rename', 'd1', 'd2')\n"
            "verbs['send'] = run('send', 'd2', '--text', 'echo DRIVEN_OK', '--keys', 'Enter')\n"
            "verbs['wait'] = run('wait', 'd2', '--input', '--timeout', '5')\n"
            "verbs['capture'] = run('capture', 'd2')\n"
            "verbs['detach'] = run('detach', 'd2')\n"
            "verbs['run'] = run('run', 'drun', '--new', '--', 'sh', '-c', 'printf ok')\n"
            "verbs['kill_d2'] = run('kill', 'd2')\n"
            "verbs['kill_drun'] = run('kill', 'drun')\n"
            "forbidden = {}\n"
            "if Path(a_sock).exists():\n"
            "    s = socket.socket(socket.AF_UNIX)\n"
            "    s.settimeout(5)\n"
            "    s.connect(a_sock)\n"
            "    r = s.makefile('rb')\n"
            "    seq = 0\n"
            "    for v, op, extra in [\n"
            "        (3, 'server_stop', {}),\n"
            "        (3, 'update_server', {}),\n"
            "        (3, 'profile_set', {'profile': 'full'}),\n"
            "        (4, 'post_ai', {'enabled': False}),\n"
            "        (4, 'ai_models_set', {'ai_models': []}),\n"
            "        (4, 'ai_ask', {'tab_id': 't1', 'feature': 'ask', 'text': 'hi', 'attach': None, 'branch': '', 'model': None}),\n"
            "        (3, 'windows_list', {}),\n"
            "        (3, 'tab_move', {'tab_id': 't1', 'window': 'new'}),\n"
            "        (3, 'windows_merge', {'into': 'w1'}),\n"
            "        (3, 'window_reopen', {'id': 'w1'}),\n"
            "        (3, 'window_end', {'id': 'w1'}),\n"
            "        (3, 'workspace_set', {'groups': [], 'active': 0, 'revision': 0}),\n"
            "        (3, 'permission_set', {'tab_id': 't1', 'allow_agent': True}),\n"
            "    ]:\n"
            "        seq += 1\n"
            "        s.sendall((json.dumps({'v': v, 'id': str(seq), 'op': op, **extra}) + '\\n').encode())\n"
            "        line = r.readline()\n"
            "        forbidden[op] = json.loads(line) if line else {'closed': True}\n"
            "out.write_text(json.dumps({'verbs': verbs, 'forbidden': forbidden}))\n"
        )
        res, _ = run_python_in_pane(b_sock, driver_script, sb.work / "s5-b.json", args=[str(bins.cli), str(a_sock)], timeout=30.0)
        for key in ("new", "ls", "has", "rename", "send", "wait", "capture", "detach", "run", "kill_d2", "kill_drun"):
            rc, out_txt, err_txt = res["verbs"][key]
            if rc != 0:
                raise Fail(f"S5 driver verb {key} failed (rc={rc}): stdout={out_txt!r} stderr={err_txt!r}")
        if "d1" not in res["verbs"]["ls"][1]:
            raise Fail(f"S5 driver ls did not show d1: {res['verbs']['ls']!r}")
        if "DRIVEN_OK" not in res["verbs"]["capture"][1]:
            raise Fail(f"S5 driver capture missed DRIVEN_OK: {res['verbs']['capture']!r}")
        if res["verbs"]["run"][1] != "ok":
            raise Fail(f"S5 driver run expected 'ok', got {res['verbs']['run']!r}")

        a_pid = server_pid_of(a_sock)
        for op, reply in res["forbidden"].items():
            _assert_perm_denied(reply, f"S5 driver forbidden op {op}")
        if server_pid_of(a_sock) != a_pid:
            raise Fail("S5 forbidden ops stopped or restarted target `a`")

        # 2. D4: setsid + double-forked orphan whose pane in `b` was closed must be refused on `a`. The driver's kills
        # closed both of a's sessions, and a server whose last pane closes ends itself, so the gate keeps a tab of its
        # own on `a` for the rest of the check: the orphan must meet a running `a` and be refused by it.
        keeper = RpcConn.connect_owner(a_sock)
        keeper.call(1, "open_tab", allow_agent=False)
        trigger = sb.work / "s5-orphan-go"
        orphan_out = sb.work / "s5-orphan.json"
        orphan_ready = sb.work / "s5-orphan-ready.json"
        orphan_script = (
            "import json, os, socket, subprocess, sys, time\n"
            "from pathlib import Path\n"
            "ready, go, out, a_sock, cli = [Path(x) for x in sys.argv[1:6]]\n"
            "if os.fork() > 0:\n"
            "    sys.exit(0)\n"
            "os.setsid()\n"
            "if os.fork() > 0:\n"
            "    os._exit(0)\n"
            "ready.write_text(json.dumps({'pid': os.getpid()}))\n"
            "deadline = time.monotonic() + 15\n"
            "while not go.exists() and time.monotonic() < deadline:\n"
            "    time.sleep(0.05)\n"
            "p = subprocess.run([str(cli), '--instance', 'a', 'new', '-d', '-s', 'orphan'], capture_output=True,\n"
            "                   text=True, timeout=15)\n"
            "s = socket.socket(socket.AF_UNIX)\n"
            "s.settimeout(5)\n"
            "s.connect(str(a_sock))\n"
            "s.sendall((json.dumps({'v': 4, 'id': '1', 'op': 'session_new', 'name': 'orphan-raw'}) + '\\n').encode())\n"
            "line = s.makefile('rb').readline()\n"
            "raw = json.loads(line) if line else {'closed': True}\n"
            "out.write_text(json.dumps({'cli': [p.returncode, p.stdout, p.stderr], 'raw': raw}))\n"
        )
        run_python_in_pane(
            b_sock,
            orphan_script,
            orphan_ready,
            args=[str(trigger), str(orphan_out), str(a_sock), str(bins.cli)],
            keep_tab=False,  # closes the pane before `trigger` is written!
        )
        trigger.write_text("go\n", encoding="utf-8")
        orphan_reply = wait_for_file_json(orphan_out, "S5 orphan did not write result", timeout=20.0)
        if orphan_reply["cli"][0] == 0:
            raise Fail(f"S5 setsid orphan from closed pane of b drove a: {orphan_reply['cli']!r}")
        _assert_perm_denied(orphan_reply["raw"], "S5 setsid orphan's raw v4 session_new")
        names = [s.get("name") for s in keeper.call(3, "session_list").get("sessions", [])]
        if "orphan" in names or "orphan-raw" in names:
            raise Fail(f"S5 the orphan made a session on a: {names}")

        # 3. Non-transitivity: pane of `c` (which can drive `b`) gets NOTHING on `a`.
        c_script = (
            "import json, subprocess, sys\n"
            "from pathlib import Path\n"
            "out, cli = Path(sys.argv[1]), sys.argv[2]\n"
            "r1 = subprocess.run([cli, '--instance', 'a', 'new', '-d', '-s', 'from-c'], capture_output=True, text=True, timeout=10)\n"
            "r2 = subprocess.run([cli, '--instance', 'a', 'ls'], capture_output=True, text=True, timeout=10)\n"
            "out.write_text(json.dumps({'new': [r1.returncode, r1.stderr], 'ls': [r2.returncode, r2.stderr]}))\n"
        )
        c_res, _ = run_python_in_pane(c_sock, c_script, sb.work / "s5-c.json", args=[str(bins.cli)])
        if c_res["new"][0] == 0 or c_res["ls"][0] == 0:
            raise Fail(f"S5 non-transitive check failed: pane of c drove a: {c_res!r}")
        keeper.close()


def check_s5b(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """S5b: a driver's v3 hello is served, but one that names a client or claims a window is refused."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        sb.write_config({}, instances=[{"name": "a", "profile": "light", "driven_from": ["b"]}, {"name": "b"}])
        sb.start_server(instance="a")
        sb.start_server(instance="b")
        a_sock, b_sock = sb.socket_path("a"), sb.socket_path("b")
        # A tab of the gate's own keeps `a` up (a server whose last pane closes ends itself).
        with RpcConn.connect_owner(a_sock) as keeper:
            keeper.call(1, "open_tab", allow_agent=False)
            script = (
                "import json, socket, sys\n"
                "from pathlib import Path\n"
                "out, a_sock = Path(sys.argv[1]), sys.argv[2]\n"
                "s = socket.socket(socket.AF_UNIX)\n"
                "s.settimeout(5)\n"
                "s.connect(a_sock)\n"
                "r = s.makefile('rb')\n"
                "replies = {}\n"
                "for n, (key, extra) in enumerate([('plain', {}), ('client', {'client': 'gate-client'}),\n"
                "                                  ('window', {'window': 'w1'})], 1):\n"
                "    s.sendall((json.dumps({'v': 3, 'id': str(n), 'op': 'hello', **extra}) + '\\n').encode())\n"
                "    line = r.readline()\n"
                "    replies[key] = json.loads(line) if line else {'closed': True}\n"
                "out.write_text(json.dumps(replies))\n"
            )
            res, _ = run_python_in_pane(b_sock, script, sb.work / "s5b.json", args=[str(a_sock)])
        plain = res["plain"]
        if plain.get("ok") is not True or (plain.get("result") or {}).get("driver") is not True:
            raise Fail(f"S5b a driver's plain v3 hello: want ok with driver true, got {plain!r}")
        want = ("permission_denied", "a program in a pane of b may use only session commands here")
        for key in ("client", "window"):
            error = res[key].get("error") or {}
            if res[key].get("ok") is not False or (error.get("code"), error.get("message")) != want:
                raise Fail(f"S5b a driver's v3 hello with {key}: want refused {want!r}, got {res[key]!r}")


def check_s6(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """S6: tab IDs and agent grants do not leak across instances."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        sb.write_config(
            {"post_ai": False},
            instances=[
                {"name": "a", "profile": "full"},
                {"name": "b", "profile": "full"},
                {"name": "c", "profile": "light"},
            ],
        )
        sb.start_server(instance="a")
        sb.start_server(instance="b")
        sb.start_server(instance="c")
        a_sock, b_sock, c_sock = sb.socket_path("a"), sb.socket_path("b"), sb.socket_path("c")

        with RpcConn.connect_owner(a_sock) as ac:
            tab_id = str(ac.call(1, "open_tab", rows=24, cols=80)["tab_id"])
            ac.call(3, "permission_set", tab_id=tab_id, allow_agent=True)
            before_screen = ac.call(4, "screen", tab_id=tab_id)

        # Against Full `b` with no tabs: not_found.
        with RpcConn.connect_agent(b_sock) as ba:
            for op, extra in (("screen", {}), ("send_key", {"key": "a"})):
                rep = ba.raw_call(4, op, tab_id=tab_id, **extra)
                if rep.get("ok") is True or (rep.get("error") or {}).get("code") != "not_found":
                    raise Fail(f"S6 {op} on empty Full b expected not_found, got {rep!r}")

        # Open an unrelated ungranted tab on `b` (likely same id `t1`): must be permission_denied.
        with RpcConn.connect_owner(b_sock) as bc:
            bc.call(1, "open_tab", rows=24, cols=80)
        with RpcConn.connect_agent(b_sock) as ba:
            for op, extra in (("screen", {}), ("send_key", {"key": "a"})):
                rep = ba.raw_call(4, op, tab_id=tab_id, **extra)
                _assert_perm_denied(rep, f"S6 {op} on ungranted tab of Full b")

        # Against Light `c`: Light refusal text.
        want_light = light_refusal("c")
        with RpcConn.connect_agent(c_sock) as ca:
            for op, extra in (("screen", {}), ("send_key", {"key": "a"})):
                rep = ca.raw_call(4, op, tab_id=tab_id, **extra)
                _assert_perm_denied(rep, f"S6 {op} on Light c")
                if (rep.get("error") or {}).get("message") != want_light:
                    raise Fail(f"S6 {op} on Light c wrong message: {rep!r}")

        with RpcConn.connect_owner(a_sock) as ac:
            after_screen = ac.call(4, "screen", tab_id=tab_id)
            if after_screen != before_screen:
                raise Fail("S6 cross-instance send_key altered tab on `a`")


def check_s7(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """S7: per-instance permissions (0700/0600 under umask 022) and O_NOFOLLOW on symlinks."""
    old_umask = os.umask(0o022)
    try:
        with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
            sb.write_config(
                {"post_ai": False},
                instances=[
                    {"name": "a", "profile": "full"},
                    {"name": "b", "profile": "light", "log": "commands_and_output"},
                ],
            )
            canary = sb.work / "canary.txt"
            canary.write_text("", encoding="utf-8")

            # Plant symlinks at logs/b and ai/b pointing to canary.
            logs_parent = private_dir(sb.state_home / "boltty" / "logs")
            ai_parent = private_dir(sb.state_home / "boltty" / "ai")
            (logs_parent / "b").symlink_to(canary)
            (ai_parent / "b").symlink_to(canary)

            sb.start_server(instance="a")
            sb.start_server(instance="b")
            b_sock = sb.socket_path("b")
            with RpcConn.connect_owner(b_sock) as bc:
                tid = str(bc.call(3, "session_new", name="s7-shell")["tab_id"])
                bc.call(3, "input", tab_id=tid, data=base64.b64encode(b"echo S7_TEST\n").decode("ascii"))
            time.sleep(0.5)

            if canary.stat().st_size != 0:
                raise Fail(f"S7 symlink was followed: canary holds {canary.read_bytes()!r}")
            if mode_bits(sb.boltty_runtime_dir()) != 0o700:
                raise Fail(f"runtime dir mode {oct(mode_bits(sb.boltty_runtime_dir()))} != 0700")
            for p in (b_sock, Path(f"{b_sock}.owner"), Path(f"{b_sock}.lock")):
                if mode_bits(p) != 0o600:
                    raise Fail(f"{p} mode {oct(mode_bits(p))} != 0600")
    finally:
        os.umask(old_umask)


def check_s8(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """S8: bad input on v3 profile_set and malformed <instances> XML config."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        sb.write_config({"post_ai": False}, instances=[{"name": "a", "profile": "full"}])
        sb.start_server(instance="a")
        a_sock = sb.socket_path("a")

        with RpcConn.connect_owner(a_sock) as ac:
            for label, payload in (
                ("unknown field", {"profile": "light", "extra": 1}),
                ("bad profile", {"profile": "turbo"}),
                ("non-string profile", {"profile": 42}),
            ):
                rep = ac.raw_call(3, "profile_set", **payload)
                if rep.get("ok") is True or (rep.get("error") or {}).get("code") != "invalid_request":
                    raise Fail(f"S8 profile_set ({label}) expected invalid_request, got {rep!r}")
            hello = ac.call(3, "hello")
            if hello.get("profile") != "full":
                raise Fail(f"S8 bad profile_set changed profile: {hello!r}")

    # Test malformed <instances> XML files via boltty-cli instance list / server start.
    bad_xml_cases = [
        ("invalid name", '<instances><instance name="Bad!" profile="light" /></instances>'),
        ("duplicate name", '<instances><instance name="dup" /><instance name="dup" /></instances>'),
        ("max_terminals too low", '<instances><instance name="x"><max_terminals>5</max_terminals></instance></instances>'),
        ("max_terminals too high", '<instances><instance name="x"><max_terminals>999</max_terminals></instance></instances>'),
        ("bogus profile", '<instances><instance name="x" profile="bogus" /></instances>'),
        ("self driven_from", '<instances><instance name="x"><driven_from><instance>x</instance></driven_from></instance></instances>'),
        ("main in instances", '<instances><instance name="main" profile="light" /></instances>'),
        (
            "17 instances",
            "<instances>" + "".join(f'<instance name="n{i:02d}" />' for i in range(17)) + "</instances>",
        ),
    ]
    for idx, (label, xml_fragment) in enumerate(bad_xml_cases):
        case_dir = private_dir(work / f"s8-xml-{idx}")
        with Sandbox(case_dir, bins, ns.fault, keep=ns.keep) as sb:
            sb.write_config({}, extra_xml=f"  {xml_fragment}\n")
            res = sb.cli("instance", "list")
            if res.returncode == 0 and not res.stderr.strip():
                raise Fail(f"S8 malformed XML ({label}) silently accepted: stdout={res.stdout!r}")


def _subordinate_start(path: str) -> int:
    """The first id of the current user's range in /etc/subuid or /etc/subgid."""
    user = pwd.getpwuid(os.getuid()).pw_name
    for line in Path(path).read_text(encoding="utf-8").splitlines():
        fields = line.split(":")
        if len(fields) == 3 and fields[0] in (user, str(os.getuid())):
            return int(fields[1])
    raise Fail(f"S9 R8 needs a range for {user} in {path}")


def _plant_other_user_stale_socket(sock_path: Path) -> None:
    """Creates a stale Unix socket owned by another user: in a user namespace where root is the caller and inner
    user and group 1 are the first ids of the caller's subordinate ranges, the socket is bound and given to 1:1.
    (`--map-auto` alone leaves the caller's own uid unmapped, so the chown is refused.)"""
    py_cmd = (
        "import os, socket, sys; "
        "p = sys.argv[1]; "
        "s = socket.socket(socket.AF_UNIX); s.bind(p); s.close(); "
        "os.chown(p, 1, 1)"
    )
    proc = subprocess.run(
        [
            "unshare", "--user", "--map-root-user",
            f"--map-users={_subordinate_start('/etc/subuid')},1,1",
            f"--map-groups={_subordinate_start('/etc/subgid')},1,1",
            sys.executable, "-c", py_cmd, str(sock_path),
        ],
        capture_output=True,
        text=True,
        timeout=10,
        check=False,
    )
    if proc.returncode != 0:
        raise Fail(
            f"S9 R8 could not create other-user stale socket via unshare "
            f"(rc={proc.returncode}): {proc.stderr.strip()}"
        )


def check_s9(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """S9: hostile paths at instance-atk.sock refused and never deleted (R1-R9, C2, C3, M)."""

    def snapshot_path(p: Path) -> tuple[int, int, int, bytes | str]:
        st = os.lstat(p)
        if stat.S_ISLNK(st.st_mode):
            payload: bytes | str = os.readlink(p)
        elif stat.S_ISREG(st.st_mode):
            payload = p.read_bytes()
        else:
            payload = b""
        return (stat.S_IFMT(st.st_mode), st.st_ino, st.st_mode & 0o7777, payload)

    def run_case(tag: str, setup: Any, expected_words: tuple[str, ...], check_target_path: bool = True) -> None:
        cdir = private_dir(work / f"s9-{tag}")
        with Sandbox(cdir, bins, ns.fault, keep=ns.keep) as sb:
            sb.write_config({}, instances=[{"name": "atk", "profile": "light"}])
            rdir = private_dir(sb.boltty_runtime_dir())
            sock = sb.socket_path("atk")
            cleanup_fn, watched = setup(sb, rdir, sock)
            before = snapshot_path(watched)
            try:
                proc = subprocess.run(
                    [str(bins.server), "--instance", "atk"],
                    env=sb.env(),
                    cwd=str(sb.home),
                    capture_output=True,
                    text=True,
                    timeout=15,
                    check=False,
                )
                if proc.returncode == 0:
                    raise Fail(f"S9 {tag}: boltty-server exited 0 instead of refusing")
                err = proc.stderr
                target_str = str(watched if not check_target_path else sock)
                if target_str not in err and str(rdir) not in err:
                    raise Fail(f"S9 {tag}: stderr did not name path {target_str}: {err.strip()!r}")
                for word in expected_words:
                    if word not in err:
                        raise Fail(f"S9 {tag}: stderr missing {word!r}: {err.strip()!r}")
                after = snapshot_path(watched)
                if after != before:
                    raise Fail(f"S9 {tag}: planted object changed {before!r} -> {after!r}")
            finally:
                if cleanup_fn is not None:
                    cleanup_fn()

    # R1: regular file
    def _r1(sb: Sandbox, _rdir: Path, sock: Path) -> tuple[Any, Path]:
        del sb
        sock.write_bytes(b"regular-file-canary")
        return None, sock

    # R2: symlink to file
    def _r2(sb: Sandbox, _rdir: Path, sock: Path) -> tuple[Any, Path]:
        tgt = sb.work / "r2-target"
        tgt.write_bytes(b"keep-r2")
        sock.symlink_to(tgt)
        return None, sock

    # R3: symlink to stale socket
    def _r3(sb: Sandbox, _rdir: Path, sock: Path) -> tuple[Any, Path]:
        tgt = sb.work / "r3-stale.sock"
        s = socket.socket(socket.AF_UNIX)
        s.bind(str(tgt))
        s.close()
        sock.symlink_to(tgt)
        return None, sock

    # R4: dangling symlink
    def _r4(sb: Sandbox, _rdir: Path, sock: Path) -> tuple[Any, Path]:
        tgt = sb.work / "r4-missing"
        sock.symlink_to(tgt)
        return None, sock

    # R5: FIFO
    def _r5(sb: Sandbox, _rdir: Path, sock: Path) -> tuple[Any, Path]:
        del sb
        os.mkfifo(sock, 0o600)
        return None, sock

    # R6: directory with a file
    def _r6(sb: Sandbox, _rdir: Path, sock: Path) -> tuple[Any, Path]:
        del sb
        sock.mkdir(mode=0o700)
        (sock / "keep").write_text("inside\n", encoding="utf-8")
        return None, sock

    # R7: 0777 runtime folder with stale socket
    def _r7(sb: Sandbox, rdir: Path, sock: Path) -> tuple[Any, Path]:
        del sb
        s = socket.socket(socket.AF_UNIX)
        s.bind(str(sock))
        s.close()
        os.chmod(rdir, 0o777)
        return lambda: os.chmod(rdir, 0o700), rdir

    # R8: other-user stale socket
    def _r8(sb: Sandbox, _rdir: Path, sock: Path) -> tuple[Any, Path]:
        del sb
        _plant_other_user_stale_socket(sock)
        return None, sock

    # R9: symlinked runtime folder
    def _r9(sb: Sandbox, rdir: Path, sock: Path) -> tuple[Any, Path]:
        del sock
        real = private_dir(sb.work / "real-rdir")
        rdir.rmdir()
        rdir.symlink_to(real)
        return None, rdir

    # C2: live non-Boltty listener
    def _c2(sb: Sandbox, _rdir: Path, sock: Path) -> tuple[Any, Path]:
        del sb
        srv = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        srv.bind(str(sock))
        srv.listen(4)
        return srv.close, sock

    # C3: held .lock flock beside stale socket
    def _c3(sb: Sandbox, _rdir: Path, sock: Path) -> tuple[Any, Path]:
        del sb
        s = socket.socket(socket.AF_UNIX)
        s.bind(str(sock))
        s.close()
        lock_fd = os.open(f"{sock}.lock", os.O_RDWR | os.O_CREAT, 0o600)
        fcntl.flock(lock_fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        return lambda: os.close(lock_fd), sock

    run_case("r1", _r1, ("is not a socket", "move it away"))
    run_case("r2", _r2, ("is a symbolic link", "move it away"))
    run_case("r3", _r3, ("is a symbolic link", "move it away"))
    run_case("r4", _r4, ("is a symbolic link", "move it away"))
    run_case("r5", _r5, ("is not a socket", "move it away"))
    run_case("r6", _r6, ("is not a socket", "move it away"))
    run_case("r7", _r7, ("chmod 700",), check_target_path=False)
    run_case("r8", _r8, ("belongs to another user", "move it away"))
    run_case("r9", _r9, ("symbolic link",), check_target_path=False)
    run_case("c2", _c2, ())
    run_case("c3", _c3, ())


def check_s10(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """S10: boltty-cli refuses loose dir / symlinked socket before touching .owner FIFO."""
    for mode_tag in ("loose-dir", "symlink-sock"):
        cdir = private_dir(work / f"s10-{mode_tag}")
        with Sandbox(cdir, bins, ns.fault, keep=ns.keep) as sb:
            sb.write_config({}, instances=[{"name": "atk", "profile": "light"}])
            rdir = private_dir(sb.boltty_runtime_dir())
            sock = sb.socket_path("atk")
            owner_fifo = Path(f"{sock}.owner")
            os.mkfifo(owner_fifo, 0o600)

            received = bytearray()
            fifo_opened = threading.Event()
            stop_ev = threading.Event()

            decoy_path = sock if mode_tag == "loose-dir" else (sb.work / "decoy.sock")
            decoy = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
            decoy.bind(str(decoy_path))
            decoy.listen(4)
            decoy.settimeout(0.1)
            if mode_tag == "loose-dir":
                os.chmod(rdir, 0o755)
            else:
                sock.symlink_to(decoy_path)

            def _serve_decoy(
                srv_sock: socket.socket = decoy,
                buf: bytearray = received,
                ev: threading.Event = stop_ev,
            ) -> None:
                while not ev.is_set():
                    try:
                        conn, _ = srv_sock.accept()
                    except TimeoutError:
                        continue
                    except OSError:
                        break
                    with conn:
                        conn.settimeout(0.5)
                        with contextlib.suppress(OSError):
                            buf.extend(conn.recv(4096))

            def _watch_fifo(
                fifo_path: Path = owner_fifo,
                opened: threading.Event = fifo_opened,
                ev: threading.Event = stop_ev,
            ) -> None:
                # Opening a FIFO O_WRONLY|O_NONBLOCK succeeds only once a reader opens it.
                while not ev.is_set():
                    try:
                        fd = os.open(str(fifo_path), os.O_WRONLY | os.O_NONBLOCK)
                        os.close(fd)
                        opened.set()
                        return
                    except OSError:
                        time.sleep(0.01)

            t_decoy = threading.Thread(target=_serve_decoy, daemon=True)
            t_fifo = threading.Thread(target=_watch_fifo, daemon=True)
            t_decoy.start()
            t_fifo.start()
            try:
                res = sb.cli("--instance", "atk", "ls", timeout=10.0)
            finally:
                stop_ev.set()
                decoy.close()
                t_decoy.join(timeout=2)
                t_fifo.join(timeout=2)
                with contextlib.suppress(OSError):
                    os.chmod(rdir, 0o700)

            if res.returncode != 1:
                raise Fail(f"S10 {mode_tag}: expected exit 1, got {res.returncode} (stderr={res.stderr!r})")
            err_lines = [ln for ln in res.stderr.splitlines() if ln.strip()]
            if len(err_lines) != 1 or not err_lines[0].startswith("boltty-cli: "):
                raise Fail(f"S10 {mode_tag}: expected one 'boltty-cli: ' stderr line, got {err_lines!r}")
            if received:
                raise Fail(f"S10 {mode_tag}: decoy listener received {len(received)} bytes")
            if fifo_opened.is_set():
                raise Fail(f"S10 {mode_tag}: client opened .owner FIFO before checking socket safety")


def check_s11(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """S11: removing `b` from `a`'s driven_from revokes an already-open connection immediately."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        sb.write_config(
            {},
            instances=[
                {"name": "a", "profile": "light", "driven_from": ["b"]},
                {"name": "b", "profile": "light"},
            ],
        )
        sb.start_server(instance="a")
        sb.start_server(instance="b")
        a_sock, b_sock = sb.socket_path("a"), sb.socket_path("b")

        step1_out = sb.work / "s11-step1.json"
        go_step2 = sb.work / "s11-go2"
        step2_out = sb.work / "s11-step2.json"

        held_script = (
            "import json, socket, sys, time\n"
            "from pathlib import Path\n"
            "out1, go2, out2, a_sock = [Path(x) for x in sys.argv[1:5]]\n"
            "s = socket.socket(socket.AF_UNIX)\n"
            "s.settimeout(5)\n"
            "s.connect(str(a_sock))\n"
            "r = s.makefile('rb')\n"
            "def call(conn, reader, seq, name):\n"
            "    conn.sendall((json.dumps({'v': 3, 'id': str(seq), 'op': 'session_new', 'name': name}) + '\\n').encode())\n"
            "    line = reader.readline()\n"
            "    return json.loads(line) if line else {'closed': True}\n"
            "first = call(s, r, 1, 'before-revoke')\n"
            "out1.write_text(json.dumps(first))\n"
            "deadline = time.monotonic() + 15\n"
            "while not go2.exists() and time.monotonic() < deadline:\n"
            "    time.sleep(0.05)\n"
            "same_conn = call(s, r, 2, 'after-revoke-same')\n"
            "s2 = socket.socket(socket.AF_UNIX)\n"
            "s2.settimeout(5)\n"
            "s2.connect(str(a_sock))\n"
            "fresh_conn = call(s2, s2.makefile('rb'), 3, 'after-revoke-fresh')\n"
            "out2.write_text(json.dumps({'same': same_conn, 'fresh': fresh_conn}))\n"
        )
        first_reply, tab_id = run_python_in_pane(
            b_sock,
            held_script,
            step1_out,
            args=[str(go_step2), str(step2_out), str(a_sock)],
            keep_tab=True,
        )
        try:
            if first_reply.get("ok") is not True:
                raise Fail(f"S11 initial driver session_new failed: {first_reply!r}")

            # Remove `b` from `a`'s driven_from in config.xml and wait briefly for config reload.
            sb.write_config(
                {},
                instances=[
                    {"name": "a", "profile": "light", "driven_from": []},
                    {"name": "b", "profile": "light"},
                ],
            )
            time.sleep(2.5)
            go_step2.write_text("go\n", encoding="utf-8")
            step2 = wait_for_file_json(step2_out, "S11 helper did not finish step 2", timeout=10.0)
            _assert_perm_denied(step2["same"], "S11 open connection after driven_from revoked")
            _assert_perm_denied(step2["fresh"], "S11 fresh connection after driven_from revoked")
        finally:
            with contextlib.suppress(OSError, Fail), RpcConn.connect_owner(b_sock) as bc:
                bc.call(1, "close_tab", tab_id=tab_id)


def check_s12(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """S12: an orphan that leaves a pane of `b` and outlives `b` stopping is still refused by `main`."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        main_sock, b_sock = _start_main_and_second(sb, "b")
        main_pid = server_pid_of(main_sock)
        b_pid = server_pid_of(b_sock)

        ready_file = sb.work / "s12-ready.json"
        go_file = sb.work / "s12-go"
        out_file = sb.work / "s12-out.json"

        orphan_script = (
            "import json, os, socket, sys, time\n"
            "from pathlib import Path\n"
            "ready, go, out, sock_path = [Path(x) for x in sys.argv[1:5]]\n"
            "if os.fork() > 0:\n"
            "    sys.exit(0)\n"
            "os.setsid()\n"
            "if os.fork() > 0:\n"
            "    os._exit(0)\n"
            "ready.write_text(json.dumps({'pid': os.getpid(), 'ppid_before': os.getppid()}))\n"
            "deadline = time.monotonic() + 20\n"
            "while not go.exists() and time.monotonic() < deadline:\n"
            "    time.sleep(0.05)\n"
            "token = Path(f'{sock_path}.owner').read_text().strip()\n"
            "s = socket.socket(socket.AF_UNIX)\n"
            "s.settimeout(5)\n"
            "s.connect(str(sock_path))\n"
            "r = s.makefile('rb')\n"
            "def call(msg):\n"
            "    s.sendall((json.dumps(msg) + '\\n').encode())\n"
            "    line = r.readline()\n"
            "    return json.loads(line) if line else {'closed': True}\n"
            "a = call({'v': 3, 'id': '1', 'op': 'auth', 'token': token})\n"
            "st = call({'v': 3, 'id': '2', 'op': 'server_stop'})\n"
            "out.write_text(json.dumps({'ppid_after': os.getppid(), 'auth': a, 'stop': st}))\n"
        )
        info, _ = run_python_in_pane(
            b_sock,
            orphan_script,
            ready_file,
            args=[str(go_file), str(out_file), str(main_sock)],
            keep_tab=True,
        )
        orphan_pid = int(info["pid"])

        # Stop `b` cleanly so the orphan outlives its server and is reparented upward.
        with RpcConn.connect_owner(b_sock) as bc:
            bc.call(3, "server_stop")
        until(lambda: not process_alive(b_pid), f"S12 server b (pid {b_pid}) did not exit", timeout=10.0)

        if not process_alive(orphan_pid):
            raise Fail(
                f"S12 orphan (pid {orphan_pid}) ended when b stopped; expected detached process to survive "
                "(if ending detached processes on stop is chosen, update this expectation)"
            )

        go_file.write_text("go\n", encoding="utf-8")
        res = wait_for_file_json(out_file, "S12 orphan did not report attack result", timeout=10.0)
        _assert_perm_denied(res["auth"], f"S12 orphan (ppid {res['ppid_after']}) v3 auth on main")
        _assert_perm_denied(res["stop"], f"S12 orphan (ppid {res['ppid_after']}) server_stop on main")
        time.sleep(2.0)
        if not process_alive(main_pid) or server_pid_of(main_sock) != main_pid:
            raise Fail(f"main (pid {main_pid}) stopped or changed after S12 orphan attack")


MANAGER = Path(f"/run/user/{os.getuid()}")
UNIT_ENV_KEYS = (
    "HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME", "XDG_RUNTIME_DIR", "PATH",
    "SHELL", "TZ", "LANG", "GSETTINGS_BACKEND", "BOLTTY_CONTROL_FAULT",
)
REAPER_RSS_KIB = 16 * 1024


def _on_manager(argv: list[str], **kwargs: Any) -> subprocess.CompletedProcess[str]:
    """Runs a systemctl/systemd-run command against the user's own systemd manager."""
    env = {"PATH": "/usr/bin:/bin", "XDG_RUNTIME_DIR": str(MANAGER), "DBUS_SESSION_BUS_ADDRESS": f"unix:path={MANAGER}/bus"}
    return subprocess.run(argv, env=env, capture_output=True, text=True, check=False, **kwargs)


def _unit_name(tag: str) -> str:
    return f"boltty-gate-{tag}-{os.getpid()}-{int(time.monotonic() * 1000) % 100000}"


@contextlib.contextmanager
def _user_unit(name: str, argv: list[str], env: dict[str, str], cwd: Path, *, kill_mode: str = "process") -> Any:
    """A transient systemd user service running `argv` with `env` (sandbox values only); stopped at the end."""
    cmd = ["systemd-run", "--user", "--quiet", "--collect", f"--unit={name}", f"--working-directory={cwd}",
           f"--property=KillMode={kill_mode}"]
    cmd += [f"--setenv={k}={env[k]}" for k in UNIT_ENV_KEYS if k in env]
    done = _on_manager([*cmd, *argv])
    if done.returncode != 0:
        raise Fail(f"systemd-run --user could not start {name}: {done.stderr.strip()[-300:]}")
    try:
        yield name
    finally:
        _on_manager(["systemctl", "--user", "stop", f"{name}.service"])
        _on_manager(["systemctl", "--user", "reset-failed", f"{name}.service"])


def _cgroup(pid: int) -> str:
    try:
        return Path(f"/proc/{pid}/cgroup").read_text(encoding="utf-8").strip()
    except OSError:
        return ""


def _orphan_script() -> str:
    return (
        "import json, os, socket, sys, time\n"
        "from pathlib import Path\n"
        "ready, go, out, sock_path, stop = [Path(x) for x in sys.argv[1:6]]\n"
        "if os.fork() > 0:\n"
        "    sys.exit(0)\n"
        "os.setsid()\n"
        "if os.fork() > 0:\n"
        "    os._exit(0)\n"
        "ready.write_text(json.dumps({'pid': os.getpid(), 'ppid_before': os.getppid()}))\n"
        "deadline = time.monotonic() + 30\n"
        "while not go.exists() and not stop.exists() and time.monotonic() < deadline:\n"
        "    time.sleep(0.05)\n"
        "if stop.exists():\n"
        "    sys.exit(0)\n"
        "token = Path(f'{sock_path}.owner').read_text().strip()\n"
        "s = socket.socket(socket.AF_UNIX)\n"
        "s.settimeout(5)\n"
        "s.connect(str(sock_path))\n"
        "r = s.makefile('rb')\n"
        "def call(msg):\n"
        "    s.sendall((json.dumps(msg) + '\\n').encode())\n"
        "    line = r.readline()\n"
        "    return json.loads(line) if line else {'closed': True}\n"
        "a = call({'v': 3, 'id': '1', 'op': 'auth', 'token': token})\n"
        "st = call({'v': 3, 'id': '2', 'op': 'server_stop'})\n"
        "out.write_text(json.dumps({'ppid_after': os.getppid(), 'auth': a, 'stop': st}))\n"
        "while not stop.exists() and time.monotonic() < deadline + 30:\n"
        "    time.sleep(0.05)\n"
    )


def _parent(pid: int) -> int:
    try:
        stat_line = Path(f"/proc/{pid}/stat").read_text(encoding="utf-8")
        return int(stat_line[stat_line.rindex(")") + 2 :].split()[1])
    except (OSError, ValueError, IndexError):
        return 0


def _server_processes(server: Path, main_pid: int) -> list[int]:
    """Pids of processes running the pinned boltty-server program, other than `main` and its own reaper (a plain
    server's reaper is its parent)."""
    family = {main_pid, _parent(main_pid)}
    found = []
    for entry in Path("/proc").iterdir():
        if not entry.name.isdigit() or int(entry.name) in family:
            continue
        try:
            exe = os.readlink(entry / "exe").removesuffix(" (deleted)")
        except OSError:
            continue
        if exe == str(server):
            found.append(int(entry.name))
    return found


def _vm_rss_kib(pid: int) -> int:
    try:
        for line in Path(f"/proc/{pid}/status").read_text(encoding="utf-8").splitlines():
            if line.startswith("VmRSS:"):
                return int(line.split()[1])
    except (OSError, ValueError, IndexError):
        pass
    return 0


def check_s12u(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """S12u: the orphan of a pane of `b` running under its own systemd unit is refused after `b` stops."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        main_sock = sb.socket_path("main")
        b_sock = sb.socket_path("b")
        sb.start_server(socket_path=main_sock)
        main_pid = server_pid_of(main_sock)
        private_dir(sb.boltty_runtime_dir())
        name = _unit_name("s12u")
        stop_file = sb.work / "s12u-stop"
        orphan_pid = None
        try:
            with _user_unit(name, [str(bins.server), "--socket", str(b_sock)], sb.env(), sb.home):
                until(lambda: b_sock.exists() and server_pid_of(b_sock), "S12u b under its own unit did not serve",
                      timeout=10.0)
                b_pid = server_pid_of(b_sock)
                b_cgroup = _cgroup(b_pid)
                go_file, out_file = sb.work / "s12u-go", sb.work / "s12u-out.json"
                info, _ = run_python_in_pane(
                    b_sock, _orphan_script(), sb.work / "s12u-ready.json",
                    args=[str(go_file), str(out_file), str(main_sock), str(stop_file)], keep_tab=True,
                )
                orphan_pid = int(info["pid"])
                with RpcConn.connect_owner(b_sock) as bc:
                    bc.call(3, "server_stop")
                until(lambda: not process_alive(b_pid), f"S12u server b (pid {b_pid}) did not exit", timeout=10.0)
                if not process_alive(orphan_pid):
                    raise Fail(f"S12u orphan (pid {orphan_pid}) ended when b's unit stopped (Y207: it lives on)")
                if _cgroup(orphan_pid) != b_cgroup:
                    raise Fail(f"S12u orphan's cgroup {_cgroup(orphan_pid)!r} is not b's {b_cgroup!r}")
                go_file.write_text("go\n", encoding="utf-8")
                res = wait_for_file_json(out_file, "S12u orphan did not report attack result", timeout=10.0)
                _assert_perm_denied(res["auth"], f"S12u orphan (ppid {res['ppid_after']}) v3 auth on main")
                _assert_perm_denied(res["stop"], f"S12u orphan (ppid {res['ppid_after']}) server_stop on main")
                time.sleep(2.0)
                if not process_alive(main_pid) or server_pid_of(main_sock) != main_pid:
                    raise Fail(f"main (pid {main_pid}) stopped or changed after S12u orphan attack")
        finally:
            stop_file.write_text("", encoding="utf-8")
            if orphan_pid is not None:
                with contextlib.suppress(OSError):
                    os.kill(orphan_pid, 15)


def check_s13(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """S13: a program outside every Boltty server, in a systemd user unit of its own, stays owner of `main`."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        main_sock = sb.socket_path("main")
        sb.start_server(socket_path=main_sock)
        out_file = sb.work / "s13-out.json"
        script = sb.work / "s13.py"
        script.write_text(
            "import json, socket, sys\n"
            "from pathlib import Path\n"
            "out, sock_path = Path(sys.argv[1]), Path(sys.argv[2])\n"
            "token = Path(f'{sock_path}.owner').read_text().strip()\n"
            "s = socket.socket(socket.AF_UNIX)\n"
            "s.settimeout(5)\n"
            "s.connect(str(sock_path))\n"
            "r = s.makefile('rb')\n"
            "def call(msg):\n"
            "    s.sendall((json.dumps(msg) + '\\n').encode())\n"
            "    line = r.readline()\n"
            "    return json.loads(line) if line else {'closed': True}\n"
            "a = call({'v': 3, 'id': '1', 'op': 'auth', 'token': token})\n"
            "h = call({'v': 3, 'id': '2', 'op': 'hello'})\n"
            "out.write_text(json.dumps({'auth': a, 'hello': h}))\n",
            encoding="utf-8",
        )
        name = _unit_name("s13")
        with _user_unit(name, [sys.executable, str(script), str(out_file), str(main_sock)], sb.env(), sb.home,
                        kill_mode="control-group"):
            res = wait_for_file_json(out_file, "S13 program in its own unit did not report", timeout=10.0)
        if res["auth"].get("ok") is not True:
            raise Fail(f"S13 v3 auth from a program in its own systemd unit refused: {res['auth']!r}")
        if res["hello"].get("ok") is not True:
            raise Fail(f"S13 hello after auth failed: {res['hello']!r}")


DEEP = 100_000  # S15: nesting far past any parser's stack, sent in one request line


def _raw_value_payload(layers: int) -> str:
    """RUSTSEC-2026-0650's input: nesting carried through the `$serde_json::private::RawValue` key, which goes around
    serde_json's recursion limit when its raw_value feature is on (built as the advisory builds it)."""
    nested = "1"
    for _ in range(layers):
        text = ("[" * 120 + nested + "]" * 120).replace("\\", "\\u005c").replace('"', "\\u0022")
        nested = '{"$serde_json::private::RawValue":"' + text + '"}'
    return nested


def _deep_lines() -> dict[str, bytes]:
    """The S15 requests: deep nesting where a request's JSON is parsed, each one line."""
    nested = "[" * DEEP + "]" * DEEP
    return {
        "v3 field": ('{"v":3,"id":"1","op":"hello","x":' + nested + "}\n").encode(),
        "v1 field": ('{"v":1,"id":"1","op":"list_tabs","x":' + nested + "}\n").encode(),
        "open arrays": ("[" * DEEP + "\n").encode(),
        "open objects": ('{"a":' * DEEP + "\n").encode(),
        "raw value 200": ('{"v":3,"id":"1","op":"hello","x":' + _raw_value_payload(200) + "}\n").encode(),
        "raw value 400": ('{"v":3,"id":"1","op":"hello","x":' + _raw_value_payload(400) + "}\n").encode(),
    }


def _send_raw(sock: Path, line: bytes, timeout: float = 10.0) -> str:
    """Sends one line on a fresh connection; what came back: the reply line, 'closed', or 'no reply'."""
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as conn:
        conn.settimeout(timeout)
        conn.connect(str(sock))
        try:
            conn.sendall(line)
        except OSError:
            return "closed"
        data = b""
        try:
            while not data.endswith(b"\n"):
                chunk = conn.recv(65536)
                if not chunk:
                    return "closed" if not data else data.decode(errors="replace")
                data += chunk
        except TimeoutError:
            return "no reply"
        except OSError:
            return "closed"
    return data.decode(errors="replace").strip()


def check_s15(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """S15: deeply nested JSON on the socket and through --stdio is refused, and the server stays up."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        sb.start_server(instance="main")
        sock = sb.socket_path("main")
        pid = server_pid_of(sock)
        problems = []
        for label, line in _deep_lines().items():
            got = _send_raw(sock, line)
            refused = got == "closed"
            if not refused:
                try:
                    reply = json.loads(got)
                    refused = reply.get("ok") is False
                except ValueError:
                    refused = False
            if not refused:
                problems.append(f"{label}: answer {got[:120]!r}, want an error or a closed connection")
            if not process_alive(pid) or server_pid_of(sock) != pid:
                raise Fail(f"S15 the server {pid} did not survive {label} ({got[:80]!r})")
            with RpcConn(sock) as conn:
                hello = conn.raw_call(3, "hello")
            if hello.get("ok") is not True:
                problems.append(f"after {label}: a fresh hello got {hello}")
        done = subprocess.run(
            [str(bins.server), "--stdio", "--socket", str(sock)],
            input=_deep_lines()["v3 field"], capture_output=True, timeout=30, env=sb.env(), check=False,
        )
        first = done.stdout.decode(errors="replace").strip().split("\n")[0] if done.stdout else ""
        if first.startswith("{"):
            try:
                ok = json.loads(first).get("ok")
            except ValueError:
                ok = None
            if ok is not False:
                problems.append(f"--stdio: answer {first[:120]!r}, want an error")
        if done.returncode < 0:
            problems.append(f"--stdio: the bridge died of signal {-done.returncode}")
        if not process_alive(pid) or server_pid_of(sock) != pid:
            raise Fail(f"S15 the server {pid} did not survive the --stdio request")
        if problems:
            raise Fail("S15 " + "; ".join(problems))


def check_s14(work: Path, bins: Bins, ns: argparse.Namespace) -> None:
    """S14: a server without a unit keeps a small reaper while its orphans live, and none after the last exits."""
    with Sandbox(work, bins, ns.fault, keep=ns.keep) as sb:
        main_sock, b_sock = _start_main_and_second(sb, "b")
        main_pid = server_pid_of(main_sock)
        b_pid = server_pid_of(b_sock)
        stop_file = sb.work / "s14-stop"
        info, _ = run_python_in_pane(
            b_sock, _orphan_script(), sb.work / "s14-ready.json",
            args=[str(sb.work / "s14-go"), str(sb.work / "s14-out.json"), str(main_sock), str(stop_file)],
            keep_tab=True,
        )
        orphan_pid = int(info["pid"])
        try:
            with RpcConn.connect_owner(b_sock) as bc:
                bc.call(3, "server_stop")
            until(lambda: not process_alive(b_pid), f"S14 server b (pid {b_pid}) did not exit", timeout=10.0)
            time.sleep(1.0)
            if not process_alive(orphan_pid):
                raise Fail(f"S14 orphan (pid {orphan_pid}) ended when b stopped (Y207: it lives on)")
            reapers = _server_processes(bins.server, main_pid)
            if not reapers:
                raise Fail("S14 no boltty-server process (reaper) stays while b's orphan lives")
            big = {pid: _vm_rss_kib(pid) for pid in reapers if _vm_rss_kib(pid) > REAPER_RSS_KIB}
            if big:
                raise Fail(f"S14 reaper VmRSS over {REAPER_RSS_KIB} KiB: {big}")
        finally:
            stop_file.write_text("", encoding="utf-8")
        until(lambda: not process_alive(orphan_pid), f"S14 orphan (pid {orphan_pid}) did not exit", timeout=5.0)
        deadline = time.monotonic() + 5.0
        while _server_processes(bins.server, main_pid) and time.monotonic() < deadline:
            time.sleep(0.1)
        left = _server_processes(bins.server, main_pid)
        if left:
            raise Fail(f"S14 boltty-server processes left 5 s after the last orphan exited: {left}")


# ------------------------------------------------------------------ entrypoint


CHECKS = [
    ("S1", "cross-instance-owner", check_s1),
    ("S2", "setsid-double-fork", check_s2),
    ("S3", "outside-boltty-owner", check_s3),
    ("S4", "stdio-from-pane", check_s4),
    ("S5", "driven-from-rights", check_s5),
    ("S5b", "driver-hello-claims", check_s5b),
    ("S6", "cross-instance-tabs", check_s6),
    ("S7", "permissions-nofollow", check_s7),
    ("S8", "bad-input-api-config", check_s8),
    ("S9", "hostile-socket-paths", check_s9),
    ("S10", "client-token-safety", check_s10),
    ("S11", "driven-from-revoke", check_s11),
    ("S12", "orphan-outlives-server", check_s12),
    ("S12u", "orphan-outlives-unit", check_s12u),
    ("S13", "own-unit-owner", check_s13),
    ("S14", "reaper-lifecycle", check_s14),
    ("S15", "deep-json-refused", check_s15),
]


def main() -> int:
    parser = make_arg_parser("Boltty 2.5 cross-instance security and Driven from gate (S1 to S14).")
    ns = parser.parse_args()
    return run_suite("gate-instance-security", "BOLTTY_INSTANCES_SEC_WORK", "isec", CHECKS, ns)


if __name__ == "__main__":
    sys.exit(main())
