#!/usr/bin/env python3
"""Server-side gate for multi-window tab ownership in Boltty.

Usage: gate_windows_server.py [--app PATH] [--server PATH] [--cli PATH] [--old-server PATH]
                              [--fault NAME] [--only W0,W2,...] [--keep] [--manual-ok]

Every check runs against private servers, sockets, HOME and XDG folders under a private work folder
(scripts/gate_work.py) and never connects to the user's own session server.

Checks (expected values fixed before any implementation; each prints "PASS ID name", "FAIL ID name: why"
or "SKIP ID name: why"):

Setup:
  W0   setup               hello without window returns window_groups=true and no window field; hello with
                           window="new" returns window="w1".

Core server model, compatibility, restore and grace:
  W2   merge-slots         A [a1, a2] and B [b1, b2]: B reorders to [b2, b1] while A adds a3 and splits a1;
                           zero conflicts; global order keeps A's slots and B's slots separate.
  W10  legacy-parity       session_list without windows=true, unwindowed workspace_get and v1 list_tabs return
                           all tabs in global order with no extra keys; session_list {windows:true} adds window;
                           boltty-cli windows [--json] matches windows_list and aligned text format.
  W11  restore-reboot      SIGKILL reboot with open A (a1 split, a2), open B (b1 scrollback), closed C (c1 with
                           restore_programs sleep 3001): windows_list restores A open, B open, C closed; under
                           restore_when=connect, sleep 3001 stays unstarted while A connects and starts only
                           after C is reopened.
  W12  state-forward       2.5 state.json has no extra keys inside groups[i]; a pinned 2.4 server reads it and
                           restores all tabs ignoring top-level windows metadata.
  W13  grace-reclaim       Client 1 drops socket without closing; at 2 s Client 2 naming w1 gets conflict
                           "window w1 is open in another window"; at 5 s Client 1 reclaims w1; after 11 s drop
                           w1 transitions to closed (shell alive) and Client 2 can open it.
  W17  titles-server       windows_list titles of one-tab windows made with no window process (contract 1.4):
                           a tab named other-name in repository repo-x gives "repo-x", a second window there
                           "repo-x 2", a tab named named-tab outside any repository "named-tab", an unnamed tab in
                           folder plain-folder "plain-folder"; never a tab id.

Bad input and access control:
  WB1  unknown-fields      Unknown field "extra" on windows_list, tab_move, windows_merge, window_reopen,
                           window_end, hello {window}, session_list {windows}: invalid_request naming "extra".
  WB2  bad-window-ids      Empty, 65-char, space, NUL, ESC, U+202E, "../w1", non-ASCII ids on RPC and CLI:
                           invalid_request / exit 2, single "boltty-cli: " stderr line, no state change.
  WB3  illegal-targets     tab_move to closed/unknown window or unknown/other-instance tab; windows_merge into
                           closed/unknown window; window_end on open window; window_reopen on open/unknown;
                           boltty-cli new --window <closed>: all refused, state byte-identical.
  WB4  access-control      Pane program, setsid child with .owner, v4 agent and driven_from driver calling
                           windows_* / tab_move / boltty-cli windows: permission_denied / exit 1; unfocused pane
                           session_switch refused with "only the focused pane may switch its window".
  WB5  bad-workspace-set   Windowed workspace_set with another window's pane, missing own pane, duplicate pane,
                           out-of-range active or stale revision: invalid_request or conflict, zero changes.
  WB6  corrupt-state       state.json with unknown pane id or duplicate pane in windows: server recovers all
                           valid tabs without crashing; truncated state.json starts fresh with restore notice.
  WB7  cli-bad-args        boltty-cli windows move (missing args), windows bogus, windows end (missing id):
                           exit 2 with "boltty-cli: " stderr line and zero state change.
  WB8  gone-window         B's group is removed (its one tab moved to A) while B's client stays connected:
                           B's workspace_get is the empty view {groups: [], window_gone: true}, never every tab;
                           its workspace_set of the whole workspace and a new hello naming B both get not_found
                           "window <B> is gone", and A keeps its tabs.
  WB9  drag-token          tab_drag_token {tab_id} (owner) gives {token: 32 lowercase hex, instance: the first 16
                           hex of sha256 of the socket path, expires_in: 30}. tab_move with a token: refused
                           (permission_denied, tab unmoved) from a pane program (v3; v4, which has no tab_move,
                           permission_denied or unknown_operation) even with a valid
                           token, with another tab's token, with a spent token, and after the token's lifetime
                           (BOLTTY_GATE_DRAG_TOKEN_MS=800, used at 2 s); the owner with a valid token moves the tab.

Limits:
  WB10 show-here-reply      two windows, a1 and a2 in one, b1 in the other; a2 detached from the first one's client: its
                            session_show {tab_id: a2} answers with that window's two groups only, a2 the active one, and
                            the revision its workspace_get gives right after
  WL1  many-open           16 open windows x 4 tabs (64 tabs): 0 connection errors, windows_list returns 16
                           within 1 s; windows_merge into w1 merges all 64 in most-recently-used order, 64 pids
                           alive, 1 open window and 0 closed left.
  WL2  many-closed         20 closed windows x 2 tabs (40 tabs) + 1 open window: boltty-cli windows --json lists
                           all 21 within 1 s, closed ordered newest first (w20..w1), reopening w1 restores its 2
                           tabs and pids.
  WL3  close-mid-move      10 rounds racing tab_move(a_i, B) against closing B: every round leaves a_i alive in
                           exactly one group (A or closed B), zero orphans or duplicates.
  WL4  abandoned-new       tab_move(a2, "new") with no client ever claiming w_new: after 10 s grace w_new
                           transitions to closed, a2's pid stays alive, and w_new can be reopened.
  WL5  handover-closed     server restart (handover) with open A and closed B (b1 counting every 100 ms) and C:
                           same server pid, identical windows_list, all shell pids kept, no counter gap, B and C
                           stay closed and reopen cleanly.
  WL6  last-tab-cleanup    Moving sole tab out of B removes B (not kept closed); exiting sole shell in open C
                           removes C; killing all shells in closed D removes D automatically while A stays up.

Concurrency and races:
  WR1  concurrent-set      A and B run 20 barrier-synchronized workspace_set reorders simultaneously: 40/40 ok,
                           0 conflicts, global slots preserved.
  WR2  same-window-race    Two connections on w1 submit workspace_set with same revision at a barrier: exactly
                           one succeeds, the other gets conflict "workspace revision changed".
  WR3  concurrent-move     10 rounds racing tab_move(a_i, B) and tab_move(a_i, C) at a barrier: disjoint
                           partition invariant holds every round (a_i in exactly one group, pid alive).
  WR4  simultaneous-merge  5 rounds racing windows_merge(into=A) and windows_merge(into=B) at a barrier:
                           exactly one wins holding all tabs, loser gets error, 0 lost tabs or pids.
  WR5  reopen-race         Two clients race hello {window: w_closed} (and window_reopen) at a barrier: exactly
                           one succeeds, the other gets conflict "window <id> is open in another window".
  WR6  end-vs-reopen       10 rounds racing window_end(w_closed) and window_reopen(w_closed) at a barrier:
                           strictly either reopen wins (end refused, all shells alive) or end wins (all shells
                           ended, group gone, reopen not_found).

Planted faults (BOLTTY_CONTROL_FAULT, control-faults build):
  window-groups-disabled W0           merge-reorders W2               old-call-filtered W10
  restore-forgets-windows W11         windows-inside-groups W12       window-steals-group W13
  grace-never-closes W13              window-ops-unchecked WB1 WB3    window-id-unchecked WB2
  non-owner-window-op WB4             unfocused-pane-moves-tab WB4    workspace-set-crosses-window WB5
  corrupt-windows-panics WB6          cli-windows-no-usage-check WB7  windows-limit-low WL1
  closed-list-truncated WL2           move-orphans-on-close WL3       new-window-stuck-open WL4
  handover-drops-windows WL5          last-tab-keeps-empty-window WL6 revision-stays-global WR1
  per-window-revision-unchecked WR2   move-non-atomic WR3             merge-deadlocks-or-loses WR4
  reopen-race-double-claim WR5        end-races-with-reopen WR6       window-title-tab-id W17
  gone-window-sees-all WB8            drag-token-reusable WB9         drag-token-any-tab WB9
  drag-token-no-expiry WB9            drag-token-grants-pane WB9

Prints "<gate>: PASS" (exit 0) or "<gate>: FAIL ..." (exit 1) last.
"""

from __future__ import annotations

import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import threading
import time
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

from windows_kit import (
    Fail,
    RawConn,
    SkipCheck,
    Suite,
    WindowServer,
    error_of,
    make_parser,
    need,
    proc_alive,
    until,
    wait,
)

ORDER = (
    "W0",
    "W2",
    "W10",
    "W11",
    "W12",
    "W13",
    "W17",
    "WB1",
    "WB2",
    "WB3",
    "WB4",
    "WB5",
    "WB6",
    "WB7",
    "WB8",
    "WB9",
    "WB10",
    "WL1",
    "WL2",
    "WL3",
    "WL4",
    "WL5",
    "WL6",
    "WR1",
    "WR2",
    "WR3",
    "WR4",
    "WR5",
    "WR6",
)

