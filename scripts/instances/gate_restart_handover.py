#!/usr/bin/env python3
"""Restart handover gate: sessions surviving boltty-cli server restart, server reset, systemd reload and Settings > Servers Restart.

Usage: gate_restart_handover.py [--app WINDOW] [--server SERVER] [--cli CLI] [--samples DIR]
                                [--fault NAME] [--only H1,H6] [--systemd] [--manual-ok] [--keep]

Every run uses private servers, sockets, HOME, XDG folders (gate_work.work_folder) and private Xvfb displays
(300 to 399), under the window-gate lock; nothing touches the user's own Boltty server or display.

Fixed contract strings (from mockups/instances-windows.html and designs/2.5-decisions.md):
  Restart success line (stdout and card note):
    "Session server restarted (version V). N shells kept running." ("1 shell kept running." for N == 1)
  Restart refusal hint (stderr, exit 1):
    main:  "To end the shells and start afresh: boltty-cli server reset"
    other: "To end the shells and start afresh: boltty-cli --instance NAME server reset"
  Restart refusal when keep_shells_on_upgrade is false (stderr, exit 1):
    main:  "To go ahead: boltty-cli server restart --end-shells"
    other: "To go ahead: boltty-cli --instance NAME server restart --end-shells"
  Reset confirmation dialog (Settings > Servers, when panes > 0):
    title "Reset the server NAME?", body holds "This ends N shells and agents.", buttons "Keep it" (focused) and
    "Reset NAME".
  State format version: 10 (v3 hello state_format == 10; saved samples v1.state through v10.state). Format 6 carries
  session logs and runner sessions (H10), 7 window groups, 8 the values kept on sessions, 9 the runs; the number is
  fixed here, never read from the build under test.

Checks, expected results fixed before the build:
  H1  restart-keeps-shells     boltty-cli server restart (on main) and boltty-cli --instance agents server restart
                               keep every shell alive with the same server pid, continuous counter output and exact
                               stdout "Session server restarted (version V). N shells kept running." (singular for 1);
                               restarting a stopped configured instance starts a fresh server (exit 0).
  H2  restart-refusal          When an ACP agent is mid-turn, boltty-cli server restart and --instance work server
                               restart exit 1 with the ACP refusal and the exact server reset hint; neither falls back
                               to ending shells or restarting the server.
  H3  server-reset-and-confirm boltty-cli --instance agents server reset ends old shells and restores saved layout
                               tabs (and starts a fresh server when stopped). In Settings > Servers, Reset… on a
                               running server with panes opens "Reset the server NAME?" with Keep it focused; Enter
                               and Esc keep the shells; Reset NAME ends them. With 0 panes, Reset… runs directly
                               without a dialog.
  H4  systemd-reload-handover  Under a private transient user systemd unit (--systemd; MANUAL without it),
                               systemctl --user reload executes the handover keeping MainPID, ActiveState active,
                               shell pid and terminal modes; boltty-server@main refuses with
                               "main runs as boltty-server.service".
  H5  handover-keeps-state     Across boltty-cli --instance agents server restart, instance name, Light profile,
                               state_format 10, log setting, driven_from list and window ownership all survive intact.
  H6  state-format-v10         v3 hello reports state_format 10; crates/boltty-core/tests/handover/ holds v1.state
                               through v10.state and --check-state accepts each with "ok N"; version 999 fails with
                               "state version 999 is newer than this build reads (10)"; truncated v10.state fails with
                               "state unreadable: ...".
  H7  keep-shells-off-restart  With keep_shells_on_upgrade = false on main and on agents, server restart exits 1 with
                               the exact --end-shells hint and leaves shells alive; server restart --end-shells ends
                               old shells and starts a fresh server.
  H8  update-server-instance   With both main and agents running, boltty-cli --instance agents update-server (and
                               boltty-cli update-server --instance agents) hands over only agents to the new binary
                               inode and leaves main on its old inode with all shells alive.
  H9  servers-ui-restart       Clicking Restart on agents in Settings > Servers asks no confirmation dialog, shows
                               "Session server restarted (version V). 2 shells kept running." on the card, and keeps
                               agents' server pid and both shell pids unchanged.
  H10 runner-survives-handover On agents (Light, so it logs), `boltty-cli --instance agents run job --new -- sh -c
                               'printf h10-one'` exits 0 printing exactly "h10-one"; after `update-server` (a fresh
                               copy of the server program staged first) exits 0 with the server pid unchanged, `run
                               job -- sh -c 'printf h10-two'` exits 0 printing exactly "h10-two" (a build that lost
                               the session's runner mark exits 2 with "job is a shell session; run needs a runner
                               session (boltty-cli run job --new makes one)"); after `server restart` exits 0 with the
                               pid unchanged, the same for "h10-three". Then within 5 s there is exactly one folder
                               *-job under logs/agents, and its commands.log holds h10-one, h10-two and h10-three.
  H11 window-groups-handover   Server side only, no window process (a window's return after a handover, and the
                               whole windows_list before and after, are the windows gate's WL5). On main, three owner
                               connections each send a v3 hello with "client" win-a, win-b, win-c and "window": "new"
                               and get "window" w1, w2 and w3; one named shell is moved into each group with tab_move;
                               w3 is closed with window_close. After update-server (same server pid):
                               - a new connection's hello with "client": "win-d", "window": "new" gets "window" "w4";
                               - w3's shell runs with the same pid; window_reopen {window: "w3"} replies window "w3",
                                 and a hello with "client": "win-e", "window": "w3" gets "window" "w3"; session_list
                                 {windows: true} still has w3's shell in "w3", and the shell's pid is the same.
                               With --v6-server (a dev.11 boltty-server, state format 6): its server holds two named
                               shells; after update-server to this build (copied over the same path) windows_list
                               has no windows, session_list {windows: true} gives both shells "window" null (loose),
                               and both shell pids are the same. Without --v6-server that part is MANUAL.

Planted faults (BOLTTY_CONTROL_FAULT / BOLTTY_GATE_FAULT), each with the check that must FAIL:
  restart-ends-shells           H1
  restart-falls-back            H2
  reset-without-ask             H3
  reload-not-handover           H4
  handover-drops-profile        H5
  state-format-not-bumped       H6
  restart-ignores-keep-setting  H7
  update-server-ignores-instance H8
  servers-restart-asks-or-ends  H9
  handover-drops-runners        H10
  handover-drops-windows        H11 (and the windows gate's WL5)
  v6-panes-not-loose            H11 (reading a v6 state puts its panes into a window group)

Prints "PASS Hn name", "FAIL Hn name: why" or "MANUAL Hn name: why" per check, then "gate-restart-handover: PASS"
(exit 0) or "gate-restart-handover: FAIL ..." (exit 1). A MANUAL line fails unless --manual-ok.
"""

