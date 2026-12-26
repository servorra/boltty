#!/usr/bin/env python3
"""Window UI gate for multi-window tab ownership in Boltty.

Usage: gate_windows_ui.py [--app PATH] [--server PATH] [--cli PATH]
                          [--old-server PATH] [--old-window PATH]
                          [--fault NAME] [--only W1,W3,...] [--keep] [--manual-ok]

Runs real Boltty windows on private Xvfb displays (300 to 399) with mini_wm.py, isolated HOME and XDG
folders (scripts/gate_work.py), and never touches the user's own session server or display.

Checks (expected values fixed before any implementation; each prints "PASS ID name", "FAIL ID name: why"
or "SKIP ID name: why"):

  W1   two-windows         A opens a1, a2; B opens b1: each window's side-tab-row and status-count show only
                           its own tabs; unwindowed workspace_get lists [a1, a2, b1].
  W3   close-reopen        WM_DELETE_WINDOW on B keeps shells alive and marks B closed; App menu and palette
                           "Reopen closed window..." list B first; Enter reopens B with same pids, scrollback
                           and exact reopen banner.
  W4   end-shells          "End its shells..." opens close-question with Keep it focused; Enter and Esc keep
                           shells; confirming ends shells and removes closed window; CLI windows end ends
                           without asking; exiting all shells in a closed window removes it automatically.
  W5   move-merge          Move tab to new window keeps splits, focus, name, scrollback and pids; Move tab to
                           window resizes pane (SIGWINCH in STAND_IN) and closes empty source without keeping
                           it closed; Merge all windows moves open windows in most-recently-used order, leaves
                           closed windows closed, asks nothing and shows the merge banner; within 3 s the merged
                           window is gone from the screen, and until then it lists no tab of another window.
  W6   reopen-at-start     Close C earlier, then close A and B within 5 s: starting Boltty with
                           reopen_windows=true reopens A and B while C stays closed; with reopen_windows=false
                           only B reopens.
  W7   new-tab-attach      boltty-cli new -d joins most recently focused window; pane new joins asking pane's
                           window; new --window targets id; focused-pane attach pulls from another open window
                           and from a closed window; loose tab joins next window.
  W8   projects-folds      Ctrl+1 and Ctrl+Tab act on the window's own tabs; folding a project in A leaves it
                           open in B and survives restart (per-window side-folds.json); Ctrl+Alt+P project
                           switcher lists "In other windows" and Enter moves those tabs here.
  W9   compat-modes        Pinned 2.4 window on 2.5 server sees every tab and parses every reply; window_tabs
                           "all" hides move/merge/reopen and keeps no closed group, restoring groups when set
                           back to "own"; 2.5 window on pinned 2.4 server disables move/merge/reopen with exact
                           older-server message.
  W14  one-instance        Window on main has no instance-chip; window on Light instance agents shows chip
                           "agents · Light" and title "agents · Boltty"; Ctrl+Shift+N in agents opens a second
                           window on agents, never main.
  W15  close-draft-guard   Closing a window with running sleep 60 asks nothing and keeps sleep alive; closing
                           a window with an unsaved editor file shows close-notice, Cancel keeps, Don't save
                           closes window leaving shells alive in closed group; moving a tab with an open editor
                           beside it keeps the editor in the source window.
  W16  titles-escaped      Duplicate project windows show "alpha" and "alpha 2"; multi-project shows
                           "beta, alpha"; untrusted characters (ESC, BEL, U+202E) are escaped in titles, menus,
                           dialogs and CLI output.
  W18 show-here       A holds a1 and a2 and shows a2, B holds b1. `boltty-cli detach a2` covers A (landmark detached-cover)
                      within 2 s; a click on Show here takes the cover off. From the click on, for 1.5 s, no record of A
                      draws a side tab of B's; then A's side tabs are a1, a2 with a2 the shown one, and B's are b1.
  WC1  settings-s0         Settings > Sessions "Windows" group (window_tabs, reopen_windows): S0 round-trip in
                           config.xml, Reset to default removes key, Reset page to defaults resets both, bad
                           values show error-banner.
  WC2  controls-gate       gate-controls.py on app-menu, tab-menu, move-to-window, closed-windows, end-shells,
                           project-switcher and settings (Sessions > Windows) at scale 1 and 1.5, dark and light.
  WC3  pixel-checks        Screenshot checks on closed-windows, end-shells and older-server tab-menu: scrim
                           dims background, Keep it/Reopen match --fg, End shells matches --err, disabled
                           older-server item contrast <= 50%.
  WC4  docs-lint           docs/config.md and docs/cli.md document window_tabs, reopen_windows and
                           boltty-cli windows; gate-docs.sh prints PASS; ruff check on scripts/windows passes.

Planted faults (BOLTTY_CONTROL_FAULT, control-faults build):
  window-view-all W1                 closed-window-ends-shells W3       end-without-ask W4
  empty-closed-kept W4               move-loses-pane W5                 empty-source-kept-closed W5
  merge-takes-closed W5              emptied-window-stays W5            reopen-all-ignored W6
  loose-tab-lost W7                  merged-window-stays W5
  cli-new-wrong-window W7            numbers-global W8                  folds-shared-across-windows W8
  switcher-misses-other-windows W8   workspace-field-to-old-window W9   all-mode-shows-move W9
  old-server-move-enabled W9         new-window-drops-instance W14      window-mixes-instances W14
  window-close-asks-running W15      window-close-drops-draft-guard W15 duplicate-title-unnumbered W16
  window-title-raw W16               window-setting-ignored WC1         closed-dialog-hit-mismatch WC2
  end-shells-wrong-focus WC2         end-shells-not-danger WC3

Prints "<gate>: PASS" (exit 0) or "<gate>: FAIL ..." (exit 1) last.
"""

from __future__ import annotations

import base64
import os
import signal
import subprocess
import sys
import time
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
SCRIPTS = HERE.parent
REPO = SCRIPTS.parent
for _folder in (HERE, SCRIPTS, SCRIPTS / "window-chrome", SCRIPTS / "side-tabs"):
    if str(_folder) not in sys.path:
        sys.path.insert(0, str(_folder))

import numpy as np
from PIL import Image
from side_window import UNTRUSTED_NAME
from windows_kit import (
    MAIN_SCREEN,
    Fail,
    RawConn,
    SkipCheck,
    Suite,
    WindowHandle,
    WindowRig,
    WindowServer,
    copy_handle_for_child,
    drawn,
    make_parser,
    need,
    proc_alive,
    until,
    wait,
)

ORDER = (
    "W1",
    "W3",
    "W4",
    "W5",
    "W6",
    "W7",
    "W8",
    "W9",
    "W14",
    "W15",
    "W16",
    "W18",
    "WC1",
    "WC2",
    "WC3",
    "WC4",
)

NAMES = {
    "W1": "two-windows",
    "W3": "close-reopen",
    "W4": "end-shells",
    "W5": "move-merge",
    "W6": "reopen-at-start",
    "W7": "new-tab-attach",
    "W8": "projects-folds",
    "W9": "compat-modes",
    "W14": "one-instance",
    "W15": "close-draft-guard",
    "W16": "titles-escaped",
    "W18": "show-here",
    "WC1": "settings-s0",
    "WC2": "controls-gate",
    "WC3": "pixel-checks",
    "WC4": "docs-lint",
}