NAMES = {
    "W0": "setup",
    "W2": "merge-slots",
    "W10": "legacy-parity",
    "W11": "restore-reboot",
    "W12": "state-forward",
    "W13": "grace-reclaim",
    "W17": "titles-server",
    "WB1": "unknown-fields",
    "WB2": "bad-window-ids",
    "WB3": "illegal-targets",
    "WB4": "access-control",
    "WB5": "bad-workspace-set",
    "WB6": "corrupt-state",
    "WB7": "cli-bad-args",
    "WB8": "gone-window",
    "WB9": "drag-token",
    "WB10": "show-here-reply",
    "WL1": "many-open",
    "WL2": "many-closed",
    "WL3": "close-mid-move",
    "WL4": "abandoned-new",
    "WL5": "handover-closed",
    "WL6": "last-tab-cleanup",
    "WR1": "concurrent-set",
    "WR2": "same-window-race",
    "WR3": "concurrent-move",
    "WR4": "simultaneous-merge",
    "WR5": "reopen-race",
    "WR6": "end-vs-reopen",
}

FAULTS: dict[str, tuple[str, ...]] = {
    "window-groups-disabled": ("W0",),
    "merge-reorders": ("W2",),
    "old-call-filtered": ("W10",),
    "restore-forgets-windows": ("W11",),
    "windows-inside-groups": ("W12",),
    "window-steals-group": ("W13",),
    "grace-never-closes": ("W13",),
    "window-title-tab-id": ("W17",),
    "window-ops-unchecked": ("WB1", "WB3"),
    "window-id-unchecked": ("WB2",),
    "non-owner-window-op": ("WB4",),
    "unfocused-pane-moves-tab": ("WB4",),
    "workspace-set-crosses-window": ("WB5",),
    "corrupt-windows-panics": ("WB6",),
    "cli-windows-no-usage-check": ("WB7",),
    "gone-window-sees-all": ("WB8",),
    "drag-token-reusable": ("WB9",),
    "drag-token-any-tab": ("WB9",),
    "drag-token-no-expiry": ("WB9",),
    "drag-token-grants-pane": ("WB9",),
    "show-here-shows-all": ("WB10",),
    "windows-limit-low": ("WL1",),
    "closed-list-truncated": ("WL2",),
    "move-orphans-on-close": ("WL3",),
    "new-window-stuck-open": ("WL4",),
    "handover-drops-windows": ("WL5",),
    "last-tab-keeps-empty-window": ("WL6",),
    "revision-stays-global": ("WR1",),
    "per-window-revision-unchecked": ("WR2",),
    "move-non-atomic": ("WR3",),
    "merge-deadlocks-or-loses": ("WR4",),
    "reopen-race-double-claim": ("WR5",),
    "end-races-with-reopen": ("WR6",),
}


def group_names(workspace: dict[str, Any]) -> list[str]:
    return [str(g.get("name") or g.get("focus")) for g in workspace.get("groups", [])]


def group_panes(workspace: dict[str, Any]) -> list[str]:
    return [str(g["focus"]) for g in workspace.get("groups", [])]


def close_window_group(conn: RawConn, wid: str) -> None:
    """Marks window `wid` closed cleanly via window_close and closes its socket."""
    reply = conn.exchange(3, "window_close", window=wid)
    err = error_of(reply)
    if err is not None:
        raise Fail(f"window_close {wid} failed: {err[0]}: {err[1]}")
    conn.close()


def windows_by_id(server: WindowServer) -> dict[str, dict[str, Any]]:
    assert server.owner is not None
    listed = server.owner.call(3, "windows_list")["windows"]
    return {str(w["id"]): w for w in listed}


def assert_disjoint_partition(server: WindowServer, expected_tabs: set[str]) -> dict[str, dict[str, Any]]:
    by_id = windows_by_id(server)
    seen: list[str] = []
    for win in by_id.values():
        seen.extend(str(t) for t in win.get("tabs", []))
    need(len(seen) == len(set(seen)), f"duplicate tab across windows: {seen}")
    need(set(seen) == expected_tabs, f"tab partition mismatch: got {sorted(seen)}, want {sorted(expected_tabs)}")
    return by_id


def spawn_server(suite: Suite, check_id: str, config: dict[str, Any] | None = None, **kwargs: Any) -> WindowServer:
    return WindowServer(
        suite.server,
        suite.cli,
        suite.check_folder(check_id),
        fault=suite.args.fault,
        config=config,
        **kwargs,
    )


# ------------------------------------------------------------------ Setup & core checks


def check_w0(suite: Suite) -> None:
    srv = spawn_server(suite, "W0")
    try:
        assert srv.owner is not None
        hello = srv.owner.call(3, "hello")
        need(hello.get("window_groups") is True, f"hello missing window_groups=true: {hello}")
        need("window" not in hello, f"unwindowed hello unexpectedly returned window: {hello}")
        conn, wid = srv.open_window("w0-client", "new")
        need(wid == "w1", f"first window id was {wid!r}, expected 'w1'")
        conn.close()
    finally:
        srv.close()


def check_w2(suite: Suite) -> None:
    srv = spawn_server(suite, "W2")
    try:
        srv.require_window_groups()
        assert srv.owner is not None
        ca, _wa = srv.open_window("win-a", "new")
        cb, _wb = srv.open_window("win-b", "new")
        a1 = srv.open_tab(ca, name="a1")
        a2 = srv.open_tab(ca, name="a2")
        b1 = srv.open_tab(cb, name="b1")
        b2 = srv.open_tab(cb, name="b2")

        ws_global = srv.owner.call(3, "workspace_get")
        need(group_names(ws_global) == ["a1", "a2", "b1", "b2"], f"initial global order: {group_names(ws_global)}")

        ws_b = cb.call(3, "workspace_get")
        need(group_names(ws_b) == ["b1", "b2"], f"B workspace before reorder: {group_names(ws_b)}")
        reordered_b = [ws_b["groups"][1], ws_b["groups"][0]]
        reply_b = cb.exchange(3, "workspace_set", revision=ws_b["revision"], groups=reordered_b, active=0)
        need(reply_b.get("ok") is True, f"B workspace_set failed: {reply_b}")

        # A adds a3 and splits a1 with a fresh pane without conflicting with B.
        a3 = srv.open_tab(ca, name="a3")
        split_pane = srv.open_tab(ca)
        ws_a = ca.call(3, "workspace_get")
        split_group = {
            "layout": {"Split": {"axis": "Columns", "ratio": 0.5, "first": {"Leaf": a1}, "second": {"Leaf": split_pane}}},
            "focus": a1,
            "name": "a1",
        }
        a2_group = next(g for g in ws_a["groups"] if g.get("name") == "a2")
        a3_group = next(g for g in ws_a["groups"] if g.get("name") == "a3")
        reply_a = ca.exchange(
            3,
            "workspace_set",
            revision=ws_a["revision"],
            groups=[split_group, a2_group, a3_group],
            active=0,
        )
        need(reply_a.get("ok") is True, f"A workspace_set failed: {reply_a}")

        got_a = group_names(ca.call(3, "workspace_get"))
        got_b = group_names(cb.call(3, "workspace_get"))
        got_all = group_names(srv.owner.call(3, "workspace_get"))
        need(got_a == ["a1", "a2", "a3"], f"A tabs mismatch: {got_a}")
        need(got_b == ["b2", "b1"], f"B tabs mismatch: {got_b}")
        need(got_all == ["a1", "a2", "b2", "b1", "a3"], f"global slots displaced: {got_all} (expected a1,a2,b2,b1,a3)")
        need(a1 != a2 and a3 != b1 and b2 != a1, "distinct tabs expected")
    finally:
        srv.close()


def check_w10(suite: Suite) -> None:
    srv = spawn_server(suite, "W10")
    try:
        srv.require_window_groups()
        assert srv.owner is not None
        ca, wa = srv.open_window("win-a", "new")
        cb, wb = srv.open_window("win-b", "new")
        cc, wc = srv.open_window("win-c", "new")
        srv.open_tab(ca, name="a1")
        srv.open_tab(ca, name="a2")
        srv.open_tab(cb, name="b1")
        srv.open_tab(cc, name="c1")
        close_window_group(cc, wc)

        legacy_sessions = srv.owner.call(3, "session_list")["sessions"]
        need([s["name"] for s in legacy_sessions] == ["a1", "a2", "b1", "c1"], f"session_list order: {legacy_sessions}")
        need(all("window" not in s for s in legacy_sessions), f"legacy session_list leaked window key: {legacy_sessions}")

        win_sessions = srv.owner.call(3, "session_list", windows=True)["sessions"]
        need(
            [(s["name"], s.get("window")) for s in win_sessions] == [("a1", wa), ("a2", wa), ("b1", wb), ("c1", wc)],
            f"session_list windows=true mismatch: {win_sessions}",
        )

        ws = srv.owner.call(3, "workspace_get")
        need(group_names(ws) == ["a1", "a2", "b1", "c1"], f"unwindowed workspace_get filtered: {group_names(ws)}")
        for grp in ws["groups"]:
            extra = set(grp.keys()) - {"layout", "focus", "name"}
            need(not extra, f"unwindowed WorkspaceGroup leaked keys {extra}: {grp}")

        v1_tabs = srv.owner.call(1, "list_tabs")["tabs"]
        need(len(v1_tabs) == 4, f"v1 list_tabs count {len(v1_tabs)}, expected 4")

        cli_json = srv.cli("windows", "--json")
        need(cli_json.returncode == 0, f"boltty-cli windows --json failed ({cli_json.returncode}): {cli_json.stderr}")
        parsed = json.loads(cli_json.stdout)
        rpc_list = srv.owner.call(3, "windows_list")
        need(parsed == rpc_list, f"CLI --json differs from windows_list: {parsed} vs {rpc_list}")

        cli_txt = srv.cli("windows")
        need(cli_txt.returncode == 0, f"boltty-cli windows failed ({cli_txt.returncode}): {cli_txt.stderr}")
        lines = [line for line in cli_txt.stdout.splitlines() if line.strip()]
        need(len(lines) == 3, f"expected 3 rows in boltty-cli windows, got {lines}")
        need(wa in lines[0] and "open" in lines[0] and "2 tabs" in lines[0], f"row 0 bad: {lines[0]!r}")
        need(wb in lines[1] and "open" in lines[1] and "1 tab" in lines[1] and "1 tabs" not in lines[1], f"row 1 bad: {lines[1]!r}")
        need(wc in lines[2] and "closed" in lines[2] and "1 tab" in lines[2], f"row 2 bad: {lines[2]!r}")
    finally:
        srv.close()