from __future__ import annotations

import argparse
import base64
import os
import re
import secrets
import shutil
import signal
import struct
import subprocess
import sys
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
SCRIPTS = HERE.parent
for _folder in (HERE, SCRIPTS, SCRIPTS / "window-chrome"):
    if str(_folder) not in sys.path:
        sys.path.insert(0, str(_folder))

from instances_part_b_kit import (
    REPO,
    STATE_FORMAT,
    UNIT_MAIN_REFUSAL,
    Conn,
    Expect,
    InstanceSuite,
    Manual,
    alive,
    error_of,
    exe_inode,
    keep_off_restart_hint,
    light_refusal,
    need,
    parent_of,
    private_dir,
    raw_call,
    reconnect,
    restart_refusal_hint,
    shell_pid,
    shown,
    snapshot_rows,
    stage_fresh_binary,
    take_lock,
    until,
    wait,
)

GATE = "gate-restart-handover"
FAKE_ACP = SCRIPTS / "agent-view" / "fake_acp_agent.py"
COUNTER_CMD = "python3 -u -c 'import time; i=0\nwhile True:\n i+=1; print(f\"C{i}\", flush=True); time.sleep(0.05)'\r"
RESTART_LINE_RE = re.compile(r"^Session server restarted \(version ([^)]+)\)\. (\d+) shells? kept running\.$")

BASE_WINDOW_CFG: dict[str, Any] = {
    "new_window_panes": 1,
    "restore_layout": False,
    "tools_panel": "off",
    "tab_style": "vertical",
    "command_input": "editor",
    "cursor_blink": "off",
    "animations": False,
}


def _counter_numbers(conn: Conn, tab: str) -> list[int]:
    lines: list[str] = []
    offset = 0
    while True:
        page = conn.call(3, "history", tab_id=tab, offset=offset, limit=64)
        got = page.get("lines") or []
        lines += [line if isinstance(line, str) else str(line.get("text", "")) for line in got]
        offset += len(got)
        if not got or not page.get("has_more", len(got) == 64):
            break
    lines += snapshot_rows(conn, tab)
    return [int(m.group(1)) for line in lines if (m := re.fullmatch(r"\s*C(\d+)\s*", line))]


def _check_restart_line(text: str, want_count: int) -> tuple[bool, str]:
    line = text.strip()
    noun = "shell" if want_count == 1 else "shells"
    m = RESTART_LINE_RE.match(line)
    if not m:
        return False, f"unexpected restart line {line!r}"
    got_count = int(m.group(2))
    expected_tail = f"{want_count} {noun} kept running."
    if got_count != want_count or not line.endswith(expected_tail):
        return False, f"got {line!r}, want ending {expected_tail!r}"
    return True, line


def _check_state(exe: Path, sample: Path, fault: str | None = None) -> tuple[int, str, str]:
    env = {"PATH": os.environ.get("PATH", "/usr/bin:/bin"), "HOME": str(sample.parent)}
    if fault:
        env["BOLTTY_CONTROL_FAULT"] = fault
        env["BOLTTY_GATE_FAULT"] = fault
    done = subprocess.run(
        ["sh", "-c", 'exec "$0" --check-state 3<"$1"', str(exe), str(sample)],
        capture_output=True,
        text=True,
        timeout=60,
        check=False,
        env=env,
    )
    return done.returncode, done.stdout.strip(), done.stderr.strip()


# ---------------------------------------------------------------- H1 to H9