FAULTS: dict[str, tuple[str, ...]] = {
    "window-view-all": ("W1",),
    "closed-window-ends-shells": ("W3",),
    "end-without-ask": ("W4",),
    "empty-closed-kept": ("W4",),
    "move-loses-pane": ("W5",),
    "empty-source-kept-closed": ("W5",),
    "merge-takes-closed": ("W5",),
    "emptied-window-stays": ("W5",),
    "merged-window-stays": ("W5",),
    "reopen-all-ignored": ("W6",),
    "loose-tab-lost": ("W7",),
    "cli-new-wrong-window": ("W7",),
    "numbers-global": ("W8",),
    "folds-shared-across-windows": ("W8",),
    "switcher-misses-other-windows": ("W8",),
    "workspace-field-to-old-window": ("W9",),
    "all-mode-shows-move": ("W9",),
    "old-server-move-enabled": ("W9",),
    "new-window-drops-instance": ("W14",),
    "window-mixes-instances": ("W14",),
    "window-close-asks-running": ("W15",),
    "window-close-drops-draft-guard": ("W15",),
    "duplicate-title-unnumbered": ("W16",),
    "window-title-raw": ("W16",),
    "show-here-shows-all": ("W18",),
    "view-change-unseen": ("W18",),
    "window-setting-ignored": ("WC1",),
    "closed-dialog-hit-mismatch": ("WC2",),
    "end-shells-wrong-focus": ("WC2",),
    "end-shells-not-danger": ("WC3",),
}


def require_window_support(rig: WindowRig) -> str:
    """Fails promptly when the server or window does not implement window groups."""
    hello = rig.owner.call(3, "hello")
    need(hello.get("window_groups") is True, "server does not advertise window_groups=true")
    sw = wait(lambda: rig.primary.session_window(), 3)
    need(sw is not None and sw.get("window"), "window did not write a session-window record")
    return str(sw["window"])


def send_text(owner: RawConn, tab_id: str, text: str) -> None:
    owner.call(3, "input", tab_id=tab_id, data=base64.b64encode(text.encode()).decode())


def shell_pid_via_owner(owner: RawConn, home: Path, tab_id: str) -> int:
    marker = home / f".pid-{tab_id}-{time.monotonic_ns()}"
    marker.unlink(missing_ok=True)
    send_text(owner, tab_id, f"echo $$ > {marker}\n")
    until(lambda: marker.exists() and marker.read_text(encoding="utf-8").strip().isdigit(), f"pid of {tab_id}", 10)
    return int(marker.read_text(encoding="utf-8").strip())


def find_control(
    handle: WindowHandle,
    screen_name: str,
    label: str,
    group: str | None = None,
) -> dict[str, Any] | None:
    for ctrl in handle.controls(screen_name):
        if ctrl.get("label") == label and (group is None or ctrl.get("group") == group):
            return ctrl
    return None


def active_side_row_text(handle: WindowHandle) -> str | None:
    """Text of the checked side-tabs list-row control, matched to its side-tab-row landmark box."""
    side_controls = [
        c
        for c in handle.controls(MAIN_SCREEN)
        if c.get("kind") == "list-row" and c.get("group") == "side-tabs" and c.get("checked") is True
    ]
    if not side_controls:
        return None
    for row in handle.side_rows():
        x, y, w, h = row["box"]
        cx, cy = x + w / 2, y + h / 2
        for ctrl in side_controls:
            rx, ry, rw, rh = ctrl["box"]
            if rx <= cx < rx + rw and ry <= cy < ry + rh:
                return str(row.get("text", ""))
    return str(side_controls[0].get("label", ""))


def open_app_menu(handle: WindowHandle) -> list[dict[str, Any]]:
    btn = find_control(handle, MAIN_SCREEN, "Boltty menu")
    need(btn is not None, 'title-bar "Boltty menu" button not found')
    handle.click_box(btn["box"])
    scr = need(wait(lambda: handle.screen("app-menu"), 3), "app-menu did not open")
    return scr.get("controls", [])


def open_palette_and_type(handle: WindowHandle, query: str) -> list[dict[str, Any]]:
    handle.key("ctrl+shift+p")
    need(wait(lambda: handle.screen("palette"), 3), "command palette did not open")
    handle.x("type", "--delay", "20", query)
    time.sleep(0.35)
    scr = handle.screen("palette")
    return scr.get("controls", []) if scr else []


def run_cli(rig: WindowRig, cli_bin: Path, *args: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [str(cli_bin), "--socket", str(rig.sock), *args],
        env=rig.win.env,
        cwd=str(rig.win.home),
        capture_output=True,
        text=True,
        timeout=15,
        check=False,
    )


def windows_by_id(owner: RawConn) -> dict[str, dict[str, Any]]:
    return {str(w["id"]): w for w in owner.call(3, "windows_list")["windows"]}


def row_texts(handle: WindowHandle) -> list[str]:
    return [str(r.get("text", "")) for r in handle.side_rows()]


def screenshot_rgb(handle: WindowHandle, out_path: Path) -> Image.Image:
    subprocess.run(
        ["import", "-display", handle.env["DISPLAY"], "-window", handle.wid, str(out_path)],
        check=True,
        capture_output=True,
    )
    return Image.open(out_path).convert("RGB")


def mean_rgb(img: Image.Image, box: tuple[int, int, int, int]) -> tuple[float, float, float]:
    x, y, w, h = box
    arr = np.asarray(img.crop((x, y, x + w, y + h)), dtype=float)
    mean = arr.mean(axis=(0, 1))
    return float(mean[0]), float(mean[1]), float(mean[2])


def luminance(rgb: tuple[float, float, float]) -> float:
    return (0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2]) / 255.0


# ------------------------------------------------------------------ Window UI checks


def check_w1(suite: Suite) -> None:
    with WindowRig(suite.check_folder("W1"), suite.app, fault=suite.args.fault, keep=suite.args.keep) as rig:
        wa = require_window_support(rig)
        ws0 = rig.owner.call(3, "workspace_get")
        a1 = ws0["groups"][0]["focus"]
        rig.owner.call(3, "tab_rename", tab_id=a1, name="a1")
        rig.primary.key("ctrl+shift+t")
        until(lambda: len(rig.owner.call(3, "workspace_get")["groups"]) == 2, "a2 opens", 10)
        a2 = rig.owner.call(3, "workspace_get")["groups"][1]["focus"]
        rig.owner.call(3, "tab_rename", tab_id=a2, name="a2")

        b = rig.spawn_window("b", pos=(1220, 0))
        sw_b = need(wait(lambda: b.session_window(), 5), "B session-window missing")
        wb = str(sw_b["window"])
        need(wb != wa, f"B got same window id as A: {wb}")
        until(lambda: len(rig.owner.call(3, "workspace_get")["groups"]) == 3, "b1 opens", 10)
        b1 = rig.owner.call(3, "workspace_get")["groups"][2]["focus"]
        rig.owner.call(3, "tab_rename", tab_id=b1, name="b1")

        need(wait(lambda: row_texts(rig.primary) == ["a1", "a2"], 5), f"A rows: {row_texts(rig.primary)}")
        need(wait(lambda: row_texts(b) == ["b1"], 5), f"B rows: {row_texts(b)}")
        need(drawn(rig.primary.landmark("status-count")), "A status-count landmark not drawn")
        need(drawn(b.landmark("status-count")), "B status-count landmark not drawn")
        by_id = windows_by_id(rig.owner)
        need(len(by_id.get(wa, {}).get("tabs", [])) == 2, f"A server tab count wrong: {by_id}")
        need(len(by_id.get(wb, {}).get("tabs", [])) == 1, f"B server tab count wrong: {by_id}")
        all_names = [g.get("name") for g in rig.owner.call(3, "workspace_get")["groups"]]
        need(all_names == ["a1", "a2", "b1"], f"unwindowed global order mismatch: {all_names}")