def check_w11(suite: Suite) -> None:
    cfg = {
        "restore_layout": True,
        "restore_scrollback_lines": 50,
        "restore_save_seconds": 5,
        "restore_programs": ["sleep 3001"],
        "restore_when": "connect",
    }
    srv = spawn_server(suite, "W11", config=cfg)
    try:
        srv.require_window_groups()
        assert srv.owner is not None
        ca, wa = srv.open_window("win-a", "new")
        cb, wb = srv.open_window("win-b", "new")
        cc, wc = srv.open_window("win-c", "new")
        a1 = srv.open_tab(ca, name="a1")
        a1_right = srv.open_tab(ca)
        srv.open_tab(ca, name="a2")
        ws_a = ca.call(3, "workspace_get")
        ca.call(
            3,
            "workspace_set",
            revision=ws_a["revision"],
            groups=[
                {
                    "layout": {"Split": {"axis": "Columns", "ratio": 0.5, "first": {"Leaf": a1}, "second": {"Leaf": a1_right}}},
                    "focus": a1,
                    "name": "a1",
                },
                next(g for g in ws_a["groups"] if g.get("name") == "a2"),
            ],
            active=0,
        )
        b1 = srv.open_tab(cb, name="b1")
        srv.send(b1, "for i in $(seq 1 20); do echo L$i; done\n")
        until(lambda: "L20" in srv.screen(b1), "b1 prints L20", 10)

        c1 = srv.open_tab(cc, name="c1")
        srv.send(c1, "for i in $(seq 1 10); do echo C$i; done; sleep 3001\n")
        until(lambda: "C10" in srv.screen(c1), "c1 prints C10", 10)
        close_window_group(cc, wc)

        # The server saves a second after the layout stops changing, and the file exists from before any tab: wait
        # for a save that holds the three windows (contract section 3: "windows" beside "groups"), A and B open and C
        # closed, each with its tabs, before the reboot.
        state_file = srv.restore_folder() / "state.json"
        want = {wa: "open", wb: "open", wc: "closed"}

        def saved_windows() -> bool:
            try:
                saved = json.loads(state_file.read_text(encoding="utf-8")).get("windows") or []
            except (OSError, ValueError):
                return False
            states = {w.get("id"): w.get("state") for w in saved if w.get("tabs")}
            return all(states.get(wid) == state for wid, state in want.items())

        until(saved_windows, "state.json holds windows A and B open and C closed", 15)
        # A pane's output is saved on its own beat (restore_save_seconds, 5 here), not with the layout: wait for c1's
        # file to hold C10 too, or the reboot loses it as a real one within those seconds would.
        c1_saved = srv.restore_folder() / f"{c1}.scrollback"

        def c1_output_saved() -> bool:
            try:
                return "C10" in c1_saved.read_text(encoding="utf-8", errors="replace")
            except OSError:
                return False

        until(c1_output_saved, f"{c1_saved.name} holds C10", 15)
        srv.kill_for_reboot()

        srv.start_server()
        assert srv.owner is not None
        by_id = windows_by_id(srv)
        need(len(by_id) == 3, f"expected 3 restored window groups, got {by_id}")
        need(by_id.get(wa, {}).get("state") == "open", f"A not restored open: {by_id}")
        need(by_id.get(wb, {}).get("state") == "open", f"B not restored open: {by_id}")
        need(by_id.get(wc, {}).get("state") == "closed", f"C not restored closed: {by_id}")

        def count_sleep_3001() -> int:
            """Those of this server alone, by the home folder in their environment: other gates run the same command."""
            out = subprocess.run(["pgrep", "-f", "sleep 3001"], capture_output=True, text=True, check=False).stdout
            home, count = f"HOME={srv.home}".encode(), 0
            for pid in out.split():
                try:
                    count += home in Path(f"/proc/{pid}/environ").read_bytes().split(b"\0")
                except OSError:
                    continue
            return count

        # Connect only A: closed window C must not start sleep 3001 yet (D12).
        ca2, _ = srv.open_window("win-a-2", wa)
        time.sleep(2.5)
        need(count_sleep_3001() == 0, "sleep 3001 started in closed window C before C was reopened")
        ca2.close()

        # Reopen C: C's scrollback is back and sleep 3001 starts once.
        cc2, _ = srv.open_window("win-c-2", wc)
        ws_c = cc2.call(3, "workspace_get")
        need(len(ws_c["groups"]) == 1, f"reopened C tabs: {ws_c}")
        restored_c1 = ws_c["groups"][0]["focus"]
        text_c1 = "\n".join(srv.history_and_screen(restored_c1))
        need("C1" in text_c1 and "C10" in text_c1, f"C1..C10 missing in reopened C: {text_c1[-200:]}")
        need(wait(lambda: count_sleep_3001() >= 1, 10), "sleep 3001 did not start after reopening C")
        cc2.close()
    finally:
        srv.close()


def check_w12(suite: Suite) -> None:
    cfg = {"restore_layout": True, "restore_scrollback_lines": 20, "restore_save_seconds": 5}
    srv = spawn_server(suite, "W12", config=cfg)
    old_srv: WindowServer | None = None
    try:
        srv.require_window_groups()
        ca, _wa = srv.open_window("win-a", "new")
        cb, wb = srv.open_window("win-b", "new")
        srv.open_tab(ca, name="a1")
        srv.open_tab(ca, name="a2")
        srv.open_tab(cb, name="b1")
        close_window_group(cb, wb)

        # The file exists from before any tab, and a reboot keeps only what was saved: wait for a save that holds
        # the three tabs (the checks below then judge its windows field).
        state_file = srv.restore_folder() / "state.json"

        def saved_all() -> dict[str, Any] | None:
            try:
                state = json.loads(state_file.read_text(encoding="utf-8"))
            except (OSError, ValueError):
                return None
            return state if len(state.get("groups") or []) == 3 else None

        raw = until(saved_all, "2.5 state.json holds a1, a2 and b1", 15)
        for grp in raw.get("groups", []):
            extra = set(grp.keys()) - {"layout", "focus", "name"}
            need(not extra, f"state.json wrote unknown field(s) {extra} inside WorkspaceGroup: {grp}")
        need("windows" in raw, f"state.json missing top-level windows field: {list(raw.keys())}")

        old_bin = suite.old_server
        if old_bin is None and Path("/usr/bin/boltty-server").is_file():
            old_bin = Path("/usr/bin/boltty-server")
        if old_bin is None:
            raise SkipCheck("no --old-server (2.4 boltty-server) supplied")

        srv.kill_for_reboot()
        old_srv = WindowServer(old_bin, suite.cli, srv.work, fault=None, config=cfg)
        assert old_srv.owner is not None
        ws = old_srv.owner.call(3, "workspace_get")
        need(
            group_names(ws) == ["a1", "a2", "b1"],
            f"2.4 server failed to restore 2.5 state.json tabs: {group_names(ws)}",
        )
    finally:
        if old_srv is not None:
            old_srv.close()
        srv.close()


def check_w13(suite: Suite) -> None:
    srv = spawn_server(suite, "W13")
    try:
        srv.require_window_groups()
        c1, w1 = srv.open_window("win-1", "new")
        a1 = srv.open_tab(c1, name="a1")
        pid_a1 = srv.pid_of(a1)

        # Ungraceful socket drop (no window_close).
        c1.close()
        time.sleep(2.0)

        c2, thief_reply = srv.window_conn("win-2", w1)
        err = error_of(thief_reply)
        need(
            err is not None and err[0] == "conflict" and f"window {w1} is open in another window" in err[1],
            f"second window within 10 s grace was not refused with conflict: {thief_reply}",
        )
        c2.close()

        time.sleep(3.0)
        c1_re, reclaim_reply = srv.window_conn("win-1", w1)
        need(reclaim_reply.get("ok") is True, f"same client failed to reclaim {w1} at 5 s: {reclaim_reply}")
        need(group_names(c1_re.call(3, "workspace_get")) == ["a1"], "reclaimed window lost a1")

        # Drop again and wait past the 10 s grace period.
        c1_re.close()
        time.sleep(11.0)
        by_id = windows_by_id(srv)
        need(by_id.get(w1, {}).get("state") == "closed", f"{w1} did not transition to closed after 10 s grace: {by_id}")
        need(proc_alive(pid_a1), f"a1 shell pid {pid_a1} died on grace expiry")

        c2_ok, after_reply = srv.window_conn("win-2", w1)
        need(after_reply.get("ok") is True, f"client 2 could not reopen {w1} after grace expiry: {after_reply}")
        c2_ok.close()
    finally:
        srv.close()


# ------------------------------------------------------------------ Bad input & access control