def check_h1(suite: InstanceSuite, expect: Expect) -> None:
    instances = [
        {"name": "agents", "profile": "light"},
        {"name": "solo", "profile": "light"},
        {"name": "idle", "profile": "light"},
    ]
    with suite.env(instances=instances) as env:
        _, main_owner, main_pid = env.start_server("main")
        _, ag_owner, ag_pid = env.start_server("agents")
        _, solo_owner, solo_pid = env.start_server("solo")

        main_tabs = [env.open_shell(main_owner, name=f"m{i}") for i in range(3)]
        ag_tabs = [env.open_shell(ag_owner, name=f"a{i}") for i in range(3)]
        solo_tab = env.open_shell(solo_owner, name="s0")

        main_pids = [shell_pid(main_owner, env.home, t) for t in main_tabs]
        ag_pids = [shell_pid(ag_owner, env.home, t) for t in ag_tabs]
        solo_sh_pid = shell_pid(solo_owner, env.home, solo_tab)

        # Start a 50 ms counter in main's first shell so continuity is verified across restart.
        main_owner.call(3, "input", tab_id=main_tabs[0], data=base64.b64encode(COUNTER_CMD.encode()).decode())
        time.sleep(1.0)
        before_max = max(_counter_numbers(main_owner, main_tabs[0]) or [-1])
        need(before_max >= 5, f"counter did not start before restart (max={before_max})")

        # Restart main (3 shells).
        res_main = env.cli("server", "restart")
        expect.equal("main restart exit", res_main.returncode, 0)
        ok_line, msg = _check_restart_line(res_main.stdout, 3)
        expect.that(ok_line, f"main restart stdout: {msg} (stderr: {res_main.stderr.strip()!r})")
        main_owner2 = reconnect(env.sock("main"), "", expect_pid=main_pid, seconds=10.0)
        env.conns.append(main_owner2)
        expect.equal("main server pid kept", int(main_owner2.call(3, "hello")["server_pid"]), main_pid)
        expect.equal("main shell parents", {p: parent_of(p) if alive(p) else None for p in main_pids}, {p: main_pid for p in main_pids})
        time.sleep(1.5)
        main_owner2.call(3, "input", tab_id=main_tabs[0], data=base64.b64encode(b"\x03").decode())
        time.sleep(0.5)
        nums = _counter_numbers(main_owner2, main_tabs[0])
        expect.that(
            bool(nums) and nums == list(range(nums[0], nums[0] + len(nums))) and nums[-1] >= before_max + 10,
            f"counter gap or stopped across restart: before={before_max}, head={nums[:4]}, tail={nums[-4:]}",
        )

        # Restart agents (3 shells).
        res_ag = env.cli("server", "restart", instance="agents")
        expect.equal("agents restart exit", res_ag.returncode, 0)
        ok_ag, msg_ag = _check_restart_line(res_ag.stdout, 3)
        expect.that(ok_ag, f"agents restart stdout: {msg_ag} (stderr: {res_ag.stderr.strip()!r})")
        ag_owner2 = reconnect(env.sock("agents"), "", expect_pid=ag_pid, seconds=10.0)
        env.conns.append(ag_owner2)
        expect.equal("agents server pid kept", int(ag_owner2.call(3, "hello")["server_pid"]), ag_pid)
        expect.equal("agents shells alive", [alive(p) and parent_of(p) == ag_pid for p in ag_pids], [True, True, True])

        # Singular wording on solo (1 shell).
        res_solo = env.cli("server", "restart", instance="solo")
        expect.equal("solo restart exit", res_solo.returncode, 0)
        ok_solo, msg_solo = _check_restart_line(res_solo.stdout, 1)
        expect.that(ok_solo, f"solo restart stdout: {msg_solo}")
        expect.that(alive(solo_sh_pid) and parent_of(solo_sh_pid) == solo_pid, "solo shell did not survive restart")

        # Stopped configured instance: server restart starts a fresh server (exit 0).
        res_idle = env.cli("server", "restart", instance="idle")
        expect.equal("stopped instance restart exit", res_idle.returncode, 0)
        expect.that(wait(lambda: env.sock("idle").exists(), 10.0), "restarting stopped instance idle did not start it")


def check_h2(suite: InstanceSuite, expect: Expect) -> None:
    with suite.env(instances=[{"name": "work", "profile": "full"}]) as env:
        for inst in ("main", "work"):
            _, owner, srv_pid = env.start_server(inst)
            sh_tab = env.open_shell(owner, name="shell-1")
            sh_pid = shell_pid(owner, env.home, sh_tab)
            acp_tab = owner.call(1, "open_tab", rows=24, cols=80, allow_agent=True)["tab_id"]
            argv = [sys.executable, str(FAKE_ACP), "--scenario", "slow", "--log", str(env.work / f"acp-{inst}.log")]
            owner.call(4, "agent_start", tab_id=acp_tab, argv=argv, cwd=str(env.home))
            raw_call(owner, 4, "agent_prompt", tab_id=acp_tab, text="hold")
            time.sleep(0.8)
            look = owner.call(3, "agent_look")
            acp_pid = next((s.get("pid") for s in (look.get("sessions") or []) if s.get("tab_id") == acp_tab), None)
            need(acp_pid is not None and alive(acp_pid), f"{inst}: ACP agent did not start: {look}")

            res = env.cli("server", "restart", instance=None if inst == "main" else inst)
            expect.equal(f"{inst} restart refusal exit", res.returncode, 1)
            expect.that("An agent in Blocks view is running" in res.stderr, f"{inst} stderr missing ACP reason: {res.stderr!r}")
            want_hint = restart_refusal_hint(inst)
            expect.that(want_hint in res.stderr, f"{inst} stderr missing hint {want_hint!r}: {res.stderr!r}")
            expect.that(alive(srv_pid), f"{inst} server pid {srv_pid} ended on refused restart")
            expect.that(alive(sh_pid), f"{inst} shell pid {sh_pid} ended on refused restart")
            expect.that(alive(acp_pid), f"{inst} ACP agent pid {acp_pid} ended on refused restart")


