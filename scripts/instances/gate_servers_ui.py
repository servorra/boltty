#!/usr/bin/env python3
"""Settings > Servers gate: page navigation, card order and actions, Add a server validation, S0 reset, non-owner guard, controls and docs.

Usage: gate_servers_ui.py [--app WINDOW] [--server SERVER] [--cli CLI] [--fault NAME] [--only SV1,SV4] [--keep]

Every run uses private servers, sockets, HOME, XDG folders (gate_work.work_folder) and private Xvfb displays
(300 to 399), under the window-gate lock; nothing touches the user's own Boltty server or display.

Fixed contract strings (from mockups/instances-windows.html and designs/2.5-decisions.md):
  Header note (owner):
    "Restart keeps the shells running. Reset… ends them and starts afresh. Stopping a server ends its shells too."
  Header warning (not owner):
    "Open Settings from a window outside Boltty's panes to manage servers."
  Invalid name (Add a server):
    "An instance name has 1 to 32 lower-case letters, digits and '-', and starts with a letter."
  Duplicate name:   "There is already a server named NAME."
  Instance cap:     "At most 16 instances."
  Menu footers:
    running with panes: "Stop it first: boltty-cli --instance NAME server stop"
    main:               "main cannot be removed."
    stopped:            "Nothing to reset: it is stopped."
  Stop dialog:      "Stop the server NAME?", "Keep it" (focused), "Stop NAME".
  Out-of-range max: "Terminals at most takes a number from 8 to 256."

Checks, expected results fixed before the build:
  SV1 servers-page-entry       Settings section list places "Servers" right after "Sessions"; clicking it opens page
                               "Servers" with the owner note. Palette "Servers…" and app menu "Servers…" both have no
                               shortcut and open Settings > Servers.
  SV2 cards-order-and-actions  With config listing zeta (stopped), alpha (running, 2 panes), main (running, 1 pane):
                               cards appear in order [main, alpha, zeta] with exact profile chips, state text, pane
                               counts and action buttons. Menu disables Remove… on alpha with the stop hint, disables
                               Remove… on main with "main cannot be removed.", and disables Reset… on zeta with
                               "Nothing to reset: it is stopped.". Stop on alpha asks with Keep it focused; Enter
                               keeps; Stop alpha stops it. Start on zeta starts it without a dialog.
  SV3 add-server-validation    Add a server… opens with Light checked and Add server disabled. Bad names ("Agents",
                               "1bad", "a b", "a_b", 33 a's) show the exact rule error; "main" shows duplicate error;
                               Add server stays disabled. Valid "agents" clears the error, enables Add server, adds a
                               Stopped Light card and writes config.xml. At 16 instances, Add a server… is disabled
                               with "At most 16 instances.".
  SV4 settings-s0-and-reset    Expanded stopped Light card has the 5 rows (Profile, Start with login, Logs, Terminals
                               at most, Driven from; no Windows row while stopped), shows defaults (Commands and
                               output, 64) with changed false and no Reset buttons. Changing Logs, Terminals at most,
                               Driven from and Profile writes exact XML overrides; out-of-range 7 and 257 show the
                               inline error and leave config.xml intact. Row Reset removes only that override; Reset
                               page to defaults removes log and max_terminals overrides while keeping the instance
                               list, Profile and Driven from.
  SV5 in-pane-window-refused   A window started inside a pane of main (so main's boltty-server is its ancestor), once
                               with --socket on a private inner.sock and once with no --socket: within 15 s it exits
                               with status 1, no window maps on its private display, and its stderr is exactly
                               "boltty: cannot open a window inside a Boltty pane (session server at SOCKET). Open
                               Boltty from your desktop's app menu, or from a terminal outside Boltty." and a
                               newline, SOCKET being main's socket path. Since 2.5's owner rule (a server refuses owner rights to a peer below another
                               Boltty server) such a window could never open, so it refuses and says why (decided
                               2026-12-17; the not-owner page it replaced is gone).
  SV7 card-name-and-state      At the panel's default 780 px, scale 1, with agents (Light, running) and zeta (Light,
                               stopped) beside main (Full, running): on each card the server-card-name landmark's
                               text is the server's name and the server-card-state landmark's text starts "Running "
                               (main, agents) or "Stopped" (zeta); each of the two boxes is at least as wide as its
                               text_width less 1 px (the whole text shown, nothing cut or ellipsized); every one of the
                               card's buttons has its top at or below the bottom of both boxes, and the leftmost
                               button's left edge is within 2 px of the name box's (the mockup's .pacts line under the
                               name and state).
  SV6 controls-docs-and-cursor Layout geometry (panel 780x600, section list 200, card head >= 64, row >= 64, card
                               buttons 24, dialog buttons 28, dialog width 480, title chip 24) and XFixes cursor
                               shapes (OperationNotAllowed on disabled controls, PointingHand on enabled buttons,
                               IBeam on fields) on dark and light themes at scales 1 and 1.5; gate-controls.py
                               --screens settings-servers; scripts/gate-docs.sh PASS; ruff check PASS on
                               scripts/instances/.

Planted faults (BOLTTY_CONTROL_FAULT / BOLTTY_GATE_FAULT), each with the check that must FAIL:
  servers-page-missing          SV1
  servers-wrong-card-order      SV2
  remove-enabled-with-panes     SV2
  add-dialog-accepts-bad-name   SV3
  servers-reset-wipes-list      SV4
  window-opens-in-pane          SV5
  servers-control-wrong-height  SV6
  light-cursor-pointer          SV6
  server-card-name-hidden       SV7

Prints "PASS SVn name" or "FAIL SVn name: why" per check, then "gate-servers-ui: PASS" (exit 0) or
"gate-servers-ui: FAIL ..." (exit 1).
"""