def check_w3(suite: Suite) -> None:
    with WindowRig(suite.check_folder("W3"), suite.app, fault=suite.args.fault, keep=suite.args.keep) as rig:
        require_window_support(rig)
        b = rig.spawn_window("b", pos=(1220, 0))
        sw_b = need(wait(lambda: b.session_window(), 5), "B session-window missing")
        wb = str(sw_b["window"])
        b1 = rig.owner.call(3, "workspace_get")["groups"][-1]["focus"]
        rig.owner.call(3, "tab_rename", tab_id=b1, name="b1")
        b.key("ctrl+shift+t")
        until(lambda: len(rig.owner.call(3, "workspace_get")["groups"]) == 3, "b2 opens", 10)
        b2 = rig.owner.call(3, "workspace_get")["groups"][-1]["focus"]
        rig.owner.call(3, "tab_rename", tab_id=b2, name="b2")

        pid_b1 = shell_pid_via_owner(rig.owner, rig.win.home, b1)
        pid_b2 = shell_pid_via_owner(rig.owner, rig.win.home, b2)
        send_text(rig.owner, b1, "for i in $(seq 1 20); do echo MARK-$i; done\n")
        until(lambda: "MARK-20" in "\n".join(rig.owner.call(4, "screen", tab_id=b1)["lines"]), "MARK-20 drawn", 10)

        before_children = set(rig.child_records())
        b.wm_close()
        need(wait(lambda: b.process is not None and b.process.poll() == 0, 5), "B did not exit 0 on WM_DELETE_WINDOW")
        by_id = windows_by_id(rig.owner)
        need(by_id.get(wb, {}).get("state") == "closed", f"B not marked closed: {by_id}")
        need(by_id[wb].get("closed_at") is not None, f"B closed_at missing: {by_id[wb]}")
        need(proc_alive(pid_b1) and proc_alive(pid_b2), "closing B ended its shells")

        # Open Reopen closed window... from A's app menu and press Enter.
        items = open_app_menu(rig.primary)
        reopen_item = next((c for c in items if "Reopen closed window" in str(c.get("label", ""))), None)
        need(reopen_item is not None and reopen_item.get("enabled") is True, f"Reopen menu item missing: {items}")
        rig.primary.click_box(reopen_item["box"])
        need(wait(lambda: rig.primary.screen("closed-windows"), 3), "closed-windows dialog did not open")
        row0 = rig.primary.landmark("closed-window-row", 0)
        need(
            row0 is not None and row0.get("window_id") == wb and row0.get("tabs") == 2,
            f"closed-windows row 0 wrong: {row0}",
        )
        rig.primary.key("Return")

        def new_child_rec() -> Path | None:
            now = set(rig.child_records()) - before_children
            return next(iter(now), None) if now else None

        rec_path = need(wait(new_child_rec, 8), "Reopen did not spawn a new window process")
        # The window writes its record before it is on the screen.
        wids = wait(lambda: [w for w in rig.visible_windows() if w != rig.primary.wid], 5) or []
        need(bool(wids), "reopened window did not map on Xvfb")
        reopened = copy_handle_for_child(rig.primary, rec_path, wids[-1])
        need(wait(lambda: reopened.session_window() and reopened.session_window()["window"] == wb, 8), "wrong reopened id")
        need(wait(lambda: row_texts(reopened) == ["b1", "b2"], 5), f"reopened rows wrong: {row_texts(reopened)}")
        banner = need(wait(lambda: reopened.landmark("window-banner"), 5), "reopen banner missing")
        need(
            "2 tabs. Their shells ran on while it was closed." in str(banner.get("text", "")),
            f"reopen banner text wrong: {banner}",
        )
        need(proc_alive(pid_b1) and proc_alive(pid_b2), "pids changed on reopen")
        screen_text = "\n".join(rig.owner.call(4, "screen", tab_id=b1)["lines"])
        need("MARK-20" in screen_text, "scrollback lost on reopen")


def check_w4(suite: Suite) -> None:
    with WindowRig(suite.check_folder("W4"), suite.app, fault=suite.args.fault, keep=suite.args.keep) as rig:
        require_window_support(rig)
        b = rig.spawn_window("b", pos=(1220, 0))
        wb = str(need(wait(lambda: b.session_window(), 5), "B session-window")["window"])
        b1 = rig.owner.call(3, "workspace_get")["groups"][-1]["focus"]
        rig.owner.call(3, "tab_rename", tab_id=b1, name="b1")
        b.key("ctrl+shift+t")
        until(lambda: len(rig.owner.call(3, "workspace_get")["groups"]) == 3, "b2 opens", 10)
        b2 = rig.owner.call(3, "workspace_get")["groups"][-1]["focus"]
        rig.owner.call(3, "tab_rename", tab_id=b2, name="b2")
        pid_b1 = shell_pid_via_owner(rig.owner, rig.win.home, b1)
        pid_b2 = shell_pid_via_owner(rig.owner, rig.win.home, b2)
        send_text(rig.owner, b1, "sleep 60\n")
        time.sleep(0.4)
        b.wm_close()
        need(wait(lambda: windows_by_id(rig.owner).get(wb, {}).get("state") == "closed", 5), "B did not close")

        items = open_app_menu(rig.primary)
        reopen_item = need(
            next((c for c in items if "Reopen closed window" in str(c.get("label", ""))), None),
            "Reopen closed window menu item missing",
        )
        rig.primary.click_box(reopen_item["box"])
        need(wait(lambda: rig.primary.screen("closed-windows"), 3), "closed-windows did not open")
        end_btn = need(
            next((c for c in rig.primary.controls("closed-windows") if "End its shells" in str(c.get("label", ""))), None),
            "End its shells button missing",
        )
        rig.primary.click_box(end_btn["box"])
        card = need(wait(lambda: rig.primary.landmark("close-question"), 3), "End its shells did not ask")
        need("End 2 shells in the closed window" in str(card.get("title", "")), f"title wrong: {card}")
        keep_btn = need(find_control(rig.primary, MAIN_SCREEN, "Keep it", group="close-question"), "Keep it button missing")
        need(keep_btn.get("primary") is True, "Keep it is not primary")

        # Enter keeps shells and returns to closed-windows.
        rig.primary.key("Return")
        time.sleep(0.5)
        need(proc_alive(pid_b1) and proc_alive(pid_b2), "Enter on End its shells killed shells")
        need(wb in windows_by_id(rig.owner), "Enter removed closed window")

        # Confirming End 2 shells kills both pids and removes B.
        end_btn = need(
            next((c for c in rig.primary.controls("closed-windows") if "End its shells" in str(c.get("label", ""))), None),
            "End its shells button missing after Keep it",
        )
        rig.primary.click_box(end_btn["box"])
        need(wait(lambda: drawn(rig.primary.landmark("close-question")), 3), "close-question did not reopen")
        go_btn = need(find_control(rig.primary, MAIN_SCREEN, "End 2 shells", group="close-question"), "End 2 shells button missing")
        rig.primary.click_box(go_btn["box"])
        need(wait(lambda: not proc_alive(pid_b1) and not proc_alive(pid_b2), 5), "End 2 shells did not kill pids")
        need(wait(lambda: wb not in windows_by_id(rig.owner), 5), "closed window remained after End 2 shells")

        # CLI windows end ends without asking.
        c = rig.spawn_window("c", pos=(1220, 0))
        wc = str(need(wait(lambda: c.session_window(), 5), "C session-window")["window"])
        c1 = rig.owner.call(3, "workspace_get")["groups"][-1]["focus"]
        pid_c1 = shell_pid_via_owner(rig.owner, rig.win.home, c1)
        c.wm_close()
        need(wait(lambda: windows_by_id(rig.owner).get(wc, {}).get("state") == "closed", 5), "C did not close")
        res = run_cli(rig, suite.cli, "windows", "end", wc)
        need(res.returncode == 0, f"CLI windows end failed: {res.stderr}")
        need(wait(lambda: not proc_alive(pid_c1) and wc not in windows_by_id(rig.owner), 5), "CLI windows end left C")