def check_wb1(suite: Suite) -> None:
    srv = spawn_server(suite, "WB1")
    try:
        srv.require_window_groups()
        assert srv.owner is not None
        ca, wa = srv.open_window("win-a", "new")
        cb, wb = srv.open_window("win-b", "new")
        a1 = srv.open_tab(ca, name="a1")
        srv.open_tab(cb, name="b1")
        close_window_group(cb, wb)
        before = srv.owner.call(3, "windows_list")

        cases = [
            ("windows_list", {"extra": 1}),
            ("tab_move", {"tab_id": a1, "window": "new", "extra": 1}),
            ("windows_merge", {"into": wa, "extra": 1}),
            ("window_reopen", {"window": wb, "extra": 1}),
            ("window_end", {"window": wb, "extra": 1}),
            ("session_list", {"windows": True, "extra": 1}),
        ]
        for op, payload in cases:
            reply = srv.owner.exchange(3, op, **payload)
            err = error_of(reply)
            need(
                err is not None and err[0] == "invalid_request" and "extra" in err[1],
                f"{op} with unknown field did not fail with invalid_request naming extra: {reply}",
            )

        bad_conn = srv.connect(owner=True)
        hello_reply = bad_conn.exchange(3, "hello", window="new", extra=1)
        err = error_of(hello_reply)
        need(
            err is not None and err[0] == "invalid_request" and "extra" in err[1],
            f"hello with unknown field not refused: {hello_reply}",
        )
        bad_conn.close()
        need(srv.owner.call(3, "windows_list") == before, "state changed after unknown-field requests")
    finally:
        srv.close()


def check_wb2(suite: Suite) -> None:
    srv = spawn_server(suite, "WB2")
    try:
        srv.require_window_groups()
        assert srv.owner is not None
        ca, _wa = srv.open_window("win-a", "new")
        a1 = srv.open_tab(ca, name="a1")
        before = srv.owner.call(3, "windows_list")

        bad_ids = ["", "w" * 65, "w 1", "w\x001", "w\x1b1", "w\u202e1", "../w1", "\u00e9"]
        for bad in bad_ids:
            c = srv.connect(owner=True)
            rep = c.exchange(3, "hello", client="wb2", window=bad)
            err = error_of(rep)
            need(err is not None and err[0] == "invalid_request", f"hello accepted bad id {bad!r}: {rep}")
            c.close()
            for op, kwargs in (
                ("tab_move", {"tab_id": a1, "window": bad}),
                ("windows_merge", {"into": bad}),
                ("window_reopen", {"window": bad}),
                ("window_end", {"window": bad}),
            ):
                rep = srv.owner.exchange(3, op, **kwargs)
                err = error_of(rep)
                need(err is not None and err[0] == "invalid_request", f"{op} accepted bad id {bad!r}: {rep}")

        for bad in ("", "w" * 65, "w 1", "../w1"):
            for cli_args in (
                ("windows", "move", "a1", bad),
                ("windows", "merge", bad),
                ("windows", "end", bad),
                ("new", "-d", "--window", bad),
            ):
                res = srv.cli(*cli_args)
                need(res.returncode == 2, f"CLI {cli_args} exited {res.returncode}, expected 2 (stderr={res.stderr!r})")
                err_lines = [line for line in res.stderr.splitlines() if line.strip()]
                need(
                    len(err_lines) == 1 and err_lines[0].startswith("boltty-cli: "),
                    f"CLI {cli_args} bad stderr: {res.stderr!r}",
                )

        need(srv.owner.call(3, "windows_list") == before, "state changed after bad window ids")
    finally:
        srv.close()


def check_wb3(suite: Suite) -> None:
    srv = spawn_server(suite, "WB3")
    srv2 = spawn_server(suite, "WB3_other")
    try:
        srv.require_window_groups()
        assert srv.owner is not None
        ca, wa = srv.open_window("win-a", "new")
        cb, wb = srv.open_window("win-b", "new")
        a1 = srv.open_tab(ca, name="a1")
        b1 = srv.open_tab(cb, name="b1")
        pid_a1, pid_b1 = srv.pid_of(a1), srv.pid_of(b1)
        close_window_group(cb, wb)
        # Tab ids are each server's own counter, so the other server's first tab would name a tab here too: open
        # tabs there until one has an id this server does not use.
        local_tabs = {tab for window in srv.owner.call(3, "windows_list")["windows"] for tab in window["tabs"]}
        # Session names are unique on a server, so the extra tabs stay unnamed.
        other_tab = srv2.open_tab()
        for _ in range(16):
            if other_tab not in local_tabs:
                break
            other_tab = srv2.open_tab()
        need(other_tab not in local_tabs, f"the other server's tab ids all name tabs here: {other_tab}")
        before = srv.owner.call(3, "windows_list")

        refusals = [
            ("tab_move", {"tab_id": a1, "window": wb}, {"invalid_request", "conflict"}),
            ("tab_move", {"tab_id": a1, "window": "w999"}, {"not_found"}),
            ("tab_move", {"tab_id": "t999", "window": wa}, {"not_found"}),
            ("tab_move", {"tab_id": other_tab, "window": wa}, {"not_found"}),
            ("windows_merge", {"into": wb}, {"invalid_request", "conflict"}),
            ("windows_merge", {"into": "w999"}, {"not_found"}),
            ("window_end", {"window": wa}, {"invalid_request", "conflict"}),
            ("window_end", {"window": "w999"}, {"not_found"}),
            ("window_reopen", {"window": wa}, {"invalid_request", "conflict"}),
            ("window_reopen", {"window": "w999"}, {"not_found"}),
        ]
        for op, kwargs, codes in refusals:
            rep = srv.owner.exchange(3, op, **kwargs)
            err = error_of(rep)
            need(err is not None and err[0] in codes, f"{op}({kwargs}) expected {codes}, got {rep}")

        cli_closed = srv.cli("new", "-d", "--window", wb)
        need(cli_closed.returncode != 0, f"new --window <closed> succeeded unexpectedly: {cli_closed.stdout!r}")
        need(srv.owner.call(3, "windows_list") == before, "illegal targets modified windows_list")
        need(proc_alive(pid_a1) and proc_alive(pid_b1), "shell pid died after refused operations")
    finally:
        srv2.close()
        srv.close()


def check_wb4(suite: Suite) -> None:
    srv = spawn_server(suite, "WB4")
    try:
        srv.require_window_groups()
        assert srv.owner is not None
        ca, wa = srv.open_window("win-a", "new")
        cb, wb = srv.open_window("win-b", "new")
        a1 = srv.open_tab(ca, name="a1")
        b1 = srv.open_tab(cb, name="b1")
        cc, wc = srv.open_window("win-c", "new")
        srv.open_tab(cc, name="c1")
        close_window_group(cc, wc)

        reqs = [
            {"v": 3, "op": "auth", "token": srv.token},
            {"v": 3, "op": "windows_list"},
            {"v": 3, "op": "tab_move", "tab_id": a1, "window": wb},
            {"v": 3, "op": "windows_merge", "into": wa},
            {"v": 3, "op": "window_reopen", "window": wc},
            {"v": 3, "op": "window_end", "window": wc},
        ]
        replies = srv.pane_requests(reqs, conn=ca, name="pane-owner-try")
        need(len(replies) == len(reqs), f"unexpected reply count from pane: {replies}")
        for idx, rep in enumerate(replies):
            need(isinstance(rep, dict), f"pane reply {idx} not JSON: {rep}")
            err = error_of(rep)
            need(err is not None and err[0] == "permission_denied", f"pane op {reqs[idx]['op']} not denied: {rep}")

        # Unfocused pane inside A calls session_switch naming b1: must be refused.
        unfocused_replies = srv.pane_requests(
            [{"v": 4, "op": "session_switch", "name": "b1"}],
            conn=ca,
            name="unfocused-switch",
        )
        need(len(unfocused_replies) == 1 and isinstance(unfocused_replies[0], dict), f"bad reply: {unfocused_replies}")
        u_err = error_of(unfocused_replies[0])
        need(
            u_err is not None
            and u_err[0] == "permission_denied"
            and "only the focused pane may switch its window" in u_err[1],
            f"unfocused pane session_switch not refused properly: {unfocused_replies[0]}",
        )
        by_id = windows_by_id(srv)
        need(b1 in by_id[wb]["tabs"], f"b1 moved out of B after refused switch: {by_id}")
    finally:
        srv.close()


def check_wb5(suite: Suite) -> None:
    srv = spawn_server(suite, "WB5")
    try:
        srv.require_window_groups()
        ca, _wa = srv.open_window("win-a", "new")
        cb, _wb = srv.open_window("win-b", "new")
        a1 = srv.open_tab(ca, name="a1")
        a2 = srv.open_tab(ca, name="a2")
        b1 = srv.open_tab(cb, name="b1")

        ws_a = ca.call(3, "workspace_get")
        ws_b_before = cb.call(3, "workspace_get")
        g_a1, g_a2 = ws_a["groups"][0], ws_a["groups"][1]
        g_b1 = ws_b_before["groups"][0]

        bad_payloads = [
            ([g_a1, g_a2, g_b1], 0, "invalid_request"),
            ([g_a1], 0, "invalid_request"),
            ([g_a1, g_a1], 0, "invalid_request"),
            ([g_a1, g_a2], 2, "invalid_request"),
        ]
        for groups, active, code in bad_payloads:
            rep = ca.exchange(3, "workspace_set", revision=ws_a["revision"], groups=groups, active=active)
            err = error_of(rep)
            need(err is not None and err[0] == code, f"bad workspace_set accepted ({code}): {rep}")

        stale = ca.exchange(3, "workspace_set", revision=ws_a["revision"] - 1, groups=[g_a1, g_a2], active=0)
        s_err = error_of(stale)
        need(
            s_err is not None and s_err[0] == "conflict" and "revision" in s_err[1].lower(),
            f"stale revision not refused with conflict: {stale}",
        )
        need(group_panes(ca.call(3, "workspace_get")) == [a1, a2], "A workspace altered after bad workspace_set")
        need(group_panes(cb.call(3, "workspace_get")) == [b1], "B workspace altered after bad workspace_set")
    finally:
        srv.close()