from __future__ import annotations

import argparse
import base64
import contextlib
import os
import shlex
import signal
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

import cursor_shape
from instances_part_b_kit import (
    CAP_TEXT_UI,
    MAX_TERMINALS_ERR,
    NAME_RULE_UI,
    OWNER_NOTE_TEXT,
    REMOVE_MAIN_FOOTER,
    REPO,
    RESET_STOPPED_FOOTER,
    SCREEN,
    Expect,
    InstanceSuite,
    InstanceWindow,
    alive,
    duplicate_name_ui,
    need,
    parse_instances_xml,
    remove_panes_footer,
    shown,
    take_lock,
    wait,
)

GATE = "gate-servers-ui"

BASE_WINDOW_CFG: dict[str, Any] = {
    "new_window_panes": 1,
    "restore_layout": False,
    "tools_panel": "on",
    "tab_style": "vertical",
    "command_input": "editor",
    "cursor_blink": "off",
    "animations": False,
}


def _select_all_and_type(win: InstanceWindow, text: str) -> None:
    win.key("ctrl+a")
    win.key("BackSpace")
    if text:
        win.type(text)
    time.sleep(0.3)


def _card_by_name(win: InstanceWindow, name: str) -> dict[str, Any] | None:
    return next((c for c in win.lines_of("server-card") if c.get("instance") == name), None)


def _approx(got: int, want: float, tol: int = 1) -> bool:
    return abs(got - round(want)) <= tol


# ---------------------------------------------------------------- SV1 to SV6


def check_sv1(suite: InstanceSuite, expect: Expect) -> None:
    with suite.env(config=BASE_WINDOW_CFG) as env:
        win = env.open_window("main")

        # 1. Settings section list: Servers immediately after Sessions.
        win.key("ctrl+comma")
        need(wait(lambda: shown(win.landmark_lines("settings-panel").get(0)), 6.0), "Ctrl+, did not open Settings")
        nav = [str(c.get("label")) for c in win.controls(screen="settings", group="settings-pages")]
        expect.that("Sessions" in nav and "Servers" in nav, f"section list missing Sessions or Servers: {nav}")
        if "Sessions" in nav and "Servers" in nav:
            expect.equal("Servers index after Sessions", nav.index("Servers"), nav.index("Sessions") + 1)

        win.open_settings("Servers")
        note = win.line_of("servers-owner-note")
        expect.equal("owner note text", (note or {}).get("text"), OWNER_NOTE_TEXT)
        win.key("Escape")
        need(wait(lambda: not shown(win.landmark_lines("settings-panel").get(0)), 4.0), "Escape did not close Settings")

        # 2. Command palette: "Servers…" with no shortcut opens Settings > Servers.
        rows = win.open_palette("Servers")
        pal_row = next((r for r in rows if r.get("label") == "Servers\u2026"), None)
        if expect.that(pal_row is not None, f"palette missing 'Servers…': {[r.get('label') for r in rows[:8]]}"):
            assert pal_row is not None
            expect.that(not pal_row.get("keys"), f"palette 'Servers…' unexpectedly has shortcut {pal_row.get('keys')!r}")
            win.click_control(pal_row)
            expect.that(
                wait(lambda: (win.screen("settings") or {}).get("page") == "Servers", 5.0),
                "palette 'Servers…' did not open Settings > Servers",
            )
            win.key("Escape")
            wait(lambda: not shown(win.landmark_lines("settings-panel").get(0)), 4.0)
        else:
            win.key("Escape")

        # 3. App menu: "Servers…" with no shortcut opens Settings > Servers.
        menu_btn = need(win.control("Boltty menu", screen=SCREEN), "title bar missing 'Boltty menu' button")
        win.click_control(menu_btn)
        item = wait(lambda: win.control("Servers\u2026", screen="app-menu"), 4.0)
        if expect.that(item is not None, "app menu missing 'Servers…'"):
            assert item is not None
            expect.that(not item.get("keys"), f"app menu 'Servers…' unexpectedly has shortcut {item.get('keys')!r}")
            win.click_control(item)
            expect.that(
                wait(lambda: (win.screen("settings") or {}).get("page") == "Servers", 5.0),
                "app menu 'Servers…' did not open Settings > Servers",
            )