def check_h3(suite: InstanceSuite, expect: Expect) -> None:
    # Part 1: CLI server reset ends shells and restores layout; reset on stopped starts a fresh server.
    with suite.env(
        config={"restore_layout": True},
        instances=[{"name": "agents", "profile": "light"}, {"name": "stopped", "profile": "light"}],
    ) as env:
        _, ag_owner, ag_pid = env.start_server("agents")
        t1 = env.open_shell(ag_owner, name="alpha")
        t2 = env.open_shell(ag_owner, name="beta")
        old_pids = [shell_pid(ag_owner, env.home, t1), shell_pid(ag_owner, env.home, t2)]
        time.sleep(11.0)  # allow periodic layout save before reset

        res = env.cli("server", "reset", instance="agents")
        expect.equal("cli server reset exit", res.returncode, 0)
        expect.that(wait(lambda: not any(alive(p) for p in old_pids), 10.0), f"old shells stayed alive after reset: {old_pids}")
        ag_owner2 = reconnect(env.sock("agents"), "", seconds=10.0)
        env.conns.append(ag_owner2)
        new_pid = int(ag_owner2.call(3, "hello")["server_pid"])
        expect.that(new_pid != ag_pid, f"server pid did not change on reset ({new_pid})")
        restored = wait(
            lambda: sorted(s.get("name", "") for s in ag_owner2.call(3, "session_list").get("sessions", [])) == ["alpha", "beta"],
            10.0,
        )
        expect.that(restored, f"saved layout tabs not restored after reset: {ag_owner2.call(3, 'session_list')}")

        res_stopped = env.cli("server", "reset", instance="stopped")
        expect.equal("cli reset on stopped instance exit", res_stopped.returncode, 0)
        expect.that(wait(lambda: env.sock("stopped").exists(), 10.0), "server reset on stopped instance did not start it")

    # Part 2: Settings > Servers Reset… dialog (with panes -> confirms; with 0 panes -> no dialog).
    with suite.env(
        config=BASE_WINDOW_CFG,
        instances=[{"name": "agents", "profile": "light"}, {"name": "empty", "profile": "light"}],
    ) as env:
        _, ag_owner, _ = env.start_server("agents")
        t1 = env.open_shell(ag_owner, name="alpha")
        t2 = env.open_shell(ag_owner, name="beta")
        ag_pids = [shell_pid(ag_owner, env.home, t1), shell_pid(ag_owner, env.home, t2)]
        _, _, empty_pid = env.start_server("empty")

        win = env.open_window("main")
        win.open_settings("Servers")

        def open_reset_for(name: str) -> None:
            more = need(win.scroll_settings_to_control(f"More for {name}"), f"More button for {name} not found")
            win.click_control(more)
            item = need(wait(lambda: win.control("Reset\u2026", screen="server-menu"), 4.0), f"Reset menu item for {name} missing")
            win.click_control(item)

        # Running server with 2 panes: confirmation dialog with Keep it focused; Enter and Esc keep.
        open_reset_for("agents")
        dlg = need(wait(lambda: win.line_of("server-dialog"), 5.0), "Reset confirmation dialog did not open")
        expect.equal("reset dialog title", dlg.get("title"), "Reset the server agents?")
        expect.that("This ends 2 shells and agents." in str(dlg.get("text") or ""), f"reset dialog body: {dlg.get('text')!r}")
        keep_btn = win.control("Keep it", screen="settings", group="server-dialog")
        go_btn = win.control("Reset agents", screen="settings", group="server-dialog")
        if expect.that(keep_btn is not None and go_btn is not None, "reset dialog buttons missing"):
            assert keep_btn is not None
            expect.equal("Keep it focused on open", wait(lambda: (win.screen("settings") or {}).get("focus") == keep_btn["id"], 1.5), True)

        win.key("Return")
        expect.that(wait(lambda: not shown(win.landmark_lines("server-dialog").get(0)), 4.0), "Enter did not close reset dialog")
        expect.equal("shells alive after Enter", [alive(p) for p in ag_pids], [True, True])

        open_reset_for("agents")
        need(wait(lambda: win.line_of("server-dialog"), 5.0), "reset dialog did not reopen")
        win.key("Escape")
        expect.that(wait(lambda: not shown(win.landmark_lines("server-dialog").get(0)), 4.0), "Esc did not close reset dialog")
        expect.equal("shells alive after Esc", [alive(p) for p in ag_pids], [True, True])

        open_reset_for("agents")
        need(wait(lambda: win.line_of("server-dialog"), 5.0), "reset dialog did not reopen for confirm")
        go_btn2 = need(win.control("Reset agents", screen="settings", group="server-dialog"), "Reset agents button missing")
        win.click_control(go_btn2)
        expect.that(wait(lambda: not any(alive(p) for p in ag_pids), 10.0), f"agents shells still alive after confirming Reset: {ag_pids}")

        # Running server with 0 panes: Reset… runs directly with no dialog.
        open_reset_for("empty")
        time.sleep(0.6)
        expect.that(not shown(win.landmark_lines("server-dialog").get(0)), "Reset… on 0-pane server opened a confirmation dialog")
        expect.that(wait(lambda: not alive(empty_pid), 8.0), "0-pane server did not reset immediately")