def check_wb6(suite: Suite) -> None:
    cfg = {"restore_layout": True, "restore_scrollback_lines": 10, "restore_save_seconds": 5}
    srv = spawn_server(suite, "WB6", config=cfg)
    try:
        srv.require_window_groups()
        ca, _wa = srv.open_window("win-a", "new")
        srv.open_tab(ca, name="a1")
        srv.open_tab(ca, name="a2")
        state_file = srv.restore_folder() / "state.json"
        # The first save can come before a1 and a2 opened: wait for one that holds both.

        def saved_both() -> dict[str, Any] | None:
            try:
                state = json.loads(state_file.read_text(encoding="utf-8"))
            except (OSError, ValueError):
                return None
            return state if len(state.get("groups") or []) == 2 else None

        original = until(saved_both, "state.json holds a1 and a2", 15)
        srv.kill_for_reboot()

        # Case (a): unknown pane id + duplicate pane in windows metadata -> tabs still restored, no crash.
        damaged = json.loads(json.dumps(original))
        first_leaf = damaged["groups"][0]["focus"]
        damaged["windows"] = [
            {"id": "w1", "state": "open", "tabs": [first_leaf, "t999"], "title": "bad"},
            {"id": "w2", "state": "open", "tabs": [first_leaf], "title": "dup"},
        ]
        state_file.write_text(json.dumps(damaged), encoding="utf-8")
        srv.start_server()
        assert srv.owner is not None
        restored = group_names(srv.owner.call(3, "workspace_get"))
        need(restored == ["a1", "a2"], f"damaged windows metadata lost tabs: {restored}")
        srv.kill_for_reboot()

        # Case (b): truncated state.json -> starts fresh with 0 tabs and no crash.
        state_file.write_text("{truncated", encoding="utf-8")
        srv.start_server()
        assert srv.owner is not None
        need(len(srv.owner.call(3, "workspace_get")["groups"]) == 0, "truncated state.json should restore 0 tabs")
    finally:
        srv.close()


def check_wb8(suite: Suite) -> None:
    """A window whose group was removed while it stayed connected sees nothing and can change nothing: it can never
    fall through to the whole workspace an unwindowed caller gets."""
    srv = spawn_server(suite, "WB8")
    try:
        srv.require_window_groups()
        assert srv.owner is not None
        ca, wa = srv.open_window("wb8-a", "new")
        cb, wb = srv.open_window("wb8-b", "new")
        a1 = srv.open_tab(ca, name="a1")
        b1 = srv.open_tab(cb, name="b1")
        srv.owner.call(3, "tab_move", tab_id=b1, window=wa)
        need(wait(lambda: wb not in windows_by_id(srv), 5), f"emptied B still listed: {windows_by_id(srv)}")
        gone_message = f"window {wb} is gone"

        # (a) B's own view is empty and says so.
        view = cb.call(3, "workspace_get")
        need(
            view.get("groups") == [] and view.get("window_gone") is True,
            f"B's workspace_get after its group went: want groups [] and window_gone true, got {view}",
        )

        # (b) B sets the whole workspace as an unwindowed caller would: refused, and nothing changes.
        whole = srv.owner.call(3, "workspace_get")
        reply = cb.exchange(
            3, "workspace_set", revision=view.get("revision", 0), groups=whole["groups"], active=0
        )
        err = error_of(reply)
        need(
            err is not None and err[0] == "not_found" and gone_message in err[1],
            f"B's workspace_set: want not_found {gone_message!r}, got {reply}",
        )
        by_id = windows_by_id(srv)
        need(by_id.get(wa, {}).get("tabs") == [a1, b1], f"A's tabs changed after B's refused set: {by_id}")

        # (c) A new hello naming B is told it is gone.
        other = srv.connect(owner=True)
        reply = other.exchange(3, "hello", client="wb8-late", window=wb)
        err = error_of(reply)
        need(
            err is not None and err[0] == "not_found" and gone_message in err[1],
            f"hello naming gone {wb}: want not_found {gone_message!r}, got {reply}",
        )
    finally:
        srv.close()


def check_wb9(suite: Suite) -> None:
    """A cross-window drag carries a token any Wayland client can read, so the token alone moves nothing: only the
    owner moves a tab, and with a token only that tab, once, within the token's lifetime (D14)."""
    srv = spawn_server(suite, "WB9")
    try:
        srv.require_window_groups()
        assert srv.owner is not None
        ca, wa = srv.open_window("wb9-a", "new")
        cb, wb = srv.open_window("wb9-b", "new")
        a1 = srv.open_tab(ca, name="a1")
        a2 = srv.open_tab(ca, name="a2")
        srv.open_tab(cb, name="b1")

        def tabs_of(window: str) -> list[str]:
            return list(windows_by_id(srv).get(window, {}).get("tabs", []))

        def refused(reply: dict[str, Any], what: str) -> None:
            err = error_of(reply)
            need(err is not None and err[0] == "permission_denied", f"{what}: want permission_denied, got {reply}")

        # The token's form.
        issued = srv.owner.call(3, "tab_drag_token", tab_id=a1)
        token = str(issued.get("token", ""))
        instance = hashlib.sha256(str(srv.sock).encode()).hexdigest()[:16]
        need(re.fullmatch(r"[0-9a-f]{32}", token) is not None, f"token not 32 lowercase hex: {issued}")
        need(issued.get("instance") == instance, f"instance: want {instance} (sha256 of {srv.sock}), got {issued}")
        need(issued.get("expires_in") == 30, f"expires_in: want 30, got {issued}")

        # (a) A pane program with the valid token, as v3 and as v4: refused, a1 stays in A.
        replies = srv.pane_requests(
            [
                {"v": 3, "op": "tab_move", "tab_id": a1, "window": wb, "token": token},
                {"v": 4, "op": "tab_move", "tab_id": a1, "window": wb, "token": token},
            ],
            conn=cb,
            name="wb9-pane",
        )
        need(len(replies) == 2 and all(isinstance(r, dict) for r in replies), f"pane replies: {replies}")
        refused(replies[0], "pane program's v3 tab_move with a valid token")
        # v4 has no tab_move at all: unknown_operation refuses it as surely as permission_denied.
        err = error_of(replies[1])
        need(
            err is not None and err[0] in ("permission_denied", "unknown_operation"),
            f"pane program's v4 tab_move with a valid token: want it refused, got {replies[1]}",
        )
        need(a1 in tabs_of(wa), f"a1 left A after a pane program's move: {windows_by_id(srv)}")

        # (b) The owner with another tab's token: refused.
        other = str(srv.owner.call(3, "tab_drag_token", tab_id=a2)["token"])
        refused(srv.owner.exchange(3, "tab_move", tab_id=a1, window=wb, token=other), "a2's token used for a1")
        need(a1 in tabs_of(wa), f"a1 moved with a2's token: {windows_by_id(srv)}")

        # (c) The owner with a1's own token: moves. (d) The same token again: refused.
        reply = srv.owner.exchange(3, "tab_move", tab_id=a1, window=wb, token=token)
        need(error_of(reply) is None, f"the owner's move with a1's token failed: {reply}")
        need(a1 in tabs_of(wb), f"a1 not in B after the owner's move: {windows_by_id(srv)}")
        refused(srv.owner.exchange(3, "tab_move", tab_id=a1, window=wa, token=token), "a1's token used twice")
        need(a1 in tabs_of(wb), f"a1 moved again with a spent token: {windows_by_id(srv)}")
    finally:
        srv.close()

    # (e) A token past its lifetime, on a server whose tokens last 0.8 s: refused at 2 s.
    short = spawn_server(suite, "WB9_expiry", extra_env={"BOLTTY_GATE_DRAG_TOKEN_MS": "800"})
    try:
        short.require_window_groups()
        assert short.owner is not None
        ca, wa = short.open_window("wb9-x-a", "new")
        cb, wb = short.open_window("wb9-x-b", "new")
        x1 = short.open_tab(ca, name="x1")
        short.open_tab(cb, name="y1")
        stale = str(short.owner.call(3, "tab_drag_token", tab_id=x1)["token"])
        time.sleep(2.0)
        reply = short.owner.exchange(3, "tab_move", tab_id=x1, window=wb, token=stale)
        err = error_of(reply)
        need(err is not None and err[0] == "permission_denied", f"a token used after its lifetime: want permission_denied, got {reply}")
        need(x1 in windows_by_id(short).get(wa, {}).get("tabs", []), f"x1 moved with an expired token: {windows_by_id(short)}")
    finally:
        short.close()


def check_wb10(suite: Suite) -> None:
    srv = spawn_server(suite, "WB10")
    try:
        srv.require_window_groups()
        assert srv.owner is not None
        ca, _ = srv.open_window("win-a", "new")
        cb, _ = srv.open_window("win-b", "new")
        srv.open_tab(ca, name="a1")
        a2 = srv.open_tab(ca, name="a2")
        srv.open_tab(cb, name="b1")
        # A session is detached from the windows that show it: those that gave a pane its size and have it in front.
        ca.call(3, "resize", tab_id=a2, rows=24, cols=80, cell_width=8, cell_height=16)
        ca.call(3, "session_show", tab_id=a2)
        srv.owner.call(3, "session_detach", tab_id=a2)
        need(a2 in str(ca.call(3, "workspace_get").get("detached")), "a2 is not detached from the first window")
        shown = ca.call(3, "session_show", tab_id=a2)
        now = ca.call(3, "workspace_get")
        names = [group.get("name") for group in shown["groups"]]
        need(names == ["a1", "a2"], f"session_show answered with the tabs {names}, want the window's own")
        need(names[shown["active"]] == "a2", f"session_show's active tab is {names[shown['active']]}")
        need(shown["revision"] == now["revision"], f"its revision {shown['revision']}, workspace_get's {now['revision']}")
        need(not shown.get("detached"), f"still detached: {shown.get('detached')}")
    finally:
        srv.close()