def check_sv2(suite: InstanceSuite, expect: Expect) -> None:
    # Config deliberately lists zeta before alpha so card ordering (main first, then alphabetical) is proven.
    instances = [
        {"name": "zeta", "profile": "light"},
        {"name": "alpha", "profile": "light"},
    ]
    with suite.env(config=BASE_WINDOW_CFG, instances=instances) as env:
        _, alpha_owner, alpha_pid = env.start_server("alpha")
        env.open_shell(alpha_owner, name="a1")
        env.open_shell(alpha_owner, name="a2")

        win = env.open_window("main")
        win.open_settings("Servers")

        # The order is the drawn one, top to bottom: a card's landmark index is its place in the server list, not on
        # the page.
        cards = sorted(win.lines_of("server-card"), key=lambda c: (c.get("box") or [0, 0])[1])
        order = [str(c.get("instance")) for c in cards]
        expect.equal("server card order", order, ["main", "alpha", "zeta"])

        for inst, profile, state_prefix, panes_text, expected_buttons in (
            ("main", "Full", "Running ", "1 pane", ["Open window", "Stop", "Restart", "More for main"]),
            ("alpha", "Light", "Running ", "2 panes", ["Open window", "Stop", "Restart", "More for alpha"]),
            ("zeta", "Light", "Stopped", "0 panes", ["Start", "Open window", "More for zeta"]),
        ):
            card = _card_by_name(win, inst)
            if expect.that(card is not None, f"missing server-card landmark for {inst}"):
                assert card is not None
                expect.equal(f"{inst} profile chip", card.get("profile"), profile)
                expect.that(str(card.get("state") or "").startswith(state_prefix), f"{inst} state {card.get('state')!r} does not start with {state_prefix!r}")
                expect.equal(f"{inst} pane count", card.get("panes_text"), panes_text)
            btns = [str(c.get("label")) for c in win.controls(screen="settings", group=f"instance-card:{inst}")]
            expect.equal(f"{inst} card buttons", btns, expected_buttons)
            primary_want = "Start" if inst == "zeta" else "Open window"
            prim = win.control(primary_want, screen="settings", group=f"instance-card:{inst}")
            if prim:
                expect.equal(f"{inst} {primary_want} primary", prim.get("primary"), True)

        # Menu checks: alpha (running with panes), main (cannot be removed), zeta (stopped).
        def inspect_menu(inst: str) -> tuple[dict[str, Any] | None, dict[str, Any] | None, str]:
            more = need(win.scroll_settings_to_control(f"More for {inst}", group=f"instance-card:{inst}"), f"More for {inst} missing")
            win.click_control(more)
            need(wait(lambda: win.screen("server-menu") and (win.screen("server-menu") or {}).get("controls"), 4.0), f"server-menu for {inst} did not open")
            reset_item = win.control("Reset\u2026", screen="server-menu")
            remove_item = win.control("Remove\u2026", screen="server-menu")
            footer = str((win.line_of("server-menu-footer") or {}).get("text") or "")
            win.key("Escape")
            time.sleep(0.3)
            return reset_item, remove_item, footer

        a_reset, a_remove, a_foot = inspect_menu("alpha")
        expect.equal("alpha Reset enabled", (a_reset or {}).get("enabled"), True)
        expect.equal("alpha Remove disabled", (a_remove or {}).get("enabled"), False)
        expect.equal("alpha menu footer", a_foot, remove_panes_footer("alpha"))

        _, m_remove, m_foot = inspect_menu("main")
        expect.equal("main Remove disabled", (m_remove or {}).get("enabled"), False)
        expect.equal("main menu footer", m_foot, REMOVE_MAIN_FOOTER)

        z_reset, z_remove, z_foot = inspect_menu("zeta")
        expect.equal("zeta Reset disabled", (z_reset or {}).get("enabled"), False)
        expect.equal("zeta Remove enabled", (z_remove or {}).get("enabled"), True)
        expect.equal("zeta menu footer", z_foot, RESET_STOPPED_FOOTER)

        # Stop on alpha (2 panes): asks with Keep it focused; Enter keeps; Stop alpha stops it.
        stop_btn = need(win.scroll_settings_to_control("Stop", group="instance-card:alpha"), "alpha Stop button missing")
        win.click_control(stop_btn)
        dlg = need(wait(lambda: win.line_of("server-dialog"), 5.0), "Stop dialog for alpha did not open")
        expect.equal("Stop dialog title", dlg.get("title"), "Stop the server alpha?")
        keep_btn = win.control("Keep it", screen="settings", group="server-dialog")
        if expect.that(keep_btn is not None, "Stop dialog missing Keep it"):
            assert keep_btn is not None
            expect.equal("Keep it focused on open", wait(lambda: (win.screen("settings") or {}).get("focus") == keep_btn["id"], 1.5), True)
        win.key("Return")
        expect.that(wait(lambda: not shown(win.landmark_lines("server-dialog").get(0)), 4.0), "Enter did not close Stop dialog")
        expect.that(alive(alpha_pid), "alpha stopped on Enter (Keep it)")

        stop_btn2 = need(win.scroll_settings_to_control("Stop", group="instance-card:alpha"), "alpha Stop button missing on retry")
        win.click_control(stop_btn2)
        need(wait(lambda: win.line_of("server-dialog"), 5.0), "Stop dialog did not reopen")
        confirm_stop = need(win.control("Stop alpha", screen="settings", group="server-dialog"), "Stop alpha button missing")
        win.click_control(confirm_stop)
        expect.that(wait(lambda: not alive(alpha_pid), 8.0), "alpha server process did not exit after Stop alpha")
        expect.that(
            wait(lambda: (_card_by_name(win, "alpha") or {}).get("state") == "Stopped", 6.0),
            f"alpha card did not become Stopped: {_card_by_name(win, 'alpha')}",
        )

        # Start on zeta: no dialog, starts server.
        start_btn = need(win.scroll_settings_to_control("Start", group="instance-card:zeta"), "zeta Start button missing")
        win.click_control(start_btn)
        time.sleep(0.4)
        expect.that(not shown(win.landmark_lines("server-dialog").get(0)), "Start on zeta opened a dialog")
        expect.that(
            wait(lambda: str((_card_by_name(win, "zeta") or {}).get("state") or "").startswith("Running "), 8.0),
            f"zeta did not become Running: {_card_by_name(win, 'zeta')}",
        )