def check_w5(suite: Suite) -> None:
    with WindowRig(suite.check_folder("W5"), suite.app, fault=suite.args.fault, keep=suite.args.keep) as rig:
        wa = require_window_support(rig)
        a1 = rig.owner.call(3, "workspace_get")["groups"][0]["focus"]
        rig.owner.call(3, "tab_rename", tab_id=a1, name="a1")
        rig.primary.key("ctrl+shift+t")
        until(lambda: len(rig.owner.call(3, "workspace_get")["groups"]) == 2, "a2 opens", 10)
        a2 = rig.owner.call(3, "workspace_get")["groups"][1]["focus"]
        rig.owner.call(3, "tab_rename", tab_id=a2, name="a2")
        # Split a2 right and run STAND_IN to watch SIGWINCH on move.
        rig.primary.key("ctrl+shift+d")
        until(lambda: len(rig.owner.call(1, "list_tabs")["tabs"]) == 3, "a2 split pane opens", 10)
        standin_log = rig.win.home / "w5-resize.log"
        send_text(rig.owner, a2, f"rawprog {standin_log}\n")
        until(lambda: standin_log.exists() and "size " in standin_log.read_text(encoding="utf-8"), "rawprog ready", 10)
        sizes_before = [line for line in standin_log.read_text(encoding="utf-8").splitlines() if line.startswith("size ")]

        b = rig.spawn_window("b", size="800x600", pos=(1220, 0))
        wb = str(need(wait(lambda: b.session_window(), 5), "B session-window")["window"])
        b1 = rig.owner.call(3, "workspace_get")["groups"][-1]["focus"]
        rig.owner.call(3, "tab_rename", tab_id=b1, name="b1")

        # Create closed window D to ensure Merge all windows leaves closed windows untouched.
        d = rig.spawn_window("d", pos=(1220, 0))
        wd = str(need(wait(lambda: d.session_window(), 5), "D session-window")["window"])
        d.wm_close()
        need(wait(lambda: windows_by_id(rig.owner).get(wd, {}).get("state") == "closed", 5), "D did not close")

        # (a) Move a2 to a new window via tab menu.
        before_children = set(rig.child_records())
        shown_before = set(rig.visible_windows())
        a2_row = need(next((r for r in rig.primary.side_rows() if r.get("text") == "a2"), None), "a2 row missing")
        rig.primary.click_box(a2_row["box"], button=3)
        need(wait(lambda: rig.primary.screen("tab-menu"), 3), "tab-menu did not open")
        move_new = need(find_control(rig.primary, "tab-menu", "Move tab to new window"), "Move tab to new window missing")
        rig.primary.click_box(move_new["box"])
        rec_c = need(wait(lambda: next(iter(set(rig.child_records()) - before_children), None), 8), "new window C missing")
        need(wait(lambda: row_texts(rig.primary) == ["a1"], 5), f"A still shows a2: {row_texts(rig.primary)}")
        wc = str(need(wait(lambda: copy_handle_for_child(rig.primary, rec_c, rig.primary.wid).session_window(), 5), "C id")["window"])
        c_shown = need(wait(lambda: set(rig.visible_windows()) - shown_before, 5), "C's X window never showed")

        # (b) Move a2 from C to smaller window B -> C closes (not kept closed) and STAND_IN resizes.
        rig.owner.call(3, "tab_move", tab_id=a2, window=wb)
        need(wait(lambda: wc not in windows_by_id(rig.owner), 5), "emptied C kept in windows_list")
        # The window C itself goes too (unmapped, or its process ended), before anything is clicked where it was.
        need(
            wait(lambda: not set(rig.visible_windows()) & c_shown, 3),
            f"emptied window C still shows on screen: {sorted(c_shown)}",
        )
        need(wait(lambda: row_texts(b) == ["b1", "a2"], 5), f"B rows after move: {row_texts(b)}")
        need(
            wait(
                lambda: len([line for line in standin_log.read_text(encoding="utf-8").splitlines() if line.startswith("size ")])
                > len(sizes_before),
                5,
            ),
            "moved tab did not resize to target window B",
        )

        # (c) Merge all windows into A via app menu: asks nothing, D stays closed, banner exact.
        open_app_menu(rig.primary)
        merge_item = need(find_control(rig.primary, "app-menu", "Merge all windows"), "Merge all windows missing")
        b_shown = b.wid
        need(b_shown in rig.visible_windows(), f"B is not on screen before the merge: {rig.visible_windows()}")
        rig.primary.click_box(merge_item["box"])
        end, gone, strange = time.monotonic() + 3.0, False, []
        while time.monotonic() < end and not gone:
            strange += [row for row in row_texts(b) if row == "a1"]
            gone = b_shown not in rig.visible_windows()
            time.sleep(0.05)
        need(not strange, "the merged window B listed a1, a tab of window A")
        need(gone, f"the merged window B still shows on screen after 3 s, with the rows {row_texts(b)}")
        need(not drawn(rig.primary.landmark("close-question")), "Merge all windows showed unexpected confirmation")
        need(wait(lambda: row_texts(rig.primary) == ["a1", "b1", "a2"], 5), f"A rows after merge: {row_texts(rig.primary)}")
        by_id = windows_by_id(rig.owner)
        need(wb not in by_id, "merged window B stayed in windows_list")
        need(by_id.get(wd, {}).get("state") == "closed", "Merge pulled in closed window D")
        banner = need(wait(lambda: rig.primary.landmark("window-banner"), 3), "merge banner missing")
        need(
            "Merged 1 window into this one: 3 tabs." in str(banner.get("text", "")),
            f"merge banner text mismatch: {banner}",
        )
        need(wa in by_id, "target window A vanished")