def check_h4(suite: InstanceSuite, expect: Expect) -> None:
    if not getattr(suite, "systemd", False):
        raise Manual("needs a user systemd that is not the owner's (--systemd)")

    # Verify boltty-server refuses to run as boltty-server@main.
    with suite.env() as env:
        bad = subprocess.run(
            [str(env.server_bin), "--instance", "main"],
            env={**env.env, "BOLTTY_UNIT": "boltty-server@main.service"},
            capture_output=True,
            text=True,
            timeout=15,
            check=False,
        )
        expect.that(bad.returncode != 0 and UNIT_MAIN_REFUSAL in bad.stderr, f"boltty-server@main refusal: exit {bad.returncode}, stderr {bad.stderr!r}")

    # Transient user unit with ExecStart + ExecReload handover.
    with suite.env(instances=[{"name": "sdgate", "profile": "light"}], own_bin=True) as env:
        unit = f"boltty-gate-inst-{secrets.token_hex(4)}"
        sock = env.sock("sdgate")
        private_dir(sock.parent)
        cmd = [
            "systemd-run",
            "--user",
            f"--unit={unit}",
            "-p",
            "KillMode=process",
            "-p",
            f"ExecReload={env.cli_bin} --instance sdgate update-server",
            f"--setenv=HOME={env.home}",
            f"--setenv=XDG_CONFIG_HOME={env.config_dir}",
            f"--setenv=XDG_DATA_HOME={env.data_dir}",
            f"--setenv=XDG_STATE_HOME={env.state_dir}",
            f"--setenv=XDG_CACHE_HOME={env.cache_dir}",
            f"--setenv=XDG_RUNTIME_DIR={env.runtime_dir}",
            f"--setenv=PATH={env.env['PATH']}",
        ]
        if suite.fault:
            cmd.append(f"--setenv=BOLTTY_CONTROL_FAULT={suite.fault}")
        cmd += ["--", str(env.server_bin), "--instance", "sdgate"]
        started = subprocess.run(cmd, capture_output=True, text=True, check=False)
        need(started.returncode == 0, f"systemd-run failed: {started.stderr.strip()}")
        try:
            until(lambda: Path(str(sock) + ".owner").exists(), "systemd unit server socket", 20.0)

            def show(prop: str) -> str:
                return subprocess.run(
                    ["systemctl", "--user", "show", "-p", prop, "--value", unit],
                    capture_output=True,
                    text=True,
                    check=False,
                ).stdout.strip()

            main_pid = int(show("MainPID"))
            conn = env.owner_conn("sdgate")
            tab = conn.call(1, "open_tab", rows=24, cols=80, allow_agent=False)["tab_id"]
            conn.call(1, "run", tab_id=tab, argv=["sh", "-c", "printf '\\033[?1h\\033[?2004h'; exec sleep 600"], cwd="/")

            def modes(c: Conn) -> tuple[Any, Any]:
                snap = c.call(3, "snapshot", tab_id=tab)["snapshot"]
                return snap.get("app_cursor"), snap.get("modes")

            until(lambda: modes(conn)[0] is True, "pane set app_cursor + bracketed paste", 10.0)
            before_modes = modes(conn)

            stage_fresh_binary(env.server_bin)
            reloaded = subprocess.run(["systemctl", "--user", "reload", unit], capture_output=True, text=True, check=False)
            expect.equal("systemctl reload exit", reloaded.returncode, 0)
            conn2 = reconnect(sock, "", expect_pid=main_pid, seconds=10.0)
            env.conns.append(conn2)
            expect.equal("MainPID unchanged after reload", int(show("MainPID")), main_pid)
            expect.equal("ActiveState after reload", show("ActiveState"), "active")
            expect.equal("terminal modes preserved", modes(conn2), before_modes)
        finally:
            subprocess.run(["systemctl", "--user", "stop", unit], capture_output=True, check=False)
            subprocess.run(["systemctl", "--user", "reset-failed", unit], capture_output=True, check=False)
        gone = subprocess.run(["systemctl", "--user", "status", unit], capture_output=True, check=False)
        expect.equal("transient unit gone after stop (exit 4)", gone.returncode, 4)


def check_h5(suite: InstanceSuite, expect: Expect) -> None:
    refusal = light_refusal("agents")
    with suite.env(
        instances=[
            {
                "name": "agents",
                "profile": "light",
                "log": "commands_and_output",
                "driven_from": ["main"],
            }
        ]
    ) as env:
        _, main_owner, _ = env.start_server("main")
        _, ag_owner, ag_pid = env.start_server("agents")
        t1 = env.open_shell(ag_owner, name="work-1")
        t2 = env.open_shell(ag_owner, name="work-2")
        ag_pids = [shell_pid(ag_owner, env.home, t1), shell_pid(ag_owner, env.home, t2)]
        main_tab = env.open_shell(main_owner, name="driver")
        windows_before = raw_call(ag_owner, 3, "windows_list").get("result")

        res = env.cli("server", "restart", instance="agents")
        expect.equal("agents restart exit", res.returncode, 0)

        ag_owner2 = reconnect(env.sock("agents"), "", expect_pid=ag_pid, seconds=10.0)
        env.conns.append(ag_owner2)
        hello = ag_owner2.call(3, "hello")
        expect.equal("instance after handover", hello.get("instance"), "agents")
        expect.equal("profile after handover", hello.get("profile"), "light")
        expect.equal("state_format after handover", hello.get("state_format"), STATE_FORMAT)
        expect.equal("shells alive after handover", [alive(p) for p in ag_pids], [True, True])

        agent = env.agent_conn("agents")
        expect.equal("Light refusal after handover", error_of(raw_call(agent, 1, "list_tabs")), ("permission_denied", refusal))

        # Logging continues writing to logs/agents/ after handover.
        marker = f"HANDOVER-LOG-{secrets.token_hex(4)}"
        ag_owner2.call(3, "input", tab_id=t1, data=base64.b64encode(f"echo {marker}\r".encode()).decode())
        logs_root = env.logs_folder("agents")
        expect.that(
            wait(
                lambda: logs_root.is_dir()
                and any(marker in p.read_text(encoding="utf-8", errors="replace") for p in logs_root.rglob("*.log")),
                6.0,
            ),
            f"post-handover output {marker!r} did not appear under {logs_root}",
        )

        # driven_from survives handover: a pane in main can still list/drive sessions in agents.
        drive_out = env.home / "drive-h5.out"
        drive_out.unlink(missing_ok=True)
        main_owner.call(
            3,
            "input",
            tab_id=main_tab,
            data=base64.b64encode(f"{env.cli_bin} --instance agents ls > {drive_out} 2>&1; echo RC=$? >> {drive_out}\r".encode()).decode(),
        )
        expect.that(
            wait(lambda: drive_out.exists() and "RC=0" in drive_out.read_text(encoding="utf-8"), 6.0),
            f"main pane could not drive agents after handover: {drive_out.read_text(encoding='utf-8') if drive_out.exists() else '<no file>'}",
        )
        if windows_before is not None:
            expect.equal("windows_list preserved", raw_call(ag_owner2, 3, "windows_list").get("result"), windows_before)