def check_sv3(suite: InstanceSuite, expect: Expect) -> None:
    # Part 1: Add a server validation and creation.
    with suite.env(config=BASE_WINDOW_CFG) as env:
        win = env.open_window("main")
        win.open_settings("Servers")
        add_btn = need(win.scroll_settings_to_control("Add a server\u2026"), "Add a server… button not found")
        win.click_control(add_btn)
        dlg = need(wait(lambda: win.line_of("server-dialog"), 5.0), "Add a server dialog did not open")
        expect.equal("Add dialog title", dlg.get("title"), "Add a server")

        light_seg = win.control("Light", screen="settings", group="add-server-profile")
        full_seg = win.control("Full", screen="settings", group="add-server-profile")
        expect.equal("Light preselected", (light_seg or {}).get("checked"), True)
        expect.equal("Full not preselected", (full_seg or {}).get("checked"), False)
        submit = win.control("Add server", screen="settings", group="server-dialog")
        expect.equal("Add server disabled when empty", (submit or {}).get("enabled"), False)

        name_field = need(win.control("Name", screen="settings", group="server-dialog", kind="field"), "Add dialog Name field missing")
        win.click_control(name_field)

        for bad in ("Agents", "1bad", "a b", "a_b", "a" * 33):
            _select_all_and_type(win, bad)
            err = wait(lambda: (win.line_of("server-name-error") or {}).get("text") or "", 2.0)
            expect.equal(f"bad name {bad!r} error", err, NAME_RULE_UI)
            submit = win.control("Add server", screen="settings", group="server-dialog")
            expect.equal(f"bad name {bad!r} Add disabled", (submit or {}).get("enabled"), False)

        _select_all_and_type(win, "main")
        dup_err = wait(lambda: (win.line_of("server-name-error") or {}).get("text") or "", 2.0)
        expect.equal("duplicate name 'main' error", dup_err, duplicate_name_ui("main"))
        submit = win.control("Add server", screen="settings", group="server-dialog")
        expect.equal("duplicate name Add disabled", (submit or {}).get("enabled"), False)

        _select_all_and_type(win, "agents")
        expect.that(wait(lambda: not shown(win.landmark_lines("server-name-error").get(0)), 2.0), "error did not clear for valid name 'agents'")
        submit = need(win.control("Add server", screen="settings", group="server-dialog"), "Add server button missing")
        expect.equal("Add server enabled for valid name", submit.get("enabled"), True)
        win.click_control(submit)

        expect.that(wait(lambda: not shown(win.landmark_lines("server-dialog").get(0)), 4.0), "Add dialog did not close")
        card = wait(lambda: _card_by_name(win, "agents"), 5.0)
        expect.that(card is not None and card.get("state") == "Stopped" and card.get("profile") == "Light", f"added agents card: {card}")
        saved = parse_instances_xml(env.config_path)
        expect.equal("config.xml has agents Light", saved.get("agents", {}).get("profile"), "light")

    # Part 2: Cap of 16 instances disables Add a server… with "At most 16 instances.".
    fifteen = [{"name": f"inst-{i:02d}", "profile": "light"} for i in range(1, 16)]
    with suite.env(config=BASE_WINDOW_CFG, instances=fifteen) as env:
        win = env.open_window("main")
        win.open_settings("Servers")
        add_btn = need(win.scroll_settings_to_control("Add a server\u2026"), "Add a server… button missing at cap 16")
        expect.equal("Add a server… disabled at 16", add_btn.get("enabled"), False)
        add_row = next((r for r in win.lines_of("settings-row-description") if CAP_TEXT_UI in str(r.get("text") or "")), None)
        expect.that(add_row is not None, f"description missing {CAP_TEXT_UI!r} at cap 16")