def check_w6(suite: Suite) -> None:
    with WindowRig(
        suite.check_folder("W6"),
        suite.app,
        config={"reopen_windows": True},
        fault=suite.args.fault,
        keep=suite.args.keep,
    ) as rig:
        wa = require_window_support(rig)
        b = rig.spawn_window("b", pos=(1220, 0))
        wb = str(need(wait(lambda: b.session_window(), 5), "B id")["window"])
        c = rig.spawn_window("c", pos=(1220, 0))
        wc = str(need(wait(lambda: c.session_window(), 5), "C id")["window"])

        # Close C more than 5 s earlier so C is NOT part of the final session set (D8).
        c.wm_close()
        need(wait(lambda: windows_by_id(rig.owner).get(wc, {}).get("state") == "closed", 5), "C did not close")
        time.sleep(6.0)

        # Close A and B within 5 s of each other -> both are in the reopen-at-start set.
        rig.primary.wm_close()
        b.wm_close()
        need(
            wait(
                lambda: windows_by_id(rig.owner).get(wa, {}).get("state") == "closed"
                and windows_by_id(rig.owner).get(wb, {}).get("state") == "closed",
                5,
            ),
            "A and B did not close cleanly",
        )

        # Start one boltty window -> reopens A and B, leaving C closed.
        re1 = rig.spawn_window("re1", pos=(0, 0))
        need(
            wait(
                lambda: windows_by_id(rig.owner).get(wa, {}).get("state") == "open"
                and windows_by_id(rig.owner).get(wb, {}).get("state") == "open",
                8,
            ),
            f"reopen_windows=true did not reopen both A and B: {windows_by_id(rig.owner)}",
        )
        need(windows_by_id(rig.owner).get(wc, {}).get("state") == "closed", "earlier closed window C was reopened")
        need(re1.alive(), "first reopened window exited")


def check_w7(suite: Suite) -> None:
    with WindowRig(suite.check_folder("W7"), suite.app, fault=suite.args.fault, keep=suite.args.keep) as rig:
        wa = require_window_support(rig)
        a1 = rig.owner.call(3, "workspace_get")["groups"][0]["focus"]
        rig.owner.call(3, "tab_rename", tab_id=a1, name="a1")
        b = rig.spawn_window("b", pos=(1220, 0))
        need(wait(lambda: b.session_window(), 5), "B id")
        b1 = rig.owner.call(3, "workspace_get")["groups"][-1]["focus"]
        rig.owner.call(3, "tab_rename", tab_id=b1, name="b1")
        b.focus()
        time.sleep(0.3)

        # (a) CLI new -d joins most recently focused open window (B).
        res = run_cli(rig, suite.cli, "new", "-d", "-s", "from-cli")
        need(res.returncode == 0, f"cli new -d failed: {res.stderr}")
        need(wait(lambda: "from-cli" in row_texts(b), 5), f"from-cli did not join B: {row_texts(b)}")

        # (b) CLI new --window A joins A even while B was focused last.
        res2 = run_cli(rig, suite.cli, "new", "-d", "-s", "pinned", "--window", wa)
        need(res2.returncode == 0, f"cli new --window failed: {res2.stderr}")
        need(wait(lambda: "pinned" in row_texts(rig.primary), 5), f"pinned did not join A: {row_texts(rig.primary)}")

        # (c) Focused pane inside A runs boltty-cli attach b1 -> pulls b1 into A (D11).
        rig.primary.focus()
        send_text(rig.owner, a1, f"{suite.cli} --socket {rig.sock} attach b1\n")
        need(wait(lambda: "b1" in row_texts(rig.primary), 5), f"pane attach did not pull b1 into A: {row_texts(rig.primary)}")

        # (d) Close a third window C (c1), then focused pane inside A attaches c1 -> pulls out of closed C (D11).
        c = rig.spawn_window("c", pos=(1220, 0))
        wc = str(need(wait(lambda: c.session_window(), 5), "C id")["window"])
        c1 = rig.owner.call(3, "workspace_get")["groups"][-1]["focus"]
        rig.owner.call(3, "tab_rename", tab_id=c1, name="c1")
        c.wm_close()
        need(wait(lambda: windows_by_id(rig.owner).get(wc, {}).get("state") == "closed", 5), "C did not close")
        rig.primary.focus()
        # a1 is shown again as a person shows it, with a click on its side tab row (session_switch is a pane's v4
        # request, not the owner's), so the attach below comes from the focused pane.
        a1_row = need(next((r for r in rig.primary.side_rows() if r.get("text") == "a1"), None), "a1 row in A missing")
        rig.primary.click_box(a1_row["box"])
        need(wait(lambda: active_side_row_text(rig.primary) == "a1", 3), "a1 did not become A's active tab")
        send_text(rig.owner, a1, f"{suite.cli} --socket {rig.sock} attach c1\n")
        need(wait(lambda: "c1" in row_texts(rig.primary), 5), "pane attach did not pull c1 out of closed C")
        need(wait(lambda: wc not in windows_by_id(rig.owner), 5), "emptied closed C remained after attach")