def check_h6(suite: InstanceSuite, expect: Expect) -> None:
    samples_dir: Path = getattr(suite, "samples", REPO / "crates/boltty-core/tests/handover")
    with suite.env() as env:
        _, owner, _ = env.start_server("main")
        hello = owner.call(3, "hello")
        expect.equal("v3 hello state_format", hello.get("state_format"), STATE_FORMAT)

        samples = sorted(samples_dir.glob("*.state")) if samples_dir.is_dir() else []
        need(samples, f"no saved state samples in {samples_dir}")
        versions: list[int] = []
        for sample in samples:
            data = sample.read_bytes()
            expect.that(data[:8] == b"BOLTTYHS", f"{sample.name} missing BOLTTYHS header")
            ver = struct.unpack("<I", data[8:12])[0]
            versions.append(ver)
            code, out, err = _check_state(env.server_bin, sample, suite.fault)
            expect.equal(f"--check-state {sample.name}", (code, out), (0, f"ok {ver}"))
            if code != 0:
                expect.that(False, f"{sample.name} stderr: {err}")

        expect.equal("versions covered", sorted(versions), list(range(1, STATE_FORMAT + 1)))
        newest_sample = samples_dir / f"v{STATE_FORMAT}.state"
        if expect.that(newest_sample.is_file(), f"missing {newest_sample.name} sample"):
            newest = newest_sample.read_bytes()
            newer = env.work / "newer.state"
            newer.write_bytes(newest[:8] + struct.pack("<I", 999) + newest[12:])
            code, _, err = _check_state(env.server_bin, newer, suite.fault)
            expect.equal("version 999", (code, err), (1, f"state version 999 is newer than this build reads ({STATE_FORMAT})"))
            cut = env.work / "cut.state"
            cut.write_bytes(newest[: len(newest) // 2])
            code, _, err = _check_state(env.server_bin, cut, suite.fault)
            expect.that(code == 1 and err.startswith("state unreadable: "), f"truncated v{STATE_FORMAT}.state: exit {code}, stderr {err!r}")


def check_h7(suite: InstanceSuite, expect: Expect) -> None:
    with suite.env(
        config={"keep_shells_on_upgrade": False},
        instances=[{"name": "agents", "profile": "light"}],
    ) as env:
        for inst in ("main", "agents"):
            _, owner, srv_pid = env.start_server(inst)
            t1 = env.open_shell(owner, name="s1")
            t2 = env.open_shell(owner, name="s2")
            pids = [shell_pid(owner, env.home, t1), shell_pid(owner, env.home, t2)]
            flag = None if inst == "main" else inst

            refused = env.cli("server", "restart", instance=flag)
            expect.equal(f"{inst} restart without --end-shells exit", refused.returncode, 1)
            hint = keep_off_restart_hint(inst)
            expect.that(hint in refused.stderr, f"{inst} stderr missing {hint!r}: {refused.stderr!r}")
            expect.that(alive(srv_pid) and all(alive(p) for p in pids), f"{inst} ended shells or server without --end-shells")

            forced = env.cli("server", "restart", "--end-shells", instance=flag)
            expect.equal(f"{inst} restart --end-shells exit", forced.returncode, 0)
            expect.that(wait(lambda pids=pids: not any(alive(p) for p in pids), 10.0), f"{inst} old shells stayed alive with --end-shells")
            owner2 = reconnect(env.sock(inst), "", seconds=10.0)
            env.conns.append(owner2)
            expect.that(int(owner2.call(3, "hello")["server_pid"]) > 0, f"{inst} fresh server did not come up")


def check_h8(suite: InstanceSuite, expect: Expect) -> None:
    with suite.env(instances=[{"name": "agents", "profile": "light"}], own_bin=True) as env:
        _, main_owner, main_pid = env.start_server("main")
        _, ag_owner, ag_pid = env.start_server("agents")
        main_sh = [shell_pid(main_owner, env.home, env.open_shell(main_owner)) for _ in range(2)]
        ag_sh = [shell_pid(ag_owner, env.home, env.open_shell(ag_owner)) for _ in range(2)]

        old_main_ino = exe_inode(main_pid)
        new_ino = stage_fresh_binary(env.server_bin)

        # --instance before subcommand.
        res1 = env.cli("update-server", instance="agents")
        expect.equal("--instance agents update-server exit", res1.returncode, 0)
        expect.equal("agents inode updated", wait(lambda: exe_inode(ag_pid) == new_ino, 8.0), True)
        expect.equal("main inode untouched", exe_inode(main_pid), old_main_ino)
        expect.equal("agents shells alive", [alive(p) for p in ag_sh], [True, True])
        expect.equal("main shells alive", [alive(p) for p in main_sh], [True, True])

        # --instance after subcommand.
        new_ino2 = stage_fresh_binary(env.server_bin)
        res2 = env.cli("update-server", "--instance", "agents")
        expect.equal("update-server --instance agents exit", res2.returncode, 0)
        expect.equal("agents inode updated second time", wait(lambda: exe_inode(ag_pid) == new_ino2, 8.0), True)
        expect.equal("main inode still untouched", exe_inode(main_pid), old_main_ino)


def check_h9(suite: InstanceSuite, expect: Expect) -> None:
    with suite.env(
        config=BASE_WINDOW_CFG,
        instances=[{"name": "agents", "profile": "light"}],
    ) as env:
        _, ag_owner, ag_pid = env.start_server("agents")
        t1 = env.open_shell(ag_owner, name="sh1")
        t2 = env.open_shell(ag_owner, name="sh2")
        ag_pids = [shell_pid(ag_owner, env.home, t1), shell_pid(ag_owner, env.home, t2)]

        win = env.open_window("main")
        win.open_settings("Servers")
        restart_btn = need(
            wait(lambda: win.scroll_settings_to_control("Restart", group="instance-card:agents"), 6.0),
            "agents card Restart button not found",
        )
        win.click_control(restart_btn)
        time.sleep(0.5)
        expect.that(not shown(win.landmark_lines("server-dialog").get(0)), "Restart button opened a confirmation dialog")

        def card_note() -> str:
            for line in win.lines_of("server-card-note"):
                if line.get("instance") == "agents":
                    return str(line.get("text") or "")
            return ""

        note_text = wait(lambda: card_note() if "restarted" in card_note().lower() else "", 8.0)
        ok_note, msg = _check_restart_line(note_text, 2)
        expect.that(ok_note, f"agents card restart note: {msg}")
        ag_owner2 = reconnect(env.sock("agents"), "", expect_pid=ag_pid, seconds=10.0)
        env.conns.append(ag_owner2)
        expect.equal("agents server pid unchanged", int(ag_owner2.call(3, "hello")["server_pid"]), ag_pid)
        expect.equal("agents shells alive after UI Restart", [alive(p) and parent_of(p) == ag_pid for p in ag_pids], [True, True])


def check_h10(suite: InstanceSuite, expect: Expect) -> None:
    with suite.env(instances=[{"name": "agents", "profile": "light"}], own_bin=True) as env:
        _, _, ag_pid = env.start_server("agents")

        def run_job(word: str, *new: str) -> None:
            done = env.cli("run", "job", *new, "--", "sh", "-c", f"printf h10-{word}", instance="agents")
            expect.equal(f"run {word}", (done.returncode, done.stdout, done.stderr.strip()), (0, f"h10-{word}", ""))

        def server_pid() -> int:
            conn = reconnect(env.sock("agents"), "", seconds=10.0)
            env.conns.append(conn)
            return int(conn.call(3, "hello")["server_pid"])

        run_job("one", "--new")
        new_ino = stage_fresh_binary(env.server_bin)
        update = env.cli("update-server", instance="agents")
        expect.equal("update-server exit", update.returncode, 0)
        expect.equal("the new program runs", wait(lambda: exe_inode(ag_pid) == new_ino, 8.0), True)
        expect.equal("server pid after update-server", server_pid(), ag_pid)
        run_job("two")
        restart = env.cli("server", "restart", instance="agents")
        expect.equal("server restart exit", restart.returncode, 0)
        expect.equal("server pid after restart", server_pid(), ag_pid)
        run_job("three")

        def logged() -> tuple[list[str], str]:
            folders = sorted(env.logs_folder("agents").glob("*-job"))
            text = "".join(
                (folder / "commands.log").read_text(errors="replace")
                for folder in folders
                if (folder / "commands.log").is_file()
            )
            return [folder.name for folder in folders], text

        words = ("h10-one", "h10-two", "h10-three")
        wait(lambda: all(word in logged()[1] for word in words), 5.0)
        folders, text = logged()
        expect.equal("job log folders", len(folders), 1)
        expect.equal("logged runs", [word in text for word in words], [True, True, True])


def _hello_window(env: Any, client: str, window: str) -> tuple[Conn, Any]:
    """A new owner connection that names itself `client` and asks for window group `window`; (conn, reply)."""
    conn = env.owner_conn("main")
    reply = raw_call(conn, 3, "hello", client=client, window=window)
    return conn, reply


def _windows_of(conn: Conn) -> dict[str, Any]:
    """{tab name: its window id or None} from session_list {windows: true}."""
    sessions = conn.call(3, "session_list", windows=True).get("sessions", [])
    return {s.get("name"): s.get("window") for s in sessions}


def check_h11(suite: InstanceSuite, expect: Expect) -> None:
    with suite.env(own_bin=True) as env:
        _, owner, srv_pid = env.start_server("main")
        shells: dict[str, str] = {}
        holders: list[Conn] = []
        for letter, want in (("a", "w1"), ("b", "w2"), ("c", "w3")):
            conn, reply = _hello_window(env, f"win-{letter}", "new")
            holders.append(conn)
            expect.equal(f"win-{letter} hello window", (reply.get("result") or {}).get("window"), want)
            tab = env.open_shell(owner, name=f"h11-{letter}")
            moved = raw_call(owner, 3, "tab_move", tab_id=tab, window=want)
            expect.equal(f"tab_move h11-{letter}", (moved.get("result") or {}).get("window"), want)
            shells[letter] = shell_pid(owner, env.home, tab)
        closed = raw_call(owner, 3, "window_close", window="w3")
        expect.equal("window_close w3", (closed.get("result") or {}).get("state"), "closed")

        stage_fresh_binary(env.server_bin)
        update = env.cli("update-server")
        expect.equal("update-server exit", update.returncode, 0)
        owner2 = reconnect(env.sock("main"), "", seconds=10.0)
        env.conns.append(owner2)
        expect.equal("server pid after update-server", int(owner2.call(3, "hello")["server_pid"]), srv_pid)

        conn_d, reply_d = _hello_window(env, "win-d", "new")
        env.conns.append(conn_d)
        expect.equal("the next window group's id", (reply_d.get("result") or {}).get("window"), "w4")

        expect.that(alive(int(shells["c"])), f"w3's shell {shells['c']} ended in the handover")
        reopened = raw_call(owner2, 3, "window_reopen", window="w3")
        expect.equal("window_reopen w3", (reopened.get("result") or {}).get("window"), "w3")
        conn_e, reply_e = _hello_window(env, "win-e", "w3")
        env.conns.append(conn_e)
        expect.equal("win-e takes w3", (reply_e.get("result") or {}).get("window"), "w3")
        expect.equal("h11-c's window", _windows_of(owner2).get("h11-c"), "w3")
        expect.equal("h11-c's shell pid", shell_pid(owner2, env.home, _tab_named(owner2, "h11-c")), shells["c"])

    v6 = getattr(suite, "v6_server", None)
    if v6 is None:
        raise Manual("the v6 read-in needs --v6-server (a boltty-server that writes state format 6)")
    with suite.env(own_bin=True) as env:
        new_build = env.server_bin.with_name(".h11-new")
        shutil.copy2(env.server_bin, new_build)
        shutil.copy2(v6, env.server_bin)
        _, owner, srv_pid = env.start_server("main")
        expect.equal("the v6 server's state_format", owner.call(3, "hello").get("state_format"), 6)
        pids = {}
        for name in ("h11-v6-a", "h11-v6-b"):
            tab = env.open_shell(owner, name=name)
            pids[name] = shell_pid(owner, env.home, tab)
        os.replace(new_build, env.server_bin)
        update = env.cli("update-server")
        expect.equal("update-server from v6 exit", update.returncode, 0)
        owner2 = reconnect(env.sock("main"), "", seconds=10.0)
        env.conns.append(owner2)
        hello = owner2.call(3, "hello")
        expect.equal("pid and state_format after the v6 read-in", (int(hello["server_pid"]), hello.get("state_format")),
                     (srv_pid, STATE_FORMAT))
        expect.equal("windows after the v6 read-in", owner2.call(3, "windows_list").get("windows"), [])
        windows = _windows_of(owner2)
        expect.equal("v6 shells' windows", [windows.get(name, "missing") for name in pids], [None, None])
        expect.equal(
            "v6 shells' pids",
            [shell_pid(owner2, env.home, _tab_named(owner2, name)) for name in pids],
            list(pids.values()),
        )


def _tab_named(conn: Conn, name: str) -> str:
    """The tab id of the session called `name`."""
    tabs = [str(s["tab_id"]) for s in conn.call(3, "session_list").get("sessions", []) if s.get("name") == name]
    return str(need(tabs and tabs[0], f"no session named {name}"))


# ---------------------------------------------------------------- runner


CHECKS: dict[str, tuple[str, Callable[[InstanceSuite, Expect], None]]] = {
    "H1": ("restart-keeps-shells", check_h1),
    "H2": ("restart-refusal", check_h2),
    "H3": ("server-reset-and-confirm", check_h3),
    "H4": ("systemd-reload-handover", check_h4),
    "H5": ("handover-keeps-state", check_h5),
    "H6": ("state-format-v10", check_h6),
    "H7": ("keep-shells-off-restart", check_h7),
    "H8": ("update-server-instance", check_h8),
    "H9": ("servers-ui-restart", check_h9),
    "H10": ("runner-survives-handover", check_h10),
    "H11": ("window-groups-handover", check_h11),
}

FAULTS: dict[str, list[str]] = {
    "restart-ends-shells": ["H1"],
    "restart-falls-back": ["H2"],
    "reset-without-ask": ["H3"],
    "reload-not-handover": ["H4"],
    "handover-drops-profile": ["H5"],
    "state-format-not-bumped": ["H6"],
    "restart-ignores-keep-setting": ["H7"],
    "update-server-ignores-instance": ["H8"],
    "servers-restart-asks-or-ends": ["H9"],
    "handover-drops-runners": ["H10"],
    "handover-drops-windows": ["H11"],
    "v6-panes-not-loose": ["H11"],
}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--app", default=os.environ.get("BOLTTY_BIN") or str(REPO / "target/release/boltty"))
    parser.add_argument("--server", help="session server binary (defaults to sibling boltty-server)")
    parser.add_argument("--cli", help="CLI binary (defaults to sibling boltty-cli)")
    parser.add_argument("--samples", help="folder of saved handover state samples (H6)")
    parser.add_argument("--v6-server", help="a boltty-server that writes state format 6, e.g. dev.11's (H11)")
    parser.add_argument("--fault", choices=sorted(FAULTS))
    parser.add_argument("--only", help="comma-separated check numbers, e.g. H1,H6")
    parser.add_argument("--systemd", action="store_true", help="run H4 under a transient user systemd unit")
    parser.add_argument("--manual-ok", action="store_true", help="a MANUAL line does not fail the run")
    parser.add_argument("--keep", action="store_true")
    args = parser.parse_args()

    wanted = args.only.split(",") if args.only else list(CHECKS)
    if unknown := [n for n in wanted if n not in CHECKS]:
        parser.error(f"unknown checks: {unknown}")

    take_lock(Path(__file__).resolve(), sys.argv[1:])
    app = Path(args.app).resolve()
    server = Path(args.server).resolve() if args.server else None
    cli = Path(args.cli).resolve() if args.cli else None
    for label, path in (("window", app), ("server", server), ("cli", cli)):
        if path is not None and not path.is_file():
            print(f"{GATE}: FAIL no {label} binary at {path}")
            return 1

    suite = InstanceSuite(GATE, "BOLTTY_HANDOVER_WORK", "restart-handover", app, server, cli, args.fault, args.keep)
    suite.systemd = args.systemd
    suite.samples = Path(args.samples).resolve() if args.samples else REPO / "crates/boltty-core/tests/handover"
    suite.v6_server = Path(args.v6_server).resolve() if args.v6_server else None
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))
    for number in wanted:
        name, check = CHECKS[number]
        suite.run(number, name, check)
    return suite.finish(manual_ok=args.manual_ok)


if __name__ == "__main__":
    sys.exit(main())