def check_wb7(suite: Suite) -> None:
    srv = spawn_server(suite, "WB7")
    try:
        srv.require_window_groups()
        assert srv.owner is not None
        ca, _wa = srv.open_window("win-a", "new")
        srv.open_tab(ca, name="a1")
        before = srv.owner.call(3, "windows_list")

        for bad_args in (("windows", "move"), ("windows", "bogus"), ("windows", "end"), ("windows", "merge")):
            res = srv.cli(*bad_args)
            need(res.returncode == 2, f"CLI {bad_args} exited {res.returncode}, want 2 (stderr={res.stderr!r})")
            lines = [line for line in res.stderr.splitlines() if line.strip()]
            need(len(lines) == 1 and lines[0].startswith("boltty-cli: "), f"CLI {bad_args} bad stderr: {res.stderr!r}")
        need(srv.owner.call(3, "windows_list") == before, "bad CLI args changed server state")
    finally:
        srv.close()


# ------------------------------------------------------------------ Limits


def check_wl1(suite: Suite) -> None:
    srv = spawn_server(suite, "WL1")
    try:
        srv.require_window_groups()
        assert srv.owner is not None
        conns: list[tuple[RawConn, str]] = []
        all_tabs: list[str] = []
        pids: list[int] = []
        for idx in range(16):
            conn, wid = srv.open_window(f"many-{idx}", "new")
            conns.append((conn, wid))
            for t in range(4):
                tab = srv.open_tab(conn, name=f"w{idx}-t{t}")
                all_tabs.append(tab)
                if t == 0:
                    pids.append(srv.pid_of(tab))

        t0 = time.monotonic()
        listed = srv.owner.call(3, "windows_list")["windows"]
        elapsed = time.monotonic() - t0
        need(elapsed < 1.0, f"windows_list took {elapsed:.2f}s (> 1 s)")
        need(len(listed) == 16, f"expected 16 open windows, got {len(listed)}")
        for conn, _wid in conns:
            need(len(conn.call(3, "workspace_get")["groups"]) == 4, "window did not see exactly 4 tabs")

        target_wid = conns[0][1]
        srv.owner.call(3, "windows_merge", into=target_wid)
        after = srv.owner.call(3, "windows_list")["windows"]
        need(len(after) == 1 and after[0]["id"] == target_wid, f"merge left unexpected groups: {after}")
        need(len(after[0]["tabs"]) == 64, f"merged window has {len(after[0]['tabs'])} tabs, expected 64")
        need(all(proc_alive(pid) for pid in pids), "one or more shell pids died during 16-window merge")
    finally:
        srv.close()


def check_wl2(suite: Suite) -> None:
    srv = spawn_server(suite, "WL2")
    try:
        srv.require_window_groups()
        closed_ids: list[str] = []
        w1_pids: list[int] = []
        for idx in range(20):
            conn, wid = srv.open_window(f"cl-{idx}", "new")
            t0 = srv.open_tab(conn, name=f"c{idx}-a")
            t1 = srv.open_tab(conn, name=f"c{idx}-b")
            if idx == 0:
                w1_pids = [srv.pid_of(t0), srv.pid_of(t1)]
            close_window_group(conn, wid)
            closed_ids.append(wid)
            time.sleep(0.02)
        open_conn, open_wid = srv.open_window("open-last", "new")
        srv.open_tab(open_conn, name="keeper")

        t0 = time.monotonic()
        res = srv.cli("windows", "--json")
        elapsed = time.monotonic() - t0
        need(res.returncode == 0 and elapsed < 1.0, f"CLI windows --json failed or slow ({elapsed:.2f}s): {res.stderr}")
        windows = json.loads(res.stdout)["windows"]
        need(len(windows) == 21, f"expected 21 windows (1 open + 20 closed), got {len(windows)}")
        closed_order = [w["id"] for w in windows if w["state"] == "closed"]
        need(closed_order == list(reversed(closed_ids)), f"closed order not newest first: {closed_order}")
        need(any(w["id"] == open_wid and w["state"] == "open" for w in windows), "open window missing")

        # Reopen the oldest closed window (w1) and verify its 2 tabs and pids survive.
        re_conn, _ = srv.open_window("reopen-w1", closed_ids[0])
        need(group_names(re_conn.call(3, "workspace_get")) == ["c0-a", "c0-b"], "reopened w1 tabs wrong")
        need(all(proc_alive(pid) for pid in w1_pids), "w1 shell pids died while 20 windows were closed")
    finally:
        srv.close()


def check_wl3(suite: Suite) -> None:
    srv = spawn_server(suite, "WL3")
    try:
        srv.require_window_groups()
        ca, wa = srv.open_window("win-a", "new")
        tabs_a = [srv.open_tab(ca, name=f"a{i}") for i in range(10)]
        pids_a = {t: srv.pid_of(t) for t in tabs_a}
        all_tabs = set(tabs_a)

        for idx, tab in enumerate(tabs_a):
            cb, wb = srv.open_window(f"win-b-{idx}", "new")
            b_tab = srv.open_tab(cb, name=f"b{idx}")
            all_tabs.add(b_tab)

            mover = srv.connect(owner=True)
            barrier = threading.Barrier(2)
            errors: list[str] = []

            def do_move(
                m: RawConn = mover,
                t: str = tab,
                target: str = wb,
                b: threading.Barrier = barrier,
                errs: list[str] = errors,
            ) -> None:
                try:
                    b.wait(timeout=5)
                    m.exchange(3, "tab_move", tab_id=t, window=target)
                except Exception as exc:  # noqa: BLE001
                    errs.append(f"move: {exc}")

            def do_close(
                c: RawConn = cb,
                target: str = wb,
                graceful: bool = idx < 5,
                b: threading.Barrier = barrier,
                errs: list[str] = errors,
            ) -> None:
                try:
                    b.wait(timeout=5)
                    if graceful:
                        c.exchange(3, "window_close", window=target)
                    c.close()
                except Exception as exc:  # noqa: BLE001
                    errs.append(f"close: {exc}")

            t1 = threading.Thread(target=do_move)
            t2 = threading.Thread(target=do_close)
            t1.start()
            t2.start()
            t1.join(timeout=10)
            t2.join(timeout=10)
            mover.close()
            need(not errors, f"round {idx} race errors: {errors}")
            need(proc_alive(pids_a[tab]), f"round {idx} killed {tab} shell pid")
            by_id = assert_disjoint_partition(srv, all_tabs)
            holders = [wid for wid, win in by_id.items() if tab in win["tabs"]]
            need(holders in ([wa], [wb]), f"round {idx} tab {tab} in unexpected group(s): {holders}")
    finally:
        srv.close()


def check_wl4(suite: Suite) -> None:
    srv = spawn_server(suite, "WL4")
    try:
        srv.require_window_groups()
        assert srv.owner is not None
        ca, _wa = srv.open_window("win-a", "new")
        srv.open_tab(ca, name="a1")
        a2 = srv.open_tab(ca, name="a2")
        pid_a2 = srv.pid_of(a2)

        moved = srv.owner.call(3, "tab_move", tab_id=a2, window="new")
        w_new = str(moved["window"])
        need(bool(w_new), f"tab_move to new returned empty window id: {moved}")

        # Never connect a client to w_new; wait past the 10 s grace period.
        time.sleep(11.0)
        by_id = windows_by_id(srv)
        need(
            by_id.get(w_new, {}).get("state") == "closed",
            f"unclaimed new window {w_new} did not fall back to closed: {by_id}",
        )
        need(proc_alive(pid_a2), "a2 shell pid died while waiting for abandoned new window")
        re_conn, _ = srv.open_window("reclaim-new", w_new)
        need(group_names(re_conn.call(3, "workspace_get")) == ["a2"], "reopening abandoned new window lost a2")
    finally:
        srv.close()