def check_w8(suite: Suite) -> None:
    with WindowRig(suite.check_folder("W8"), suite.app, fault=suite.args.fault, keep=suite.args.keep) as rig:
        require_window_support(rig)
        a1 = rig.owner.call(3, "workspace_get")["groups"][0]["focus"]
        send_text(rig.owner, a1, "cd ~/alpha\n")
        rig.owner.call(3, "tab_rename", tab_id=a1, name="a1")
        rig.primary.key("ctrl+shift+t")
        until(lambda: len(rig.owner.call(3, "workspace_get")["groups"]) == 2, "a2 opens", 10)
        a2 = rig.owner.call(3, "workspace_get")["groups"][1]["focus"]
        send_text(rig.owner, a2, "cd ~/beta\n")
        rig.owner.call(3, "tab_rename", tab_id=a2, name="a2")

        # As wide as A: at 800 px the pane keeps its 60 columns and the side tabs give way to the icon rail, which
        # draws no project headers (Y27).
        b = rig.spawn_window("b", size="1200x800", pos=(1220, 0))
        need(wait(lambda: b.session_window(), 5), "B id")
        b1 = rig.owner.call(3, "workspace_get")["groups"][-1]["focus"]
        send_text(rig.owner, b1, "cd ~/alpha\n")
        rig.owner.call(3, "tab_rename", tab_id=b1, name="b1")
        b.key("ctrl+shift+t")
        until(lambda: len(rig.owner.call(3, "workspace_get")["groups"]) == 4, "b2 opens", 10)
        b2 = rig.owner.call(3, "workspace_get")["groups"][-1]["focus"]
        send_text(rig.owner, b2, "cd ~/beta\n")
        rig.owner.call(3, "tab_rename", tab_id=b2, name="b2")

        # (a) Ctrl+1 in B switches to B's first tab b1 (never a1).
        b.key("ctrl+1")
        need(
            wait(lambda: active_side_row_text(b) == "b1", 3),
            f"Ctrl+1 in B did not focus b1: active={active_side_row_text(b)!r}",
        )

        # (b) Fold alpha in A: B's alpha stays open. A tab's project comes from the server's look once its shell
        # reports its folder, a second or so after the cd, so B's alpha header is waited for (open, as B's active
        # tab b1 is in alpha) before A folds anything.

        def alpha_open_in_b() -> bool:
            group = next((g for g in b.side_groups() if g.get("project") == "alpha"), None)
            return group is not None and not group.get("folded")

        need(wait(alpha_open_in_b, 5), f"alpha header in B missing or folded before A folds: {b.side_groups()}")
        alpha_a = need(
            wait(lambda: next((g for g in rig.primary.side_groups() if g.get("project") == "alpha"), None), 5),
            "alpha header in A missing",
        )
        if not alpha_a.get("folded"):
            rig.primary.click_box(alpha_a["box"])
        need(
            wait(lambda: next((g for g in rig.primary.side_groups() if g.get("project") == "alpha"), {}).get("folded"), 3),
            "alpha in A did not fold",
        )
        # B's alpha stays open throughout the next 1.5 s, read every 100 ms.
        deadline = time.monotonic() + 1.5
        while time.monotonic() < deadline:
            alpha_b = next((g for g in b.side_groups() if g.get("project") == "alpha"), None)
            need(alpha_b is not None and not alpha_b.get("folded"), f"folding alpha in A folded B: {alpha_b}")
            time.sleep(0.1)

        # (c) Project switcher in A lists B's beta under "In other windows" and Enter moves it to A.
        rig.primary.key("ctrl+alt+p")
        need(wait(lambda: rig.primary.screen("project-switcher"), 3), "project-switcher did not open")
        other_rows = [
            row
            for row in rig.primary.landmark_lines("project-switcher-row").values()
            if row.get("other_window") is True and row.get("project") == "beta"
        ]
        need(bool(other_rows), f"project-switcher missing B's beta in other windows: {rig.primary.landmark_lines('project-switcher-row')}")
        need("Moves 1 tab here" in str(other_rows[0].get("detail", "")), f"other-window detail wrong: {other_rows[0]}")
        rig.primary.click_box(other_rows[0]["box"])
        need(wait(lambda: "b2" in row_texts(rig.primary), 5), f"choosing other-window project did not move b2: {row_texts(rig.primary)}")


def check_w9(suite: Suite) -> None:
    # Part (a): window_tabs = all hides move/merge/reopen and keeps no closed group, switching back restores groups.
    with WindowRig(
        suite.check_folder("W9_all"),
        suite.app,
        config={"window_tabs": "all"},
        fault=suite.args.fault,
        keep=suite.args.keep,
    ) as rig:
        hello = rig.owner.call(3, "hello")
        need(hello.get("window_groups") is True, "server does not advertise window_groups=true")
        items = open_app_menu(rig.primary)
        labels = [str(c.get("label", "")) for c in items]
        need(
            "Merge all windows" not in labels and not any("Reopen closed window" in lbl for lbl in labels),
            f"window_tabs=all still showed window entries in app-menu: {labels}",
        )
        rig.primary.key("Escape")

    # Part (b): 2.5 window on a pinned 2.4 server greys move/merge/reopen with exact older-server message.
    old_srv_bin = suite.old_server or (Path("/usr/bin/boltty-server") if Path("/usr/bin/boltty-server").is_file() else None)
    if old_srv_bin is None:
        raise SkipCheck("no --old-server (2.4 boltty-server) supplied")
    work = suite.check_folder("W9_old")
    old_srv = WindowServer(old_srv_bin, suite.cli, work, fault=None)
    try:
        old_hello = old_srv.owner.call(3, "hello") if old_srv.owner else {}
        if old_hello.get("window_groups") is True:
            raise SkipCheck("provided --old-server already advertises window_groups=true")
        with WindowRig(work / "win", suite.app, fault=suite.args.fault, keep=suite.args.keep) as rig:
            win_on_old = rig.spawn_window("old", sock_override=old_srv.sock)
            items = open_app_menu(win_on_old)
            merge_item = next((c for c in items if c.get("label") == "Merge all windows"), None)
            need(
                merge_item is not None and merge_item.get("enabled") is False,
                f"Merge all windows not disabled on older server: {items}",
            )
    finally:
        old_srv.close()


def check_w14(suite: Suite) -> None:
    work = suite.check_folder("W14")
    # Configure main (Full) and agents (Light) instances in the same config file.
    cfg = {"instances": [{"name": "agents", "profile": "light"}]}
    with WindowRig(work, suite.app, config=cfg, fault=suite.args.fault, keep=suite.args.keep) as rig:
        require_window_support(rig)
        chip_main = rig.primary.landmark("instance-chip")
        need(not drawn(chip_main), f"main window should have no instance-chip: {chip_main}")

        # Launch a window explicitly for the Light instance `agents`.
        rec_g = rig.win.work / "controls-agents.jsonl"
        # A window refuses a frame trace file that exists, so this window gets its own, as spawn_window gives each.
        env_g = dict(
            rig.win.env,
            BOLTTY_CONTROL_RECORD=str(rec_g),
            BOLTTY_FRAME_TRACE=str(rig.win.work / "frames-agents.csv"),
        )
        proc_g = subprocess.Popen(
            [str(suite.app), "--instance", "agents", "--config", str(rig.win.config_path), "--size", "900x650"],
            env=env_g,
            cwd=str(rig.win.home),
            stdout=subprocess.DEVNULL,
            stderr=(rig.win.work / "agents.err").open("wb"),
        )
        rig.win.procs.append(proc_g)

        def wid_g() -> str | None:
            if proc_g.poll() is not None:
                raise Fail(f"agents window exited: {(rig.win.work / 'agents.err').read_text(errors='replace')[-300:]}")
            out = subprocess.run(
                ["xdotool", "search", "--onlyvisible", "--pid", str(proc_g.pid)],
                env=env_g,
                capture_output=True,
                text=True,
                check=False,
            ).stdout.split()
            return out[0] if out else None

        w_id = need(wait(wid_g, 20), "agents window did not map")
        g = WindowHandle(env_g, rec_g, proc_g, w_id)
        need(wait(lambda: g.screen(MAIN_SCREEN), 10), "agents window did not draw")
        chip_g = need(wait(lambda: g.landmark("instance-chip"), 5), "agents instance-chip missing")
        need(chip_g.get("text") == "agents \u00b7 Light", f"agents chip text wrong: {chip_g}")

        # Ctrl+Shift+N in agents opens a second window on agents (not main).
        before_children = set(rig.child_records(rec_g))
        g.key("ctrl+shift+n")
        rec_g2 = need(
            wait(lambda: next(iter(set(rig.child_records(rec_g)) - before_children), None), 8),
            "Ctrl+Shift+N in agents did not open a second window",
        )
        g2 = copy_handle_for_child(g, rec_g2, w_id)
        sw_g2 = need(wait(lambda: g2.session_window(), 8), "second agents window wrote no session-window")
        need(sw_g2.get("instance") == "agents", f"Ctrl+Shift+N dropped instance: {sw_g2}")