def check_sv4(suite: InstanceSuite, expect: Expect) -> None:
    with suite.env(
        config=BASE_WINDOW_CFG,
        instances=[{"name": "agents", "profile": "light"}],
    ) as env:
        win = env.open_window("main")
        win.open_settings("Servers")

        toggle = need(win.scroll_settings_to_control("Show the settings of agents"), "agents card chevron not found")
        win.click_control(toggle)
        time.sleep(0.5)

        # Verify the 5 rows of a stopped card (no Windows row while stopped).
        row_keys = [str(r.get("key") or "") for r in win.lines_of("settings-row") if str(r.get("key") or "").startswith("instance:agents:")]
        expect.equal(
            "stopped agents card rows",
            row_keys,
            [
                "instance:agents:profile",
                "instance:agents:start_with_login",
                "instance:agents:log",
                "instance:agents:max_terminals",
                "instance:agents:driven_from",
            ],
        )

        # S0 default state: defaults shown, changed false, no Reset to default, no Reset page to defaults.
        for key, want_val in (("instance:agents:log", "Commands and output"), ("instance:agents:max_terminals", "64")):
            row = next((r for r in win.lines_of("settings-row") if r.get("key") == key), None)
            if expect.that(row is not None, f"missing settings-row {key}"):
                assert row is not None
                expect.equal(f"{key} default value", str(row.get("value")), want_val)
                expect.equal(f"{key} changed at default", row.get("changed"), False)
            expect.that(win.control("Reset to default", screen="settings", group=key) is None, f"{key} has Reset at default")
        expect.that(win.control("Reset page to defaults", screen="settings") is None, "Reset page shown when nothing changed")

        # Edit Logs -> Off, Terminals at most -> 96, Driven from main -> ON, Profile -> Full.
        off_seg = need(win.scroll_settings_to_control("Off", group="instance:agents:log"), "Logs Off segment missing")
        win.click_control(off_seg)
        max_field = need(win.scroll_settings_to_control("Terminals at most", group="instance:agents:max_terminals", kind="field"), "Terminals at most field missing")
        win.click_control(max_field)
        _select_all_and_type(win, "96")
        win.key("Return")
        time.sleep(0.4)

        drive_sw = need(win.scroll_settings_to_control("main may drive agents", group="instance:agents:driven_from", kind="switch"), "Driven from main switch missing")
        win.click_control(drive_sw)
        full_seg = need(win.scroll_settings_to_control("Full", group="instance:agents:profile"), "Profile Full segment missing")
        win.click_control(full_seg)
        time.sleep(0.6)

        saved = parse_instances_xml(env.config_path).get("agents", {})
        expect.equal("saved log", saved.get("log"), "off")
        expect.equal("saved max_terminals", saved.get("max_terminals"), 96)
        expect.equal("saved driven_from", saved.get("driven_from"), ["main"])
        expect.equal("saved profile", saved.get("profile"), "full")

        # Out-of-range Terminals at most: 7 and 257 show inline error and leave config.xml at 96.
        # The page has scrolled since the field was found, so it is looked up again before each click.
        for bad_num in ("7", "257"):
            max_field = need(
                win.scroll_settings_to_control("Terminals at most", group="instance:agents:max_terminals", kind="field"),
                "Terminals at most field missing after the page scrolled",
            )
            win.click_control(max_field)
            _select_all_and_type(win, bad_num)
            win.key("Return")
            time.sleep(0.3)
            err = (win.line_of("server-max-error") or {}).get("text") or ""
            expect.equal(f"out-of-range {bad_num} error", err, MAX_TERMINALS_ERR)
            expect.equal(f"config.xml max_terminals kept after {bad_num}", parse_instances_xml(env.config_path).get("agents", {}).get("max_terminals"), 96)
        win.key("Escape")
        time.sleep(0.3)

        # Row Reset to default on Logs removes <log> from config.xml.
        cmd_seg = need(win.scroll_settings_to_control("Commands", group="instance:agents:log"), "Logs Commands segment missing")
        win.click_control(cmd_seg)
        time.sleep(0.4)
        row_reset = need(wait(lambda: win.scroll_settings_to_control("Reset to default", group="instance:agents:log"), 4.0), "Logs Reset to default missing")
        win.click_control(row_reset)
        expect.that(wait(lambda: "log" not in parse_instances_xml(env.config_path).get("agents", {}), 4.0), "row Reset did not remove <log> from config.xml")

        # Set Logs to Commands again, then Reset page to defaults: removes log & max_terminals, keeps list/profile/driven_from.
        win.click_control(need(win.scroll_settings_to_control("Commands", group="instance:agents:log"), "Logs Commands missing"))
        time.sleep(0.4)
        page_reset = need(wait(lambda: win.control("Reset page to defaults", screen="settings"), 4.0), "Reset page to defaults missing")
        win.click_control(page_reset)
        confirm = need(wait(lambda: win.control("Reset page", screen="reset-confirm"), 4.0), "reset-confirm Reset page button missing")
        win.click_control(confirm)
        time.sleep(0.8)

        after = parse_instances_xml(env.config_path)
        expect.that("agents" in after, f"Reset page wiped agents from config.xml: {after}")
        ag_after = after.get("agents", {})
        expect.that("log" not in ag_after and "max_terminals" not in ag_after, f"Reset page left overrides: {ag_after}")
        expect.equal("Reset page kept profile", ag_after.get("profile"), "full")
        expect.equal("Reset page kept driven_from", ag_after.get("driven_from"), ["main"])