def check_wl5(suite: Suite) -> None:
    # Copy server binary into work folder so handover execs a pinned path cleanly.
    work = suite.check_folder("WL5")
    local_server = work / "boltty-server"
    shutil.copy2(suite.server, local_server)
    srv = WindowServer(local_server, suite.cli, work, fault=suite.args.fault)
    try:
        srv.require_window_groups()
        assert srv.owner is not None
        ca, wa = srv.open_window("win-a", "new")
        cb, wb = srv.open_window("win-b", "new")
        cc, wc = srv.open_window("win-c", "new")
        a1 = srv.open_tab(ca, name="a1")
        a2 = srv.open_tab(ca, name="a2")
        b1 = srv.open_tab(cb, name="b1")
        b2 = srv.open_tab(cb, name="b2")
        c1 = srv.open_tab(cc, name="c1")
        pids = [srv.pid_of(t) for t in (a1, a2, b1, b2, c1)]

        srv.send(b1, "i=0; while [ $i -lt 120 ]; do i=$((i+1)); echo CNT-$i; sleep 0.1; done &\n")
        until(lambda: "CNT-5" in srv.screen(b1), "b1 counter started", 10)
        close_window_group(cb, wb)
        close_window_group(cc, wc)

        before_pid = srv.pid
        before_list = srv.owner.call(3, "windows_list")

        res = srv.cli("server", "restart")
        need(res.returncode == 0, f"server restart failed ({res.returncode}): {res.stderr}")
        srv._close_conns()
        until(lambda: srv.sock.exists(), "socket back after restart", 10)
        srv.owner = srv.connect(owner=True)
        after_pid = int(srv.owner.call(3, "hello")["server_pid"])
        need(after_pid == before_pid, f"server pid changed on restart: {before_pid} -> {after_pid}")

        after_list = srv.owner.call(3, "windows_list")
        need(after_list == before_list, f"windows_list changed across handover:\nbefore={before_list}\nafter={after_list}")
        need(all(proc_alive(pid) for pid in pids), "one or more shell pids died across handover")

        # Window A reconnects cleanly; closed B stays closed and reopens with contiguous counter.
        ca2, _ = srv.open_window("win-a", wa)
        need(group_names(ca2.call(3, "workspace_get")) == ["a1", "a2"], "A tabs wrong after restart")
        time.sleep(2.5)
        cb2, _ = srv.open_window("win-b-re", wb)
        need(group_names(cb2.call(3, "workspace_get")) == ["b1", "b2"], "reopened B tabs wrong after restart")
        lines = srv.history_and_screen(b1)
        nums = [int(line.strip()[4:]) for line in lines if line.strip().startswith("CNT-") and line.strip()[4:].isdigit()]
        need(len(nums) >= 25, f"expected >=25 counter lines after handover, got {len(nums)}")
        need(nums == list(range(nums[0], nums[0] + len(nums))), f"counter gap or duplicate across handover: {nums[:30]}")
    finally:
        srv.close()


def check_wl6(suite: Suite) -> None:
    srv = spawn_server(suite, "WL6")
    try:
        srv.require_window_groups()
        assert srv.owner is not None
        ca, wa = srv.open_window("win-a", "new")
        cb, wb = srv.open_window("win-b", "new")
        cc, wc = srv.open_window("win-c", "new")
        cd, wd = srv.open_window("win-d", "new")
        a1 = srv.open_tab(ca, name="a1")
        b1 = srv.open_tab(cb, name="b1")
        c1 = srv.open_tab(cc, name="c1")
        srv.open_tab(cd, name="d1")
        d2 = srv.open_tab(cd, name="d2")
        close_window_group(cd, wd)

        # (a) Move sole tab b1 out of B into A -> B disappears, not kept closed.
        srv.owner.call(3, "tab_move", tab_id=b1, window=wa)
        by_id = windows_by_id(srv)
        need(wb not in by_id, f"emptied window B still in windows_list: {by_id}")
        need(by_id[wa]["tabs"] == [a1, b1], f"A tabs after move: {by_id[wa]}")

        # (b) Exit sole shell in open C -> C disappears while A stays alive.
        srv.send(c1, "exit\n")
        need(wait(lambda: wc not in windows_by_id(srv), 5), "open window C stayed after its sole shell exited")

        # (c) Kill both tabs of closed D -> after d1 dies D stays with d2; after d2 dies D disappears.
        need(srv.cli("kill", "d1").returncode == 0, "kill d1 failed")
        need(wait(lambda: windows_by_id(srv).get(wd, {}).get("tabs") == [d2], 5), "D did not keep d2")
        need(srv.cli("kill", "d2").returncode == 0, "kill d2 failed")
        need(wait(lambda: wd not in windows_by_id(srv), 5), "closed window D remained after last tab ended")
        need(wa in windows_by_id(srv), "window A vanished unexpectedly")
    finally:
        srv.close()


# ------------------------------------------------------------------ Races


def check_wr1(suite: Suite) -> None:
    srv = spawn_server(suite, "WR1")
    try:
        srv.require_window_groups()
        assert srv.owner is not None
        ca, _wa = srv.open_window("win-a", "new")
        cb, _wb = srv.open_window("win-b", "new")
        for i in range(4):
            srv.open_tab(ca, name=f"a{i}")
        for i in range(4):
            srv.open_tab(cb, name=f"b{i}")

        conflicts: list[str] = []
        for round_num in range(20):
            ws_a = ca.call(3, "workspace_get")
            ws_b = cb.call(3, "workspace_get")
            rot_a = ws_a["groups"][1:] + ws_a["groups"][:1]
            rot_b = ws_b["groups"][1:] + ws_b["groups"][:1]
            barrier = threading.Barrier(2)

            def push(
                conn: RawConn,
                rev: int,
                groups: list[dict[str, Any]],
                tag: str,
                b: threading.Barrier = barrier,
                rnd: int = round_num,
            ) -> None:
                b.wait(timeout=5)
                rep = conn.exchange(3, "workspace_set", revision=rev, groups=groups, active=0)
                if rep.get("ok") is not True:
                    conflicts.append(f"round {rnd} {tag}: {rep}")

            t1 = threading.Thread(target=push, args=(ca, ws_a["revision"], rot_a, "A"))
            t2 = threading.Thread(target=push, args=(cb, ws_b["revision"], rot_b, "B"))
            t1.start()
            t2.start()
            t1.join(timeout=10)
            t2.join(timeout=10)
            need(not conflicts, f"cross-window workspace_set conflict: {conflicts[0] if conflicts else None}")
            global_names = group_names(srv.owner.call(3, "workspace_get"))
            need(
                all(n.startswith("a") for n in global_names[:4]) and all(n.startswith("b") for n in global_names[4:]),
                f"slots interleaved in round {round_num}: {global_names}",
            )
    finally:
        srv.close()


def check_wr2(suite: Suite) -> None:
    srv = spawn_server(suite, "WR2")
    try:
        srv.require_window_groups()
        ca1, wa = srv.open_window("win-a", "new")
        srv.open_tab(ca1, name="a1")
        srv.open_tab(ca1, name="a2")
        # Second connection of the same client id shares w1.
        ca2, rep2 = srv.window_conn("win-a", wa)
        need(rep2.get("ok") is True, f"second connection for same client failed: {rep2}")

        ws = ca1.call(3, "workspace_get")
        rev = ws["revision"]
        groups_1 = [ws["groups"][1], ws["groups"][0]]
        groups_2 = [ws["groups"][0], ws["groups"][1]]
        barrier = threading.Barrier(2)
        results: list[dict[str, Any]] = []

        def writer(conn: RawConn, groups: list[dict[str, Any]]) -> None:
            barrier.wait(timeout=5)
            results.append(conn.exchange(3, "workspace_set", revision=rev, groups=groups, active=0))

        t1 = threading.Thread(target=writer, args=(ca1, groups_1))
        t2 = threading.Thread(target=writer, args=(ca2, groups_2))
        t1.start()
        t2.start()
        t1.join(timeout=10)
        t2.join(timeout=10)

        oks = [r for r in results if r.get("ok") is True]
        errs = [error_of(r) for r in results if r.get("ok") is not True]
        need(len(oks) == 1 and len(errs) == 1, f"expected 1 ok and 1 conflict, got {results}")
        need(errs[0] is not None and errs[0][0] == "conflict", f"loser was not conflict: {errs[0]}")
    finally:
        srv.close()


def check_wr3(suite: Suite) -> None:
    srv = spawn_server(suite, "WR3")
    try:
        srv.require_window_groups()
        ca, _wa = srv.open_window("win-a", "new")
        cb, wb = srv.open_window("win-b", "new")
        cc, wc = srv.open_window("win-c", "new")
        b1 = srv.open_tab(cb, name="b1")
        c1 = srv.open_tab(cc, name="c1")
        srv.open_tab(ca, name="keep-a")
        all_tabs = {b1, c1, group_panes(ca.call(3, "workspace_get"))[0]}

        for idx in range(10):
            tab = srv.open_tab(ca, name=f"race-{idx}")
            pid = srv.pid_of(tab)
            all_tabs.add(tab)
            m1 = srv.connect(owner=True)
            m2 = srv.connect(owner=True)
            barrier = threading.Barrier(2)

            def move(conn: RawConn, target: str, b: threading.Barrier = barrier, tid: str = tab) -> None:
                b.wait(timeout=5)
                conn.exchange(3, "tab_move", tab_id=tid, window=target)

            t1 = threading.Thread(target=move, args=(m1, wb))
            t2 = threading.Thread(target=move, args=(m2, wc))
            t1.start()
            t2.start()
            t1.join(timeout=10)
            t2.join(timeout=10)
            m1.close()
            m2.close()

            need(proc_alive(pid), f"round {idx}: moved tab shell died")
            by_id = assert_disjoint_partition(srv, all_tabs)
            holders = [wid for wid, w in by_id.items() if tab in w["tabs"]]
            need(holders in ([wb], [wc]), f"round {idx}: tab ended in {holders}, expected [wb] or [wc]")
    finally:
        srv.close()