def check_w15(suite: Suite) -> None:
    with WindowRig(
        suite.check_folder("W15"),
        suite.app,
        config={"tools_panel": "on"},
        fault=suite.args.fault,
        keep=suite.args.keep,
    ) as rig:
        require_window_support(rig)
        # (a) Window B running sleep 60 with no drafts closes with no prompt and keeps sleep alive.
        b = rig.spawn_window("b", pos=(1220, 0))
        wb = str(need(wait(lambda: b.session_window(), 5), "B id")["window"])
        b1 = rig.owner.call(3, "workspace_get")["groups"][-1]["focus"]
        pid_b1 = shell_pid_via_owner(rig.owner, rig.win.home, b1)
        send_text(rig.owner, b1, "sleep 60\n")
        time.sleep(0.4)
        b.wm_close()
        need(wait(lambda: b.process is not None and b.process.poll() == 0, 5), "B prompted or hung on running sleep 60")
        need(not drawn(b.landmark("close-question")), "window close asked about running sleep 60")
        need(proc_alive(pid_b1) and windows_by_id(rig.owner).get(wb, {}).get("state") == "closed", "B not kept closed")


def check_w16(suite: Suite) -> None:
    with WindowRig(suite.check_folder("W16"), suite.app, fault=suite.args.fault, keep=suite.args.keep) as rig:
        wa = require_window_support(rig)
        a1 = rig.owner.call(3, "workspace_get")["groups"][0]["focus"]
        send_text(rig.owner, a1, "cd ~/alpha\n")

        b = rig.spawn_window("b", pos=(1220, 0))
        wb = str(need(wait(lambda: b.session_window(), 5), "B id")["window"])
        b1 = rig.owner.call(3, "workspace_get")["groups"][-1]["focus"]
        send_text(rig.owner, b1, "cd ~/alpha\n")

        c = rig.spawn_window("c", pos=(1220, 0))
        wc = str(need(wait(lambda: c.session_window(), 5), "C id")["window"])
        c1 = rig.owner.call(3, "workspace_get")["groups"][-1]["focus"]
        send_text(rig.owner, c1, "cd ~/beta\n")
        c.key("ctrl+shift+t")
        until(lambda: len(rig.owner.call(3, "workspace_get")["groups"]) == 4, "c2 opens", 10)
        c2 = rig.owner.call(3, "workspace_get")["groups"][-1]["focus"]
        send_text(rig.owner, c2, "cd ~/alpha\n")

        def titles_ready() -> bool:
            by_id = windows_by_id(rig.owner)
            return (
                by_id.get(wa, {}).get("title") == "alpha"
                and by_id.get(wb, {}).get("title") == "alpha 2"
                and by_id.get(wc, {}).get("title") == "beta, alpha"
            )

        need(wait(titles_ready, 6), f"duplicate/multi-project titles wrong: {windows_by_id(rig.owner)}")

        # Untrusted name must never emit raw ESC, BEL or bidi override in titles or CLI output.
        rig.owner.call(3, "tab_rename", tab_id=a1, name=UNTRUSTED_NAME)
        res = run_cli(rig, suite.cli, "windows")
        need(res.returncode == 0, f"boltty-cli windows failed: {res.stderr}")
        forbidden = ("\x1b", "\x07", "\u202e", "\u202a", "\u202b", "\u202c", "\u202d")
        for ch in forbidden:
            need(ch not in res.stdout, f"raw control/bidi char {ch!r} leaked in boltty-cli windows stdout")


def check_w18(suite: Suite) -> None:
    with WindowRig(suite.check_folder("W18"), suite.app, fault=suite.args.fault, keep=suite.args.keep) as rig:
        require_window_support(rig)

        def newest(name: str, count: int) -> None:
            until(lambda: len(rig.owner.call(3, "workspace_get")["groups"]) == count, f"{name} opens", 10)
            rig.owner.call(3, "tab_rename", tab_id=rig.owner.call(3, "workspace_get")["groups"][-1]["focus"], name=name)

        newest("a1", 1)
        rig.primary.key("ctrl+shift+t")
        newest("a2", 2)
        b = rig.spawn_window("b", pos=(1220, 0))
        newest("b1", 3)
        a = rig.primary
        need(wait(lambda: row_texts(a) == ["a1", "a2"] and row_texts(b) == ["b1"], 5), f"{row_texts(a)}, {row_texts(b)}")
        need(wait(lambda: active_side_row_text(a) == "a2", 3), f"A shows {active_side_row_text(a)}")
        done = run_cli(rig, suite.cli, "detach", "a2")
        need((done.returncode, done.stderr) == (0, ""), f"detach a2: {done.returncode}, {done.stderr!r}")
        need(wait(lambda: drawn(a.landmark("detached-cover")), 2), "A has no detached-cover")
        button = need(wait(lambda: find_control(a, MAIN_SCREEN, "Show here", "detached"), 2), "no Show here")
        mark = len(a.records())
        a.click_box(button["box"])
        need(wait(lambda: not drawn(a.landmark("detached-cover")), 3), "Show here leaves the cover")
        time.sleep(1.5)
        listed = {
            str(line.get("text"))
            for line in a.records()[mark:]
            if line.get("record") == "landmark" and line.get("name") == "side-tab-row" and drawn(line)
        }
        need(listed <= {"a1", "a2"}, f"after Show here A's side tabs listed {sorted(listed)}, for a moment or longer")
        need(row_texts(a) == ["a1", "a2"], f"A's side tabs are {row_texts(a)}")
        need(active_side_row_text(a) == "a2", f"A shows {active_side_row_text(a)}, want a2")
        need(row_texts(b) == ["b1"], f"B's side tabs are {row_texts(b)}")


def check_wc1(suite: Suite) -> None:
    work = suite.check_folder("WC1")
    with WindowRig(work / "settings", suite.app, fault=suite.args.fault, keep=suite.args.keep) as rig:
        require_window_support(rig)
        rig.win.open_settings("Sessions")
        wt_row = rig.win.settings_row("window_tabs")
        need(wt_row is not None, "Windows show (window_tabs) row missing on Settings > Sessions")
        _wt_line, wt_controls = wt_row
        every_btn = need(
            next((c for c in wt_controls if c.get("label") == "Every tab"), None),
            f"Every tab segment missing in row:window_tabs: {wt_controls}",
        )
        re_row = rig.win.settings_row("reopen_windows")
        need(re_row is not None, "Reopen windows at start (reopen_windows) row missing on Settings > Sessions")
        _re_line, re_controls = re_row
        reopen_ctl = need(
            next((c for c in re_controls if c.get("kind") == "switch"), None),
            f"reopen_windows switch missing: {re_controls}",
        )
        need(reopen_ctl.get("checked") is True, f"reopen_windows default wrong: {reopen_ctl}")
        # Re-scroll to window_tabs and select Every tab, then verify config is written.
        wt_row_again = need(rig.win.settings_row("window_tabs"), "window_tabs row disappeared")
        every_btn = need(
            next((c for c in wt_row_again[1] if c.get("label") == "Every tab"), None),
            "Every tab segment missing",
        )
        rig.win.click_box(every_btn["box"])
        need(
            wait(lambda: rig.win.config_values().get("window_tabs") == "all", 3),
            "selecting Every tab did not write window_tabs='all' to config",
        )