IN_PANE_REFUSAL = (
    "boltty: cannot open a window inside a Boltty pane (session server at {socket}). Open Boltty from your desktop's "
    "app menu, or from a terminal outside Boltty.\n"
)
IN_PANE_SECONDS = 15.0


def _visible_windows(display_env: dict[str, str]) -> list[str]:
    """The ids of the visible X windows with a name on the check's own private display."""
    done = subprocess.run(
        ["xdotool", "search", "--onlyvisible", "--name", "."],
        env=display_env,
        capture_output=True,
        text=True,
        timeout=10,
        check=False,
    )
    return done.stdout.split()


def check_sv5(suite: InstanceSuite, expect: Expect) -> None:
    with suite.env(
        config=BASE_WINDOW_CFG,
        instances=[{"name": "agents", "profile": "light"}],
    ) as env:
        _, owner, _ = env.start_server("main")
        tab = env.open_shell(owner, name="launcher")
        # A private display with no window on it yet; the window is started from INSIDE main's pane, so main's
        # boltty-server is its ancestor.
        win = InstanceWindow(env, instance="main", record_name="in-pane", launch=False)
        env.windows.append(win)
        keys = (
            "DISPLAY",
            "HOME",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "XDG_STATE_HOME",
            "XDG_CACHE_HOME",
            "XDG_RUNTIME_DIR",
            "GPUI_X11_SCALE_FACTOR",
            "BOLTTY_CONTROL_RECORD",
            "BOLTTY_FRAME_TRACE",
            "BOLTTY_CONTROL_FAULT",
            "BOLTTY_GATE_FAULT",
            "VK_DRIVER_FILES",
        )
        env_bits = " ".join(f"{k}={shlex.quote(win.env[k])}" for k in keys if k in win.env)
        display_env = {**os.environ, "DISPLAY": win.env["DISPLAY"]}
        want = IN_PANE_REFUSAL.format(socket=env.sock("main"))
        for tag, extra in (("socket", f"--socket {shlex.quote(str(env.work / 'inner.sock'))}"), ("main", "")):
            err, code_file, pid_file = (env.work / f"in-pane-{tag}.{s}" for s in ("err", "code", "pid"))
            launch = (
                f"{{ {env_bits} {shlex.quote(str(env.app))} {extra} --config {shlex.quote(str(env.config_path))} "
                f"--size 1200x800 >/dev/null 2>{shlex.quote(str(err))} & p=$!; echo $p >{shlex.quote(str(pid_file))}; "
                f"wait $p; echo $? >{shlex.quote(str(code_file))}; }} &\r"
            )
            owner.call(3, "input", tab_id=tab, data=base64.b64encode(launch.encode()).decode())
            mapped: list[str] = []
            deadline = time.monotonic() + IN_PANE_SECONDS
            while time.monotonic() < deadline and not code_file.is_file():
                mapped = mapped or _visible_windows(display_env)
                time.sleep(0.1)
            code = code_file.read_text().strip() if code_file.is_file() else None
            said = err.read_text(errors="replace") if err.is_file() else ""
            expect.equal(f"{tag}: exit status", code, "1")
            expect.equal(f"{tag}: windows mapped", mapped, [])
            expect.equal(f"{tag}: stderr", said, want)
            if code is None and pid_file.is_file():
                # The window opened after all (a planted fault): end it, so the next try starts clean.
                with contextlib.suppress(ProcessLookupError, ValueError):
                    os.kill(int(pid_file.read_text().strip()), signal.SIGTERM)
                time.sleep(1.0)