def check_wr4(suite: Suite) -> None:
    srv = spawn_server(suite, "WR4")
    try:
        srv.require_window_groups()
        for idx in range(5):
            ca, wa = srv.open_window(f"ma-{idx}", "new")
            cb, wb = srv.open_window(f"mb-{idx}", "new")
            tabs = [
                srv.open_tab(ca, name=f"a1-{idx}"),
                srv.open_tab(ca, name=f"a2-{idx}"),
                srv.open_tab(cb, name=f"b1-{idx}"),
                srv.open_tab(cb, name=f"b2-{idx}"),
            ]
            pids = [srv.pid_of(t) for t in tabs]
            m1 = srv.connect(owner=True)
            m2 = srv.connect(owner=True)
            barrier = threading.Barrier(2)
            replies: list[dict[str, Any]] = []

            def do_merge(
                conn: RawConn,
                into: str,
                b: threading.Barrier = barrier,
                out_list: list[dict[str, Any]] = replies,
            ) -> None:
                b.wait(timeout=5)
                out_list.append(conn.exchange(3, "windows_merge", into=into))

            t1 = threading.Thread(target=do_merge, args=(m1, wa))
            t2 = threading.Thread(target=do_merge, args=(m2, wb))
            t1.start()
            t2.start()
            t1.join(timeout=10)
            t2.join(timeout=10)
            m1.close()
            m2.close()

            oks = [r for r in replies if r.get("ok") is True]
            need(len(oks) == 1, f"round {idx}: expected exactly 1 winning merge, got {replies}")
            by_id = windows_by_id(srv)
            open_groups = [w for w in by_id.values() if w["state"] == "open"]
            closed_groups = [w for w in by_id.values() if w["state"] == "closed"]
            need(len(open_groups) == 1 and not closed_groups, f"round {idx}: unexpected windows after merge: {by_id}")
            need(set(tabs).issubset(set(open_groups[0]["tabs"])), f"round {idx}: tabs lost in simultaneous merge")
            need(all(proc_alive(p) for p in pids), f"round {idx}: shell pid died in simultaneous merge")
            for t in tabs:
                srv.cli("kill", t)
            ca.close()
            cb.close()
            until(lambda: not windows_by_id(srv), "round cleanup", 5)
    finally:
        srv.close()


def check_wr5(suite: Suite) -> None:
    srv = spawn_server(suite, "WR5")
    try:
        srv.require_window_groups()
        c0, w0 = srv.open_window("orig", "new")
        tab = srv.open_tab(c0, name="only")
        pid = srv.pid_of(tab)
        close_window_group(c0, w0)

        c1 = srv.connect(owner=True)
        c2 = srv.connect(owner=True)
        barrier = threading.Barrier(2)
        replies: list[dict[str, Any]] = []

        def claim(conn: RawConn, cid: str) -> None:
            barrier.wait(timeout=5)
            replies.append(conn.exchange(3, "hello", client=cid, window=w0))

        t1 = threading.Thread(target=claim, args=(c1, "racer-1"))
        t2 = threading.Thread(target=claim, args=(c2, "racer-2"))
        t1.start()
        t2.start()
        t1.join(timeout=10)
        t2.join(timeout=10)

        oks = [r for r in replies if r.get("ok") is True]
        errs = [error_of(r) for r in replies if r.get("ok") is not True]
        need(len(oks) == 1 and len(errs) == 1, f"expected 1 winner and 1 conflict, got {replies}")
        need(
            errs[0] is not None and errs[0][0] == "conflict" and f"window {w0} is open in another window" in errs[0][1],
            f"loser reply wrong: {errs[0]}",
        )
        need(proc_alive(pid), "tab shell died during reopen race")
    finally:
        srv.close()


def check_wr6(suite: Suite) -> None:
    srv = spawn_server(suite, "WR6")
    try:
        srv.require_window_groups()
        keeper, _wk = srv.open_window("keeper", "new")
        srv.open_tab(keeper, name="stay")

        for idx in range(10):
            c0, w0 = srv.open_window(f"cl-{idx}", "new")
            t_a = srv.open_tab(c0, name=f"e{idx}-a")
            t_b = srv.open_tab(c0, name=f"e{idx}-b")
            pid_a, pid_b = srv.pid_of(t_a), srv.pid_of(t_b)
            close_window_group(c0, w0)

            c_end = srv.connect(owner=True)
            c_re = srv.connect(owner=True)
            barrier = threading.Barrier(2)
            out: dict[str, dict[str, Any]] = {}

            def run_end(
                b: threading.Barrier = barrier,
                res_map: dict[str, dict[str, Any]] = out,
                conn: RawConn = c_end,
                wid: str = w0,
            ) -> None:
                b.wait(timeout=5)
                res_map["end"] = conn.exchange(3, "window_end", window=wid)

            def run_reopen(
                b: threading.Barrier = barrier,
                res_map: dict[str, dict[str, Any]] = out,
                conn: RawConn = c_re,
                wid: str = w0,
            ) -> None:
                b.wait(timeout=5)
                res_map["reopen"] = conn.exchange(3, "window_reopen", window=wid)

            th1 = threading.Thread(target=run_end)
            th2 = threading.Thread(target=run_reopen)
            th1.start()
            th2.start()
            th1.join(timeout=10)
            th2.join(timeout=10)
            c_end.close()
            c_re.close()

            end_ok = out["end"].get("ok") is True
            reopen_ok = out["reopen"].get("ok") is True
            need(end_ok != reopen_ok, f"round {idx}: both succeeded or both failed: {out}")
            if reopen_ok:
                end_err = error_of(out["end"])
                need(end_err is not None and end_err[0] in {"invalid_request", "conflict"}, f"round {idx}: {out['end']}")
                need(proc_alive(pid_a) and proc_alive(pid_b), f"round {idx}: reopened window had killed shell")
                # Clean up the reopened group for next round.
                srv.cli("kill", t_a)
                srv.cli("kill", t_b)
            else:
                re_err = error_of(out["reopen"])
                need(re_err is not None and re_err[0] == "not_found", f"round {idx}: {out['reopen']}")
                need(
                    wait(lambda pa=pid_a, pb=pid_b: not proc_alive(pa) and not proc_alive(pb), 5),
                    f"round {idx}: window_end left shells alive",
                )
                need(w0 not in windows_by_id(srv), f"round {idx}: ended group still listed")
    finally:
        srv.close()


def make_repository(folder: Path) -> None:
    """A git repository with one commit, made with a git that reads no one's config."""
    folder.mkdir(parents=True, exist_ok=True)
    env = {
        "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
        "HOME": str(folder.parent),
        "GIT_CONFIG_NOSYSTEM": "1",
        "GIT_CONFIG_GLOBAL": "/dev/null",
        "GIT_AUTHOR_NAME": "Gate",
        "GIT_AUTHOR_EMAIL": "gate@example.invalid",
        "GIT_COMMITTER_NAME": "Gate",
        "GIT_COMMITTER_EMAIL": "gate@example.invalid",
    }
    for args in (("init", "-q", "-b", "main"), ("commit", "-q", "--allow-empty", "-m", "start")):
        subprocess.run(["git", "-C", str(folder), *args], env=env, check=True, capture_output=True)


def check_w17(suite: Suite) -> None:
    """The server's window titles (contract section 1.4) for windows made through the owner API, with no window
    process: the project's name inside a repository (a second window there numbered), outside any the first tab's
    name, else its folder's name."""
    srv = spawn_server(suite, "W17")
    try:
        srv.require_window_groups()
        repo = srv.home / "repo-x"
        make_repository(repo)
        named_folder = srv.home / "named-folder"
        plain_folder = srv.home / "plain-folder"
        named_folder.mkdir()
        plain_folder.mkdir()
        c1, w1 = srv.open_window("w17-repo", "new")
        srv.open_tab(c1, name="other-name", cwd=repo)
        c2, w2 = srv.open_window("w17-repo-2", "new")
        srv.open_tab(c2, cwd=repo)
        c3, w3 = srv.open_window("w17-named", "new")
        srv.open_tab(c3, name="named-tab", cwd=named_folder)
        c4, w4 = srv.open_window("w17-plain", "new")
        srv.open_tab(c4, cwd=plain_folder)
        want = {w1: "repo-x", w2: "repo-x 2", w3: "named-tab", w4: "plain-folder"}

        def titles() -> dict[str, Any]:
            by_id = windows_by_id(srv)
            return {wid: by_id.get(wid, {}).get("title") for wid in want}

        # A tab's project and folder come from the server's look, about a second after the shell starts.
        need(wait(lambda: titles() == want, 6), f"window titles: want {want}, got {titles()}")
    finally:
        srv.close()


CHECKS = {
    "W0": check_w0,
    "W2": check_w2,
    "W10": check_w10,
    "W11": check_w11,
    "W12": check_w12,
    "W13": check_w13,
    "W17": check_w17,
    "WB1": check_wb1,
    "WB2": check_wb2,
    "WB3": check_wb3,
    "WB4": check_wb4,
    "WB5": check_wb5,
    "WB6": check_wb6,
    "WB7": check_wb7,
    "WB8": check_wb8,
    "WB9": check_wb9,
    "WB10": check_wb10,
    "WL1": check_wl1,
    "WL2": check_wl2,
    "WL3": check_wl3,
    "WL4": check_wl4,
    "WL5": check_wl5,
    "WL6": check_wl6,
    "WR1": check_wr1,
    "WR2": check_wr2,
    "WR3": check_wr3,
    "WR4": check_wr4,
    "WR5": check_wr5,
    "WR6": check_wr6,
}


def main() -> int:
    parser = make_parser("Boltty multi-window server gate", ORDER)
    args = parser.parse_args()
    if args.fault and args.fault not in FAULTS:
        print(f"FAIL: unknown fault {args.fault!r}; known faults: {', '.join(FAULTS)}", flush=True)
        return 1
    suite = Suite("gate-windows-server", "BOLTTY_WINDOWS_SERVER_WORK", ORDER, NAMES, FAULTS, args)
    for cid in ORDER:
        if cid in suite.selected:
            suite.run_check(cid, lambda fn=CHECKS[cid]: fn(suite))
    return suite.finish()


if __name__ == "__main__":
    sys.exit(main())