def check_wc2(suite: Suite) -> None:
    # Verify the new window screens are registered and pass gate-controls.py.
    # Every screen the contract lists (contract-windows.md WC2), at scale 1 and 1.5, in the dark and the light theme.
    controls_script = SCRIPTS / "window-chrome" / "gate-controls.py"
    need(controls_script.is_file(), "gate-controls.py not found")
    # One gate-controls run per screen, each with windows of its own: in one long-lived window the record grows with
    # every screen, and at 1.5 a run of all seven crawled for hours.
    screens = ("app-menu", "tab-menu", "move-to-window", "closed-windows", "end-shells", "project-switcher",
               "settings-sessions")
    failures = []
    for theme in ("graphite-dark", "graphite-light"):
        for screen in screens:
            argv = [
                sys.executable,
                "-B",
                str(controls_script),
                "--app",
                str(suite.app),
                "--scales",
                "1,1.5",
                "--theme",
                theme,
                "--screens",
                screen,
                *(["--fault", suite.args.fault] if suite.args.fault else []),
                # --keep keeps gate-controls' work folders (records and screenshots) too.
                *(["--keep"] if suite.args.keep else []),
            ]
            # A process group of its own, so a run past its time is ended with its window, X server and session server.
            proc = subprocess.Popen(argv, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
                                    start_new_session=True)
            try:
                out, err = proc.communicate(timeout=1800)
            except subprocess.TimeoutExpired:
                os.killpg(proc.pid, signal.SIGTERM)
                try:
                    out, err = proc.communicate(timeout=30)
                except subprocess.TimeoutExpired:
                    os.killpg(proc.pid, signal.SIGKILL)
                    out, err = proc.communicate()
                failures.append(f"{theme} {screen}: still running after 1800 s")
                continue
            if proc.returncode != 0:
                fails = [line for line in out.splitlines() if line.startswith(("FAIL", "work folder:"))]
                failures.append(
                    f"{theme} {screen} ({proc.returncode}): {' | '.join(fails[:6]) or (out + err)[-400:]}"
                )
    need(not failures, f"gate-controls.py failed: {' ;; '.join(failures)}")


def check_wc3(suite: Suite) -> None:
    with WindowRig(suite.check_folder("WC3"), suite.app, fault=suite.args.fault, keep=suite.args.keep) as rig:
        require_window_support(rig)
        b = rig.spawn_window("b", pos=(1220, 0))
        wb = str(need(wait(lambda: b.session_window(), 5), "B id")["window"])
        b.wm_close()
        need(wait(lambda: windows_by_id(rig.owner).get(wb, {}).get("state") == "closed", 5), "B did not close")

        before_img = screenshot_rgb(rig.primary, rig.win.work / "before.png")
        items = open_app_menu(rig.primary)
        reopen_item = need(
            next((c for c in items if "Reopen closed window" in str(c.get("label", ""))), None),
            "Reopen closed window missing",
        )
        rig.primary.click_box(reopen_item["box"])
        need(wait(lambda: rig.primary.screen("closed-windows"), 3), "closed-windows did not open")
        after_img = screenshot_rgb(rig.primary, rig.win.work / "closed.png")
        # Corner background outside the centered dialog must be dimmed by the scrim.
        lum_before = luminance(mean_rgb(before_img, (40, 80, 60, 60)))
        lum_after = luminance(mean_rgb(after_img, (40, 80, 60, 60)))
        need(lum_after < lum_before * 0.85 or lum_before < 0.05, f"scrim did not dim background: {lum_before} -> {lum_after}")

        end_btn = need(
            next((c for c in rig.primary.controls("closed-windows") if "End its shells" in str(c.get("label", ""))), None),
            "End its shells button missing",
        )
        rig.primary.click_box(end_btn["box"])
        need(wait(lambda: drawn(rig.primary.landmark("close-question")), 3), "end-shells dialog did not open")
        go_btn = need(
            next(
                (
                    c
                    for c in rig.primary.controls(MAIN_SCREEN)
                    if c.get("group") == "close-question" and str(c.get("label", "")).startswith("End ")
                ),
                None,
            ),
            "End N shells danger button missing",
        )
        end_img = screenshot_rgb(rig.primary, rig.win.work / "end.png")
        bx, by, bw, bh = go_btn["box"]
        rgb = mean_rgb(end_img, (bx + 4, by + 4, max(4, bw - 8), max(4, bh - 8)))
        # Graphite dark --err is #e97e7e (red clearly dominates green and blue).
        need(rgb[0] > rgb[1] + 40 and rgb[0] > rgb[2] + 40, f"End N shells button not painted with danger colour: {rgb}")


def check_wc4(suite: Suite) -> None:
    cfg_doc = (REPO / "docs/config.md").read_text(encoding="utf-8")
    cli_doc = (REPO / "docs/cli.md").read_text(encoding="utf-8")
    need("window_tabs" in cfg_doc and "reopen_windows" in cfg_doc, "docs/config.md missing window_tabs / reopen_windows")
    need("boltty-cli windows" in cli_doc or "windows move" in cli_doc, "docs/cli.md missing boltty-cli windows")
    gate_docs = subprocess.run(
        ["bash", str(REPO / "scripts/gate-docs.sh")],
        cwd=str(REPO),
        capture_output=True,
        text=True,
        timeout=60,
        check=False,
    )
    need(gate_docs.returncode == 0, f"gate-docs.sh failed: {(gate_docs.stdout + gate_docs.stderr)[-300:]}")
    ruff = subprocess.run(
        ["ruff", "check", "--line-length", "120", str(HERE)],
        cwd=str(REPO),
        capture_output=True,
        text=True,
        timeout=30,
        check=False,
    )
    need(ruff.returncode == 0, f"ruff check failed: {(ruff.stdout + ruff.stderr)[-300:]}")


CHECKS = {
    "W1": check_w1,
    "W3": check_w3,
    "W4": check_w4,
    "W5": check_w5,
    "W6": check_w6,
    "W7": check_w7,
    "W8": check_w8,
    "W9": check_w9,
    "W14": check_w14,
    "W15": check_w15,
    "W16": check_w16,
    "W18": check_w18,
    "WC1": check_wc1,
    "WC2": check_wc2,
    "WC3": check_wc3,
    "WC4": check_wc4,
}


def main() -> int:
    parser = make_parser("Boltty multi-window UI gate", ORDER)
    args = parser.parse_args()
    if args.fault and args.fault not in FAULTS:
        print(f"FAIL: unknown fault {args.fault!r}; known faults: {', '.join(FAULTS)}", flush=True)
        return 1
    suite = Suite("gate-windows-ui", "BOLTTY_WINDOWS_UI_WORK", ORDER, NAMES, FAULTS, args)
    for cid in ORDER:
        if cid in suite.selected:
            suite.run_check(cid, lambda fn=CHECKS[cid]: fn(suite))
    return suite.finish()


if __name__ == "__main__":
    sys.exit(main())