def check_sv6(suite: InstanceSuite, expect: Expect) -> None:
    cursor_shape.pin_theme()
    shapes = cursor_shape.Shapes()

    # 1. Live geometry and XFixes cursor checks on Settings > Servers, Add a server, and Light window across dark/light and scales 1, 1.5.
    for theme, scale in (("dark", 1.0), ("light", 1.5)):
        cfg = {**BASE_WINDOW_CFG, "theme": theme}
        with suite.env(config=cfg, instances=[{"name": "agents", "profile": "light"}]) as env:
            _, ag_owner, _ = env.start_server("agents")
            env.open_shell(ag_owner, name="s1")

            win = env.open_window("agents", scale=scale, record_name=f"sv6-{theme}-{scale:g}")
            ptr = cursor_shape.Pointer(win.display, shapes)
            try:
                chip = win.line_of("instance-chip")
                if expect.that(chip is not None, f"{theme}@{scale:g}: instance-chip missing"):
                    assert chip is not None
                    expect.that(_approx(chip["box"][3], 24 * scale), f"{theme}@{scale:g}: chip height {chip['box'][3]}, want {round(24 * scale)}")

                ask_ctl = win.control("Ask", screen=SCREEN, group="command-mode")
                if ask_ctl:
                    bx, by, bw, bh = ask_ctl["box"]
                    win.move(bx + bw // 2, by + bh // 2)
                    expect.equal(f"{theme}@{scale:g} cursor on disabled Ask", ptr.wait("OperationNotAllowed", 1.5), "OperationNotAllowed")

                win.open_settings("Servers")
                panel = win.line_of("settings-panel")
                nav = win.line_of("settings-nav")
                if panel:
                    expect.that(_approx(panel["box"][2], 780 * scale) and _approx(panel["box"][3], 600 * scale), f"{theme}@{scale:g} panel box {panel['box']}")
                if nav:
                    expect.that(_approx(nav["box"][2], 200 * scale), f"{theme}@{scale:g} nav width {nav['box'][2]}")

                for card in win.lines_of("server-card-head"):
                    expect.that(card["box"][3] >= round(64 * scale) - 1, f"{theme}@{scale:g} card head height {card['box'][3]} < {round(64 * scale)}")

                for ctl in win.controls(screen="settings", group="instance-card:agents"):
                    expect.that(_approx(ctl["box"][3], 24 * scale), f"{theme}@{scale:g} card button {ctl['label']!r} height {ctl['box'][3]}, want {round(24 * scale)}")

                # Enabled card button shows PointingHand.
                open_btn = win.control("Open window", screen="settings", group="instance-card:agents")
                if open_btn:
                    bx, by, bw, bh = open_btn["box"]
                    win.move(bx + bw // 2, by + bh // 2)
                    expect.equal(f"{theme}@{scale:g} cursor on Open window", ptr.wait("PointingHand", 1.5), "PointingHand")

                # Disabled Remove… in server-menu shows OperationNotAllowed.
                more = win.scroll_settings_to_control("More for agents", group="instance-card:agents")
                if more:
                    win.click_control(more)
                    rem = wait(lambda w=win: w.control("Remove\u2026", screen="server-menu"), 4.0)
                    if rem:
                        bx, by, bw, bh = rem["box"]
                        win.move(bx + bw // 2, by + bh // 2)
                        expect.equal(f"{theme}@{scale:g} cursor on disabled Remove…", ptr.wait("OperationNotAllowed", 1.5), "OperationNotAllowed")
                    win.key("Escape")
                    time.sleep(0.3)

                # Add a server dialog: width 480, button height 28, field cursor IBeam.
                add_btn = win.scroll_settings_to_control("Add a server\u2026")
                if add_btn:
                    win.click_control(add_btn)
                    dlg = wait(lambda w=win: w.line_of("server-dialog"), 4.0)
                    if expect.that(dlg is not None, f"{theme}@{scale:g} Add dialog did not open"):
                        assert dlg is not None
                        expect.that(_approx(dlg["box"][2], 480 * scale), f"{theme}@{scale:g} Add dialog width {dlg['box'][2]}, want {round(480 * scale)}")
                    for dbtn in win.controls(screen="settings", group="server-dialog"):
                        if dbtn.get("kind") != "field":
                            expect.that(_approx(dbtn["box"][3], 28 * scale), f"{theme}@{scale:g} dialog button {dbtn['label']!r} height {dbtn['box'][3]}, want {round(28 * scale)}")
                    field = win.control("Name", screen="settings", group="server-dialog", kind="field")
                    if field:
                        bx, by, bw, bh = field["box"]
                        win.move(bx + bw // 2, by + bh // 2)
                        expect.equal(f"{theme}@{scale:g} cursor on Name field", ptr.wait("IBeam", 1.5), "IBeam")
                    win.key("Escape")
            finally:
                ptr.close()

    # 2. Run gate-controls.py on settings-servers (dark + light, scales 1 and 1.5).
    controls_script = SCRIPTS / "window-chrome" / "gate-controls.py"
    for theme in ("graphite-dark", "graphite-light"):
        work = suite.work / f"controls-{theme}"
        env_ctrl = dict(os.environ, BOLTTY_CONTROLS_WORK=str(work), BOLTTY_GATE_LOCK_HELD="1")
        done = subprocess.run(
            [
                sys.executable,
                "-B",
                str(controls_script),
                "--screens",
                "settings-servers",
                "--scales",
                "1,1.5",
                "--theme",
                theme,
                "--app",
                str(suite.app),
                *(["--fault", suite.fault] if suite.fault else []),
            ],
            env=env_ctrl,
            capture_output=True,
            text=True,
            timeout=300,
            check=False,
        )
        said = done.stdout + done.stderr
        failed = [line for line in said.splitlines() if line.startswith(("FAIL", "fail"))]
        expect.that(
            done.returncode == 0 and "PASS: controls" in done.stdout,
            f"gate-controls settings-servers {theme}: exit {done.returncode}, "
            f"failed={failed[:6]!r}, tail={said.strip()[-160:]!r}",
        )

    # 3. Documentation gate.
    docs_done = subprocess.run(
        ["bash", str(SCRIPTS / "gate-docs.sh")],
        cwd=str(REPO),
        capture_output=True,
        text=True,
        timeout=120,
        check=False,
    )
    expect.that(
        docs_done.returncode == 0 and "PASS" in docs_done.stdout,
        f"gate-docs.sh: exit {docs_done.returncode}, out={(docs_done.stdout + docs_done.stderr).strip()[-200:]!r}",
    )

    # 4. Ruff lint check on scripts/instances/.
    ruff_done = subprocess.run(
        ["ruff", "check", "--line-length", "120", str(HERE)],
        cwd=str(REPO),
        capture_output=True,
        text=True,
        timeout=60,
        check=False,
    )
    expect.that(
        ruff_done.returncode == 0,
        f"ruff check scripts/instances/: exit {ruff_done.returncode}, out={(ruff_done.stdout + ruff_done.stderr).strip()[-200:]!r}",
    )


# ---------------------------------------------------------------- runner


def check_sv7(suite: InstanceSuite, expect: Expect) -> None:
    instances = [{"name": "agents", "profile": "light"}, {"name": "zeta", "profile": "light"}]
    with suite.env(config=BASE_WINDOW_CFG, instances=instances) as env:
        env.start_server("agents")
        win = env.open_window("main")
        win.open_settings("Servers")
        time.sleep(0.5)
        for inst, state_prefix in (("main", "Running "), ("agents", "Running "), ("zeta", "Stopped")):
            more = win.scroll_settings_to_control(f"More for {inst}", group=f"instance-card:{inst}")
            need(more, f"{inst}: no card buttons")
            time.sleep(0.3)
            name = next((c for c in win.lines_of("server-card-name") if c.get("instance") == inst), None)
            state = next((c for c in win.lines_of("server-card-state") if c.get("instance") == inst), None)
            if not expect.that(name is not None and state is not None,
                               f"{inst}: server-card-name {name is not None}, server-card-state {state is not None}"):
                continue
            assert name is not None and state is not None
            expect.equal(f"{inst} name text", name.get("text"), inst)
            expect.that(str(state.get("text") or "").startswith(state_prefix),
                        f"{inst} state text {state.get('text')!r} does not start with {state_prefix!r}")
            for what, line in (("name", name), ("state", state)):
                width, need_width = int(line["box"][2]), float(line.get("text_width") or 0)
                expect.that(need_width > 0 and width >= need_width - 1,
                            f"{inst} {what} {line.get('text')!r}: box {width} px wide, its text needs {need_width:g}")
            buttons = win.controls(screen="settings", group=f"instance-card:{inst}")
            under = max(name["box"][1] + name["box"][3], state["box"][1] + state["box"][3])
            above = [str(b.get("label")) for b in buttons if b["box"][1] < under]
            expect.that(not above, f"{inst}: buttons {above} start above the name and state's bottom ({under})")
            if buttons:
                left = min(b["box"][0] for b in buttons)
                expect.that(abs(left - name["box"][0]) <= 2,
                            f"{inst}: the buttons start at x {left}, the name at {name['box'][0]}")


CHECKS: dict[str, tuple[str, Callable[[InstanceSuite, Expect], None]]] = {
    "SV1": ("servers-page-entry", check_sv1),
    "SV2": ("cards-order-and-actions", check_sv2),
    "SV3": ("add-server-validation", check_sv3),
    "SV4": ("settings-s0-and-reset", check_sv4),
    "SV5": ("in-pane-window-refused", check_sv5),
    "SV6": ("controls-docs-and-cursor", check_sv6),
    "SV7": ("card-name-and-state", check_sv7),
}

FAULTS: dict[str, list[str]] = {
    "servers-page-missing": ["SV1"],
    "servers-wrong-card-order": ["SV2"],
    "remove-enabled-with-panes": ["SV2"],
    "add-dialog-accepts-bad-name": ["SV3"],
    "servers-reset-wipes-list": ["SV4"],
    "window-opens-in-pane": ["SV5"],
    "servers-control-wrong-height": ["SV6"],
    "light-cursor-pointer": ["SV6"],
    "server-card-name-hidden": ["SV7"],
}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--app", default=os.environ.get("BOLTTY_BIN") or str(REPO / "target/release/boltty"))
    parser.add_argument("--server", help="session server binary (defaults to sibling boltty-server)")
    parser.add_argument("--cli", help="CLI binary (defaults to sibling boltty-cli)")
    parser.add_argument("--fault", choices=sorted(FAULTS))
    parser.add_argument("--only", help="comma-separated check numbers, e.g. SV1,SV4")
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

    suite = InstanceSuite(GATE, "BOLTTY_SERVERS_UI_WORK", "servers-ui", app, server, cli, args.fault, args.keep)
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))
    for number in wanted:
        name, check = CHECKS[number]
        suite.run(number, name, check)
    return suite.finish()


if __name__ == "__main__":
    sys.exit(main())
