#!/usr/bin/env python3
"""Gate for the minor findings of the usability triage that are bugs against the docs or the approved designs.

Usage: gate_minor.py [--app PATH] [--fault NAME] [--keep] [--only N1|N2|...]

Runs boltty (--app, else $BOLTTY_BIN, else target/release/boltty) under Xvfb at scale 1 in the side
tabs harness, one fresh window per check: bash, Editor input, one pane, tools panel on, PATH=/usr/bin:/bin. Boxes
are device pixels from the control record (scripts/window-chrome/RECORD.md); pane text and blocks come from the
session server (pane_api.py). Expected results, fixed before the run:

  N1 chips-fit (triage m1). docs/terminal.md: the input's chips row holds the folder, branch, shell and the agent
     access switch, with the Shell | Agent switch at its right. With the shell in a folder whose name is 135
     characters long, 3 s after the cd (the chips are read once a second) the controls "Agent access" (switch),
     "Shell" and "Agent" (segments) are each in the record and each box lies wholly inside the pane's box.
  N2 sticky-line (m2). docs/terminal.md: "When a block's command row has scrolled off the top while its output
     still shows, a sticky line at the top of the pane names the command." After `seq 1 300` and then `seq 1 100`
     (both longer than the pane), at the bottom of the view only the second block's output shows, so the sticky
     line names "seq 1 100". Read from the landmark `sticky-line` (index 0) and its `text`: the command it names,
     "" and the box [0,0,0,0] while none shows. Within 2 s its text is "seq 1 100" and its box is not empty.
  N3 meta-in-pane (m3). The meta row's text belongs to its block, inside its pane. With the shell in the long
     folder and `true` run there, after Ctrl+Shift+D (split right) every `meta-text` landmark with an area lies
     wholly inside the left pane's box (pane landmark 0), within 3 s.
  N4 settings-place (m5). Settings is one panel, placed from the window's size only: its `settings-panel` box is the
     same when it is opened from the title bar's gear (control 3), with Ctrl+, and from the palette ("settings",
     Enter), and on each of its pages (the section list's list-row items, group settings-pages).
  N5 middle-click-input (m7). docs/shortcuts.md, command input: "Ctrl+Shift+V, middle click: Paste into the text";
     mouse: "Drag: Select text; selecting copies it to the PRIMARY selection". With `echo m7-pasted-ok` on the
     pane's first row (typed `clear; printf 'echo m7-pasted-ok\\n'`), a triple click on that row (pane-text landmark)
     selects it; a middle click in the input's text line (half way between the bottom of the "Agent access" switch
     and the bottom of the pane), then Enter: one new block, command "echo m7-pasted-ok", output "m7-pasted-ok", exit
     0, within 5 s.
  N6 startup-error (m8). When the session server cannot start, the window says why. The window is started as a
     person starts it (no --socket, so it starts its own server at $XDG_RUNTIME_DIR/boltty/server.sock), outside
     the harness, with XDG_RUNTIME_DIR a folder whose name alone is 140 characters long, so the server's socket path
     is longer than a Unix socket allows. The window exits non-zero within 40 s and what it prints holds the
     server's reason, "shorter than SUN_LEN".

Marc's decisions of 2026-11-25:
  N7 one-pane-start (Y30). A new window opens with one pane unless the config says two: three fresh windows, with no
     new_window_panes, with <new_window_panes>2</new_window_panes> and with the bad value 7, have 1, 2 and 1 panes
     (the owner API's workspace) 2 s after they draw.
  N8 idle-not-needs-you (Y32). An idle full-screen program is not "needs you"; a bell is. Side tabs on (tab_style
     vertical). A stand-in for an editor runs in the pane (the alternate screen, the terminal raw, "~" rows, then a
     read that waits for a key): from the moment its rows show, for 5 s, the first side-tab-row's `state` is never
     "waiting" (the row's "needs you"). Then, the stand-in left with q, `sleep 1; printf
     '\\a'; sleep 20`: within 6 s that state is "waiting".
  N9 config-error-fix (Y33). A configuration error says how to fix it. A plain start as in N6 with XDG_RUNTIME_DIR made
     group-writable (mode 0775): the window exits non-zero and what it prints holds the folder's full path and "chmod
     go-w <that path>". The settings folder is N17's.
  N10 palette-shortcuts (Y34). The palette lists every action with a shortcut. Ctrl+Shift+P, nothing typed, the list
     walked with Down to its end: its palette-row controls (group palette-rows) include "Find" with `keys`
     "Ctrl+Shift+F", "Open file" "Ctrl+Shift+O", "Next session" "Ctrl+Tab" and "Start an agent" "Ctrl+Shift+G" (the
     Keys page's names; the key table's first chord of each action, keys.rs). "Compose" was listed until the window
     was decided to offer no Compose before it has a compose box (2026-11-30; gate_compose_key.py checks that).

Housekeeping of the session server:
  N11 shell-folder-cleanup. A starting server removes the shell-integration folders no server and no shell uses, and
     nothing else. A plain start as in N6, whose $XDG_RUNTIME_DIR/boltty/ holds beforehand: shell-0.0.1-<uid>
     (unused), shell-0.0.2-<uid> (a `sleep 60` of ours runs with BOLTTY_SHELL_DIR naming it: an older server's
     shell), shell-0.0.3-<uid> (the gate holds a shared flock on its .in-use: a running server), shell-notes and
     shell-1.0-99999 (other names), shell-0.0.4-<uid> (a symlink to a folder outside) and shell-0.0.5-<uid> (a
     file). 5 s after the window's first frame: shell-0.0.1-<uid> is gone; every other entry, the symlink's target
     and each folder's file are untouched; and exactly one new shell-*-<uid> folder exists, the server's own.
  N14 shell-folder-only-shells. Only a lone bash or zsh gets the shell integration, so only they make the server
     install its scripts folder and clean up old ones. A private session server (--server, no window, its own HOME
     and XDG folders, XDG_RUNTIME_DIR a folder of the gate's, mode 700) whose $XDG_RUNTIME_DIR/boltty/ holds an unused
     shell-0.0.1-<uid> with one file: the owner opens a tab and runs a one-word argv in it, in turn /usr/bin/cat,
     /usr/bin/python3 and tmux. 2 s after each, boltty/ holds no other shell-* entry and shell-0.0.1-<uid> and its
     file are untouched. Control, last (the folder is made once per server): /bin/bash gives, within 2 s, exactly one
     new shell-*-<uid> folder holding boltty.bash, and shell-0.0.1-<uid> is gone; a second such server running zsh
     alone (when zsh is installed) gives one holding boltty.zsh.

Programs' own notifications (Marc's Y32, "a notification"):
  N12 program-notice. Bash in Editor input, side tabs on, the window on a private session D-Bus whose
     org.freedesktop.Notifications is a receiver of the gate's that logs every Notify call (the path notify-send
     takes, as gate-polish-session does). Each line below is sent to the shell through the owner API from an idle
     prompt; "waiting" is the first side-tab-row's state (the row's "needs you"):
     a  `printf '\\e]9;n12-hello\\a'`: within 2 s "waiting", and exactly one notice whose body is "n12-hello"; then
        a key typed into the pane's input (x, then BackSpace): not "waiting" within 3 s.
     b  `printf '\\e]777;notify;n12-title;n12-body\\a'`: within 2 s "waiting" and one notice, summary "n12-title",
        body "n12-body"; a key clears it as in a.
     c  `printf '\\e]9;4;1;50\\a'` (a progress report, not a notification): for 4 s no notice and never "waiting".
     d  malformed and oversized: an OSC 9 whose body is not UTF-8 (bytes ff fe), and one whose body is 5000 x's:
        for 4 s no notice and never "waiting"; the window still runs, and `echo n12-alive` then prints n12-alive.
     e  cleaned: an OSC 9 body "n12-clean" followed by U+202E and U+2066 (an ESC would end the OSC string itself):
        one notice whose body holds "n12-clean" and no character below U+0020, no U+007F and none of U+202A..U+202E
        or U+2066..U+2069.
     f  masked, as the screen is (the server's masking policy, crates/boltty-core/src/masking.rs): (f1) the window
        starts with N12_TEST_TOKEN set to a synthetic 40-character value (a name holding TOKEN, so the server masks
        its value) and an OSC 9 body of "$N12_TEST_TOKEN": one notice whose body is 40 "*"; (f2) an OSC 9 body
        "ghp_" and 36 A's (a known secret pattern, the anchor tests' fixture): one notice whose body is 40 "*".
        Neither notice holds the plain value.
     h  markup: `printf '\\e]777;notify;n12-title;<img src="/x">\\a'`: one notice, summary "n12-title", body
        `&lt;img src="/x"&gt;`: a desktop that reads markup in a body shows the text and opens no file.
     g  a second window with <notify_after_seconds>0</notify_after_seconds>: `printf '\\e]9;n12-quiet\\a'` gives
        "waiting" within 2 s and no notice for 3 s (the setting turns desktop notices off, not the tab's state).
  N13 missing-font. A window whose config has font_family "No Such Mono Gate" (installed nowhere) and one with
     "JetBrains Mono" (bundled), both with font_size 16 (px, the window's default, written out so the value does not
     rest on it): the first prints, on its error
     output, exactly the sentence `font_family "No Such Mono Gate" is not installed, so the terminal uses JetBrains
     Mono; install that font, or choose an installed one in Settings > Appearance`, and within 5 s its status line's
     notice (landmark "notice", as N9 reads it) holds that sentence; the second prints no "is not installed". Both
     panes' cell width (the pane-text landmark's width over the screen's column count, both whole device px) is
     JetBrains Mono's, 9.6 px at 16 px (its advance 600 per 1000 em; boltty_gate_app.gpui_cell at 12 pt, from the
     bundled font file), each within 0.05 px.

The input's chips when they do not fit (the design rulebook: a fact chip is never a stub):
  N15 chips-give-way. A fact chip (folder, branch, shell) is drawn at its full width, or cut but no narrower than
     96 px, or not drawn at all. As the pane narrows: the shell chip goes first; then the branch chip is cut (at its
     end) down to 96 px and then goes; then the folder chip is cut from its start, so the folder's own name stays,
     down to 96 px. The change chip, "Agent access" and the "Shell" and "Agent" segments always stay inside the
     pane. Record: landmark `input-chip`, index pane place x 4 + 0 folder, 1 branch, 2 shell, with "kind", "text"
     (the whole label) and "shown" (the label as drawn, "…" where cut); box [0,0,0,0] when not drawn.
     Window 1440 x 800, tools panel off, one pane, the shell in ~/HIH/atlas-platform/services/web-frontend, a git
     work tree on branch feature/restore-sessions-on-start with one changed file. At 1440 all three are full; their
     widths F, B, S and the free space left of the switch give the room A for the facts at any window width. The
     window is then sized so that A falls half way into each step (shell gone; branch cut; branch gone; folder cut):
     within 2 s each chip is full, cut (its width within 8 px of the room left for it) or not drawn as the rule says.
     Then 1440 wide again and split right (Ctrl+Shift+D): in both panes the chips obey the rule (no cut chip under
     96 px, the order above) and the controls stay inside their pane.
  N16 bad-setting-said. A settings file with a problem is said in the window itself, before Settings is opened: the
     "notice" landmark holds the very words the window prints on standard error between "config <path>: " and "; using
     the default settings", which name the line, the key and what the key takes. It comes up once in 10 s. Three
     windows: (a) <scrollback_lines>-5</scrollback_lines>; (b) a file that ends in the middle of its command_input,
     on line 6, after tools_panel: the notice, once, says that the file is "not complete", names "line 6" and
     "tools_panel", the last setting that could be read, and says that Boltty goes on with the settings it had; (c) a
     file with nothing wrong: no notice, and nothing about the config on standard error. In (c) the file is then given
     (a)'s line while the window is open: the notice comes up once, within 5 s, and names scrollback_lines. A fourth
     window, with a setting Boltty does not know, is the control: its notice is seen once.

Boltty's folders that others can write to (plain starts as in N6; the settings hold tab_style vertical):
  N17 settings-folder-open. $XDG_CONFIG_HOME/boltty with mode 0777, and with mode 0775 and a group that has other
     members: within 15 s the text of the window's "notice" landmark holds "chmod go-w <that path>", once in 25 s,
     and the settings stay in use (a side-tab-row is drawn). With mode 0775 and the user's own private group (their
     primary group, no other member, nobody else's primary group), as a umask of 002 makes it: the settings are in
     use and for 15 s neither the notice nor the output holds "chmod". The same for the file config.xml in it, the
     folder 0700: mode 0666 gives "chmod go-w <the file's path>", 0664 with the private group nothing.
  N18 state-folder-open. $XDG_STATE_HOME/boltty with mode 0777: within 15 s the text of the window's "notice"
     landmark holds "chmod go-w <that path>", and the window is open and draws (sessions/gate_restore.py V18 checks
     what becomes of the saved tabs). With mode 0775 and the user's private group nothing says "chmod" for 15 s.

Prints one "PASS Nn name" or "FAIL Nn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted faults
(a boltty built with the control-faults feature, see control_record.rs), each failing its check:
  chips-overflow N1, sticky-wrong-block N2, meta-overflow N3, settings-moves N4, middle-click-dead N5,
  startup-error-hidden N6, two-panes-at-start N7, idle-needs-you N8, config-error-no-fix N9, palette-drops-find N10,
  shell-cleanup-ignores-use N11, program-notice-ignored N12, program-notice-markup N12 (h: the body goes out as it came),
  missing-font-kept N13 (no sentence, and the system's
  fallback face instead of JetBrains Mono), shell-dir-any-program N14 (the scripts folder installed for any one-word
  argv), chips-stub N15 (the fact chips shrink together into stubs), open-settings-folder-unsaid N17,
  private-group-said N17 N18, open-state-folder-unsaid N18.
"""

import fcntl
import grp
import json
import os
import pwd
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "side-tabs"))
sys.path.insert(0, str(HERE.parent / "window-chrome"))
from boltty_config_xml import mark_logo_shown
from chrome_harness import Conn, Fail, private_folder, render_env, start_xvfb, until
from pane_api import blocks, click_output, cursor_row_text, to_shell, view, wait_for
from side_window import SideWindow

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(
    arg("--app", os.environ.get("BOLTTY_BIN", REPO / "target/release/boltty"))
).resolve()
FAULT = arg("--fault")
KEEP = "--keep" in ARGS
ONLY = arg("--only")

FIXED_PATH = "/usr/bin:/bin"
LONG_FOLDER = "chips-overflow-" + "x" * 120  # 135 characters
LONG_RUNTIME = "r" * 140
FOLDERS = ("home", "config", "data", "state", "cache")
RUN_SECONDS = 5.0
LIVE_SECONDS = 2.0
CHIPS_SECONDS = 3.0
START_SECONDS = 40.0
CONFIG_ERROR_SECONDS = 15.0
IDLE_SECONDS = 5.0
BELL_SECONDS = 6.0
CLEANUP_SECONDS = (
    5.0  # how long after the first frame the old shell folders may take to go
)
NOTICE_SECONDS = (
    2.0  # how long a program's notification may take to reach the tab and the desktop
)
CLEAR_SECONDS = 3.0
QUIET_SECONDS = 4.0
# Made-up values, never real credentials: a 40-character value under a name holding TOKEN, and the shape of a
# GitHub token (the anchor tests' fixture).
N12_ENV_SECRET = "n12-synthetic-" + "q" * 26
PATTERN_SECRET = "ghp_" + "A" * 36
# A stand-in for the desktop's notification daemon on the gate's private bus: it owns
# org.freedesktop.Notifications and appends each Notify call to the file named by argv[1] as one JSON line.
RECEIVER = r"""
import json, sys
import dbus, dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib
DBusGMainLoop(set_as_default=True)
bus = dbus.SessionBus()
name = dbus.service.BusName("org.freedesktop.Notifications", bus)
log = open(sys.argv[1], "a", encoding="utf-8")
class Receiver(dbus.service.Object):
    count = 0
    @dbus.service.method("org.freedesktop.Notifications", in_signature="", out_signature="ssss")
    def GetServerInformation(self):
        return ("gate", "boltty", "1", "1.2")
    @dbus.service.method("org.freedesktop.Notifications", in_signature="", out_signature="as")
    def GetCapabilities(self):
        return ["body"]
    @dbus.service.method("org.freedesktop.Notifications", in_signature="susssasa{sv}i", out_signature="u")
    def Notify(self, app, replace, icon, summary, body, actions, hints, timeout):
        Receiver.count += 1
        log.write(json.dumps({"app": str(app), "summary": str(summary), "body": str(body)}) + "\n")
        log.flush()
        return Receiver.count
Receiver(bus, "/org/freedesktop/Notifications")
print("ready", flush=True)
GLib.MainLoop().run()
"""
PALETTE_SCREENFUL = 15  # more rows than the palette shows at once (10 at 1200 x 800)
PALETTE_SHORTCUTS = {
    "Find": "Ctrl+Shift+F",
    "Open file": "Ctrl+Shift+O",
    "Next session": "Ctrl+Tab",
    "Start an agent": "Ctrl+Shift+G",
}
SETTLE_SECONDS = 1.0
PASTE_LINE, PASTE_OUTPUT = "echo m7-pasted-ok", "m7-pasted-ok"

NAMES = {
    "N1": "chips-fit",
    "N2": "sticky-line",
    "N3": "meta-in-pane",
    "N4": "settings-place",
    "N5": "middle-click-input",
    "N6": "startup-error",
    "N7": "one-pane-start",
    "N8": "idle-not-needs-you",
    "N9": "config-error-fix",
    "N10": "palette-shortcuts",
    "N11": "shell-folder-cleanup",
    "N12": "program-notice",
    "N13": "missing-font",
    "N14": "shell-folder-only-shells",
    "N15": "chips-give-way",
    "N16": "bad-setting-said",
    "N17": "settings-folder-open",
    "N18": "state-folder-open",
}

results = {}


def check(number, passed, why=""):
    results[number] = passed
    name = NAMES[number]
    print(
        f"PASS {number} {name}" if passed else f"FAIL {number} {name}: {why}",
        flush=True,
    )


def inside(box, area):
    """Whether `box` lies wholly inside `area` (both [x, y, w, h])."""
    return (
        box[0] >= area[0]
        and box[1] >= area[1]
        and box[0] + box[2] <= area[0] + area[2]
        and box[1] + box[3] <= area[1] + area[3]
    )


def main_control(win, kind, label):
    line = win.screen("main-window")
    for control in line.get("controls", []) if line else []:
        if control.get("kind") == kind and control.get("label") == label:
            return control
    return None


def shell_ready(win):
    pane = win.pane_of(0)
    until(lambda: win.cwd(pane).endswith("/HIH"), "the shell starts", 20)
    until(lambda: cursor_row_text(win, pane) == "", "the shell's prompt", 20)
    time.sleep(SETTLE_SECONDS)
    return pane


def run_quietly(win, pane, line):
    """Runs `line` in the shell through the owner API and waits for its block to finish."""
    count = len(blocks(win, pane))
    to_shell(win, pane, (line + "\r").encode())
    until(
        lambda: any(b.get("complete") for b in blocks(win, pane)[count:]),
        f"{line!r} finishes",
        20,
    )
    time.sleep(SETTLE_SECONDS)


def go_long(win, pane):
    (win.work / "home" / LONG_FOLDER).mkdir(exist_ok=True)
    run_quietly(win, pane, f"cd ~/{LONG_FOLDER}")


# ---------------------------------------------------------------- the checks


def chips_fit(win):
    pane = shell_ready(win)
    go_long(win, pane)
    time.sleep(CHIPS_SECONDS)
    area = win.landmark_box("pane", 0)
    wanted = (("switch", "Agent access"), ("segment", "Shell"), ("segment", "Agent"))
    problems = []
    for kind, label in wanted:
        control = main_control(win, kind, label)
        if control is None:
            problems.append(f"no {kind} {label!r} in the record")
        elif not inside(control["box"], area):
            problems.append(
                f"{label!r} box {control['box']} reaches outside the pane {area}"
            )
    check("N1", not problems, "; ".join(problems))


def sticky_line(win):
    pane = shell_ready(win)
    run_quietly(win, pane, "seq 1 300")
    run_quietly(win, pane, "seq 1 100")

    def named():
        line = win.landmark_lines("sticky-line").get(0)
        if not line or not line.get("box") or line["box"][2] <= 0:
            return None
        return line.get("text")

    shown = wait_for(lambda: named() == "seq 1 100", LIVE_SECONDS)
    line = win.landmark_lines("sticky-line").get(0)
    check(
        "N2",
        shown,
        "the sticky line should name 'seq 1 100' "
        + (
            "(no sticky-line landmark in the record)"
            if line is None
            else f"(landmark box {line.get('box')}, text {line.get('text')!r})"
        ),
    )


def meta_in_pane(win):
    pane = shell_ready(win)
    go_long(win, pane)
    run_quietly(win, pane, "true")
    click_output(win, 0)
    win.key("ctrl+shift+d")
    until(lambda: len(win.panes()) == 2, "the split opens", 10)

    def outside():
        left = win.landmark_box("pane", 0)
        metas = [
            line["box"]
            for line in win.landmark_lines("meta-text").values()
            if line.get("box") and line["box"][2] > 0
        ]
        if not metas:
            return ["no meta-text landmark with an area"]
        return [box for box in metas if not inside(box, left)]

    fits = wait_for(lambda: not outside(), CHIPS_SECONDS)
    check(
        "N3",
        fits,
        f"meta-text boxes outside the left pane {win.landmark_box('pane', 0)}: {outside()}",
    )


def settings_box(win):
    line = win.screen("settings")
    if not (line and line.get("controls")):
        return None
    return win.landmark_box("settings-panel")


def settings_place(win):
    shell_ready(win)
    seen = []

    def opened(how):
        if not wait_for(lambda: settings_box(win) is not None, LIVE_SECONDS):
            raise Fail(f"Settings did not open from {how}")
        time.sleep(0.5)
        seen.append((how, settings_box(win)))

    def close():
        win.key("Escape")
        wait_for(lambda: settings_box(win) is None, LIVE_SECONDS)
        win.away()

    gear = next(
        (c for c in win.screen("main-window")["controls"] if c.get("id") == 3), None
    )
    win.click_box(gear["box"])
    win.away()
    opened("the gear")
    line = win.screen("settings")
    pages = [
        c
        for c in line["controls"]
        if c.get("kind") == "list-row" and c.get("group") == "settings-pages"
    ]
    for page in pages:
        segment = next(
            (
                c
                for c in win.screen("settings")["controls"]
                if c.get("group") == "settings-pages"
                and c.get("label") == page["label"]
            ),
            page,
        )
        win.click_box(segment["box"])
        win.away()
        wait_for(
            lambda p=page: win.screen("settings").get("page") == p["label"],
            LIVE_SECONDS,
        )
        time.sleep(0.5)
        seen.append((f"page {page['label']}", settings_box(win)))
    close()
    win.key("ctrl+comma")
    opened("Ctrl+,")
    close()
    win.key("ctrl+shift+p")
    time.sleep(0.5)
    win.type("settings")
    time.sleep(0.5)
    win.key("Return")
    opened("the palette")
    close()
    first = seen[0][1]
    differ = [(how, box) for how, box in seen if box != first]
    check(
        "N4",
        bool(pages) and not differ,
        f"the panel from the gear is {first}; different: {differ}"
        if pages
        else "no section-list items (settings-pages) to visit",
    )


def middle_click_input(win):
    pane = shell_ready(win)
    switch = main_control(win, "switch", "Agent access")
    area = win.landmark_box("pane", 0)
    if switch is None:
        check("N5", False, "no 'Agent access' switch to find the input's line by")
        return
    line_x = area[0] + area[2] / 2
    line_y = (switch["box"][1] + switch["box"][3] + area[1] + area[3]) / 2
    win.move(line_x, line_y)
    time.sleep(0.15)
    win.x("click", "1")
    time.sleep(0.4)
    count = len(blocks(win, pane))
    win.type("clear; printf '" + PASTE_LINE + "\\n'")
    win.key("Return")
    until(
        lambda: any(b.get("complete") for b in blocks(win, pane)[count:]),
        "the printf finishes",
        10,
    )
    time.sleep(SETTLE_SECONDS)
    row = win.landmark_box("pane-text", 0)
    win.move(row[0] + 20, row[1] + row[3] / 2)
    time.sleep(0.15)
    win.x("click", "--repeat", "3", "--delay", "80", "1")
    time.sleep(0.5)
    win.move(line_x, line_y)
    time.sleep(0.15)
    win.x("click", "2")
    time.sleep(0.5)
    count = len(blocks(win, pane))
    win.key("Return")
    wait_for(
        lambda: any(b.get("complete") for b in blocks(win, pane)[count:]), RUN_SECONDS
    )
    time.sleep(0.3)
    new = blocks(win, pane)[count:]
    if pasted(new):
        check("N5", True)
        return
    # Not part of the verdict: a middle click on the output area tells a missing selection from a dead input.
    click_output(win, 0)
    box = win.landmark_box("pane", 0)
    win.move(box[0] + box[2] / 2, box[1] + box[3] / 4)
    time.sleep(0.15)
    win.x("click", "2")
    time.sleep(0.5)
    count = len(blocks(win, pane))
    win.key("Return")
    wait_for(
        lambda: any(b.get("complete") for b in blocks(win, pane)[count:]), RUN_SECONDS
    )
    selection = (
        "a middle click on the output area does paste it, so the selection is there"
        if pasted(blocks(win, pane)[count:])
        else "a middle click on the output area pasted nothing either, so the selection may be missing"
    )
    check(
        "N5",
        False,
        f"a middle click in the input then Enter should run {PASTE_LINE!r} "
        f"(new blocks {[(b.get('command'), (b.get('output') or '').strip()[:40]) for b in new]}); {selection}",
    )


def pasted(new):
    """Whether `new` is the one block the pasted line makes."""
    return (
        len(new) == 1
        and new[0].get("command") == PASTE_LINE
        and (new[0].get("output") or "").strip() == PASTE_OUTPUT
        and new[0].get("exit_code") == 0
    )


def startup_error():
    """Starts the window as a person does, with no --socket, so it starts its own session server under a
    XDG_RUNTIME_DIR whose path is too long for the server's socket."""
    work = Path(tempfile.mkdtemp(prefix="boltty-minor-"))
    runtime = work / LONG_RUNTIME
    for folder in (runtime, *(work / name for name in FOLDERS)):
        folder.mkdir(mode=0o700, parents=True)
    work.chmod(0o700)
    xvfb, display = start_xvfb("1400x900x24")
    mark_logo_shown(str(work / "state"))
    env = {
        "PATH": FIXED_PATH,
        "HOME": str(work / "home"),
        "XDG_RUNTIME_DIR": str(runtime),
        "XDG_CONFIG_HOME": str(work / "config"),
        "XDG_DATA_HOME": str(work / "data"),
        "XDG_STATE_HOME": str(work / "state"),
        "XDG_CACHE_HOME": str(work / "cache"),
        "DISPLAY": display,
        "SHELL": "/bin/bash",
    }
    render_env(env)
    if FAULT:
        env["BOLTTY_CONTROL_FAULT"] = FAULT
    try:
        try:
            run = subprocess.run(
                [str(APP), "--size", "800x600"],
                check=False,
                env=env,
                cwd=str(work / "home"),
                capture_output=True,
                text=True,
                errors="replace",
                timeout=START_SECONDS,
            )
        except subprocess.TimeoutExpired:
            check("N6", False, f"the window did not exit within {START_SECONDS:g} s")
            return
        said = (run.stdout + run.stderr).strip()
        check(
            "N6",
            run.returncode != 0 and "shorter than SUN_LEN" in said,
            f"the window should exit non-zero giving the server's reason 'shorter than SUN_LEN' "
            f"(exit {run.returncode}, it says {said[-200:]!r})",
        )
    finally:
        xvfb.terminate()
        xvfb.wait(timeout=10)
        stop_started_under(work)
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)


def stop_started_under(work):
    """Ends any process this check started (a session server left running), found by `work` in its command line."""
    for proc in Path("/proc").iterdir():
        if not proc.name.isdigit() or int(proc.name) == os.getpid():
            continue
        try:
            command = (proc / "cmdline").read_bytes().replace(b"\0", b" ")
        except OSError:
            continue
        if str(work).encode() in command:
            try:
                os.kill(int(proc.name), signal.SIGTERM)
            except ProcessLookupError:
                pass


# ---------------------------------------------------------------- Marc's decisions of 2026-11-25


def pane_counts():
    """N7: the panes of three fresh windows, with no setting, with 2 and with the bad value 7."""
    got = []
    for setting, expected in ((None, 1), ("2", 2), ("7", 1)):
        counted = []

        def count(win, counted=counted):
            time.sleep(2)
            counted.append(len(win.panes()))

        if not with_window(config_writer(panes=setting), count):
            check(
                "N7", False, f"the window with new_window_panes {setting} did not start"
            )
            return
        got.append((setting, expected, counted[0]))
    wrong = [(s, e, c) for s, e, c in got if c != e]
    check(
        "N7",
        not wrong,
        "; ".join(
            f"new_window_panes {s or '(none)'}: {c} pane(s), expected {e}"
            for s, e, c in wrong
        ),
    )


def first_row_state(win):
    line = win.landmark_lines("side-tab-row").get(0)
    return line.get("state") if line else None


# A full-screen program that waits for a key, as an editor with an empty buffer does; q leaves it.
IDLE_PROGRAM = """import sys, termios, tty
before = termios.tcgetattr(0)
tty.setraw(0)
sys.stdout.write("\\x1b[?1049h\\x1b[H" + "\\r\\n".join("~" * 5) + "\\x1b[H")
sys.stdout.flush()
while sys.stdin.buffer.raw.read(1) != b"q":
    pass
termios.tcsetattr(0, termios.TCSADRAIN, before)
sys.stdout.write("\\x1b[?1049l")
"""


def idle_not_needs_you(win):
    pane = shell_ready(win)
    program = win.work / "idle_program.py"
    program.write_text(IDLE_PROGRAM, encoding="utf-8")
    to_shell(win, pane, f"/usr/bin/python3 {program}\r".encode())
    if not wait_for(lambda: "~" in [row.strip() for row in view(win, pane)], 10):
        check("N8", False, "the idle full-screen program did not show its rows")
        return
    states = []
    end = time.monotonic() + IDLE_SECONDS
    while time.monotonic() < end:
        states.append(first_row_state(win))
        time.sleep(0.5)
    to_shell(win, pane, b"q")
    until(lambda: cursor_row_text(win, pane) == "", "the idle program exits", 10)
    time.sleep(SETTLE_SECONDS)
    to_shell(win, pane, b"sleep 1; printf '\\a'; sleep 20\r")
    rang = wait_for(lambda: first_row_state(win) == "waiting", BELL_SECONDS)
    to_shell(win, pane, b"\x03")
    problems = []
    if "waiting" in states:
        problems.append(
            f"an idle full-screen program showed as needs you (states over {IDLE_SECONDS:g} s: "
            f"{sorted(set(map(str, states)))})"
        )
    if not rang:
        problems.append(
            f"a bell did not show needs you within {BELL_SECONDS:g} s (state {first_row_state(win)!r})"
        )
    check("N8", not problems, "; ".join(problems))


def plain_start(runtime_mode, config_mode, watch, prepare=None):
    """Starts the window plainly (no --socket, so it starts its own session server under XDG_RUNTIME_DIR), with the
    runtime folder and $XDG_CONFIG_HOME/boltty made with the given modes and the control record on. `prepare(work)`
    runs before the start; `watch(work, window, said, record)` while the window runs (said: the file of everything
    it prints; record: the control record's file), and its result is returned. The window, its Xvfb and anything
    started under the work folder are stopped afterwards."""
    work = Path(tempfile.mkdtemp(prefix="boltty-minor-"))
    work.chmod(0o700)
    runtime = work / "runtime"
    for folder in (runtime, *(work / name for name in FOLDERS), work / "config/boltty"):
        folder.mkdir(mode=0o700, parents=True, exist_ok=True)
    runtime.chmod(runtime_mode)
    (work / "config/boltty").chmod(config_mode)
    if prepare:
        prepare(work)
    xvfb, display = start_xvfb("1400x900x24")
    record, said = work / "record.jsonl", work / "said.txt"
    mark_logo_shown(str(work / "state"))
    env = {
        "PATH": FIXED_PATH,
        "HOME": str(work / "home"),
        "XDG_RUNTIME_DIR": str(runtime),
        "XDG_CONFIG_HOME": str(work / "config"),
        "XDG_DATA_HOME": str(work / "data"),
        "XDG_STATE_HOME": str(work / "state"),
        "XDG_CACHE_HOME": str(work / "cache"),
        "DISPLAY": display,
        "SHELL": "/bin/bash",
        "BOLTTY_CONTROL_RECORD": str(record),
    }
    render_env(env)
    if FAULT:
        env["BOLTTY_CONTROL_FAULT"] = FAULT
    window = None
    try:
        with said.open("wb") as out:
            window = subprocess.Popen(
                [str(APP), "--size", "800x600"],
                env=env,
                cwd=str(work / "home"),
                stdout=out,
                stderr=subprocess.STDOUT,
            )
        return watch(work, window, said, record)
    finally:
        if window is not None and window.poll() is None:
            window.terminate()
            window.wait(timeout=10)
        xvfb.terminate()
        xvfb.wait(timeout=10)
        stop_started_under(work)
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)


def error_watch(wanted, seconds):
    """A watch for plain_start: waits up to `seconds` for the text `wanted(work)` in what the window prints or in a
    notice or error-banner landmark, or for the window to exit; returns (exit code or None, what it printed, found,
    the text)."""

    def watch(work, window, said, record):
        text = wanted(work)

        def shown():
            words = said.read_text(errors="replace")
            if record.exists():
                words += "\n".join(
                    line
                    for line in record.read_text(errors="replace").splitlines()
                    if '"notice"' in line or '"error-banner"' in line
                )
            return text in words

        found = (
            wait_for(lambda: shown() or window.poll() is not None, seconds) and shown()
        )
        return window.poll(), said.read_text(errors="replace").strip(), found, text

    return watch


def config_error_fix():
    problems = []
    code, said, found, text = plain_start(
        0o775,
        0o700,
        error_watch(lambda work: f"chmod go-w {work / 'runtime'}", START_SECONDS),
    )
    if code in (None, 0) or not found:
        problems.append(
            f"a group-writable runtime folder: the window should exit non-zero saying {text!r} "
            f"(exit {code}, it says {said[-160:]!r})"
        )
    check("N9", not problems, "; ".join(problems))


def shell_folder_cleanup():
    """N11: the server removes the shell folders no server and no shell uses, and nothing else."""
    uid = os.getuid()
    held = []

    def prepare(work):
        boltty = work / "runtime/boltty"
        boltty.mkdir(mode=0o700)
        for name in (
            f"shell-0.0.1-{uid}",
            f"shell-0.0.2-{uid}",
            f"shell-0.0.3-{uid}",
            "shell-notes",
            "shell-1.0-99999",
        ):
            (boltty / name).mkdir(mode=0o700)
            (boltty / name / "kept.txt").write_text("n11\n", encoding="utf-8")
        target = work / "link-target"
        target.mkdir(mode=0o700)
        (target / "kept.txt").write_text("n11\n", encoding="utf-8")
        (boltty / f"shell-0.0.4-{uid}").symlink_to(target)
        (boltty / f"shell-0.0.5-{uid}").write_text(
            "a file, not a folder\n", encoding="utf-8"
        )
        # In use by an older server's shell: a process of ours with BOLTTY_SHELL_DIR naming it.
        held.append(
            subprocess.Popen(
                ["sleep", "60"],
                env={
                    "PATH": FIXED_PATH,
                    "BOLTTY_SHELL_DIR": str(boltty / f"shell-0.0.2-{uid}"),
                },
            )
        )
        # In use by a running server: a shared lock on its .in-use file.
        lock = (boltty / f"shell-0.0.3-{uid}" / ".in-use").open("w")
        fcntl.flock(lock, fcntl.LOCK_SH)
        held.append(lock)

    def watch(work, window, said, record):
        boltty = work / "runtime/boltty"
        drew = wait_for(
            lambda: (
                record.exists()
                and '"main-window"' in record.read_text(errors="replace")
            ),
            30,
        )
        if not drew:
            return [
                f"the window drew no frame (it says {said.read_text(errors='replace').strip()[-160:]!r})"
            ]
        time.sleep(CLEANUP_SECONDS)
        problems = []
        if (boltty / f"shell-0.0.1-{uid}").exists():
            problems.append(f"the unused shell-0.0.1-{uid} is still there")
        for name in (
            f"shell-0.0.2-{uid}",
            f"shell-0.0.3-{uid}",
            "shell-notes",
            "shell-1.0-99999",
        ):
            if not (boltty / name / "kept.txt").is_file():
                problems.append(f"{name} was touched")
        link = boltty / f"shell-0.0.4-{uid}"
        if not link.is_symlink() or not (work / "link-target/kept.txt").is_file():
            problems.append(f"the symlink shell-0.0.4-{uid} or its target was touched")
        if not (boltty / f"shell-0.0.5-{uid}").is_file():
            problems.append(f"the file shell-0.0.5-{uid} was touched")
        prepared = {f"shell-0.0.{n}-{uid}" for n in range(1, 6)}
        own = [
            entry.name
            for entry in boltty.iterdir()
            if entry.name.startswith("shell-")
            and entry.name.endswith(f"-{uid}")
            and entry.name not in prepared
            and entry.is_dir()
            and not entry.is_symlink()
        ]
        if len(own) != 1:
            problems.append(
                f"the server's own shell folder: expected exactly one new shell-*-{uid}, found {own}"
            )
        return problems

    try:
        problems = plain_start(0o700, 0o700, watch, prepare)
    finally:
        for thing in held:
            if isinstance(thing, subprocess.Popen):
                thing.terminate()
                thing.wait(timeout=10)
            else:
                thing.close()
    check("N11", not problems, "; ".join(problems))


def palette_shortcuts(win):
    shell_ready(win)
    win.key("ctrl+shift+p")
    if not wait_for(lambda: palette_rows(win), LIVE_SECONDS):
        check("N10", False, "Ctrl+Shift+P opened no palette rows")
        return
    seen, unchanged = {}, 0
    # Down moves the selection through the rows on screen before the list scrolls, so the walk ends only after more
    # presses than a screenful (PALETTE_SCREENFUL) bring nothing new.
    while unchanged <= PALETTE_SCREENFUL and len(seen) < 200:
        before = len(seen)
        seen.update(palette_rows(win))
        unchanged = unchanged + 1 if len(seen) == before else 0
        win.key("Down")
        time.sleep(0.2)
    win.key("Escape")
    wrong = {
        label: seen.get(label, "(no row)")
        for label, keys in PALETTE_SHORTCUTS.items()
        if seen.get(label) != keys
    }
    check(
        "N10",
        not wrong,
        f"rows whose shortcut is not the expected one: {wrong} (expected {PALETTE_SHORTCUTS}; "
        f"{len(seen)} rows seen)",
    )


def palette_rows(win):
    """{label: keys} of the palette rows the record holds now."""
    line = win.screen("palette")
    return {
        c.get("label"): c.get("keys")
        for c in (line.get("controls", []) if line else [])
        if c.get("kind") == "palette-row" and c.get("group") == "palette-rows"
    }


class NoticeBus:
    """A private session D-Bus with the gate's notification receiver (RECEIVER) on it."""

    def __init__(self):
        self.folder = Path(tempfile.mkdtemp(prefix="boltty-minor-bus-"))
        self.log = self.folder / "notices.jsonl"
        self.log.touch()
        # The stock session config starts services on request, in the bus's own environment: with the user's HOME that
        # is the user's keyring, which the session server asks before it opens its socket. So this bus starts none, and
        # its HOME and XDG folders are its own.
        config = self.folder / "bus.conf"
        config.write_text(
            f"<busconfig><type>session</type><listen>unix:path={self.folder / 'bus.sock'}</listen>"
            '<auth>EXTERNAL</auth><policy context="default"><allow send_destination="*" eavesdrop="true"/>'
            '<allow eavesdrop="true"/><allow own="*"/></policy></busconfig>',
            encoding="utf-8",
        )
        env = {"PATH": FIXED_PATH}
        for name, folder in (
            ("HOME", "home"),
            ("XDG_CONFIG_HOME", "config"),
            ("XDG_DATA_HOME", "data"),
            ("XDG_RUNTIME_DIR", "run"),
        ):
            private_folder(self.folder / folder)
            env[name] = str(self.folder / folder)
        self.daemon = subprocess.Popen(
            ["dbus-daemon", f"--config-file={config}", "--nofork", "--print-address=1"],
            env=env,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            text=True,
        )
        self.address = self.daemon.stdout.readline().strip()
        self.receiver = subprocess.Popen(
            [sys.executable, "-c", RECEIVER, str(self.log)],
            env={"PATH": FIXED_PATH, "DBUS_SESSION_BUS_ADDRESS": self.address},
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            text=True,
        )
        if self.receiver.stdout.readline().strip() != "ready":
            self.close()
            raise Fail("the notification receiver did not start")

    def notices(self):
        return [json.loads(line) for line in self.log.read_text().splitlines() if line]

    def close(self):
        for process in (self.receiver, self.daemon):
            if process.poll() is None:
                process.terminate()
                process.wait(timeout=10)
        shutil.rmtree(self.folder, ignore_errors=True)


BIDI = {chr(c) for c in (*range(0x202A, 0x202F), *range(0x2066, 0x206A))}


def clean(text):
    return not any(ord(ch) < 0x20 or ord(ch) == 0x7F or ch in BIDI for ch in text)


def program_notice(bus):
    def run(win):
        pane = shell_ready(win)
        click_output(win, 0)
        problems = []

        def waiting():
            return first_row_state(win) == "waiting"

        def send(script):
            to_shell(win, pane, script.encode() + b"\r")

        def answer(label):
            win.type("x")
            win.key("BackSpace")
            if not wait_for(lambda: not waiting(), CLEAR_SECONDS):
                problems.append(
                    f"{label}: a key typed into the pane did not clear needs you within {CLEAR_SECONDS:g} s"
                )

        def notified(label, script, good):
            """Sends `script`; wants "waiting" and exactly one new notice that `good(notice)` accepts."""
            count = len(bus.notices())
            send(script)
            shown = wait_for(waiting, NOTICE_SECONDS)
            wait_for(lambda: len(bus.notices()) > count, NOTICE_SECONDS)
            time.sleep(0.5)
            new = bus.notices()[count:]
            if not shown:
                problems.append(
                    f"{label}: the side tab did not show needs you within {NOTICE_SECONDS:g} s (state {first_row_state(win)!r})"
                )
            if len(new) != 1 or not good(new[0]):
                problems.append(
                    f"{label}: expected one matching desktop notice, got {new}"
                )
            answer(label)

        def quiet(label, script):
            """Sends `script`; wants no notice and never "waiting" for QUIET_SECONDS."""
            count = len(bus.notices())
            send(script)
            states = []
            end = time.monotonic() + QUIET_SECONDS
            while time.monotonic() < end:
                states.append(first_row_state(win))
                time.sleep(0.3)
            new = bus.notices()[count:]
            if "waiting" in states or new:
                problems.append(
                    f"{label}: expected nothing shown, got states {sorted(set(map(str, states)))} and notices {new}"
                )

        notified(
            "a OSC 9", r"printf '\e]9;n12-hello\a'", lambda n: n["body"] == "n12-hello"
        )
        notified(
            "b OSC 777",
            r"printf '\e]777;notify;n12-title;n12-body\a'",
            lambda n: n["summary"] == "n12-title" and n["body"] == "n12-body",
        )
        quiet("c progress", r"printf '\e]9;4;1;50\a'")
        quiet("d not UTF-8", r"printf '\e]9;\xff\xfe\a'")
        quiet("d oversized", r"""printf '\e]9;%s\a' "$(printf 'x%.0s' $(seq 5000))" """)
        if win.process.poll() is not None:
            problems.append("d: the window exited")
        else:
            count = len(blocks(win, pane))
            send("echo n12-alive")
            ran = wait_for(
                lambda: any(
                    (b.get("output") or "").strip() == "n12-alive"
                    for b in blocks(win, pane)[count:]
                ),
                RUN_SECONDS,
            )
            if not ran:
                problems.append(
                    "d: after them `echo n12-alive` did not print n12-alive"
                )
        notified(
            "e cleaned",
            r"printf '\e]9;n12-clean\342\200\256\342\201\246\a'",
            lambda n: (
                "n12-clean" in n["body"] and clean(n["body"]) and clean(n["summary"])
            ),
        )
        notified(
            "f1 masked environment secret",
            "printf '\\e]9;%s\\a' \"$N12_TEST_TOKEN\"",
            lambda n: (
                n["body"] == "*" * len(N12_ENV_SECRET)
                and N12_ENV_SECRET not in json.dumps(n)
            ),
        )
        notified(
            "f2 masked secret pattern",
            r"printf '\e]9;" + PATTERN_SECRET + r"\a'",
            lambda n: (
                n["body"] == "*" * len(PATTERN_SECRET)
                and PATTERN_SECRET not in json.dumps(n)
            ),
        )
        notified(
            "h markup",
            r"""printf '\e]777;notify;n12-title;<img src="/x">\a'""",
            lambda n: n["summary"] == "n12-title" and n["body"] == '&lt;img src="/x"&gt;',
        )
        check_n12(problems)

    return run


def program_notice_quiet(bus):
    """N12 g: with notify_after_seconds 0 the tab still shows needs you, and no desktop notice goes out."""

    def run(win):
        pane = shell_ready(win)
        count = len(bus.notices())
        to_shell(win, pane, rb"printf '\e]9;n12-quiet\a'" + b"\r")
        shown = wait_for(lambda: first_row_state(win) == "waiting", NOTICE_SECONDS)
        time.sleep(CLEAR_SECONDS)
        new = bus.notices()[count:]
        problems = []
        if not shown:
            problems.append(
                f"g: with notify_after_seconds 0 the side tab should still show needs you (state {first_row_state(win)!r})"
            )
        if new:
            problems.append(
                f"g: with notify_after_seconds 0 no desktop notice should go out (got {new})"
            )
        GATHERED.extend(problems)

    return run


GATHERED = []


def check_n12(problems):
    GATHERED.extend(problems)


def program_notices():
    try:
        bus = NoticeBus()
    except (Fail, OSError) as error:
        check("N12", False, f"the private notification bus did not start: {error}")
        return
    try:
        env = {
            "DBUS_SESSION_BUS_ADDRESS": bus.address,
            "N12_TEST_TOKEN": N12_ENV_SECRET,
        }
        side_tabs = config_writer(extra="  <tab_style>vertical</tab_style>\n")
        quiet = config_writer(
            extra="  <tab_style>vertical</tab_style>\n  <notify_after_seconds>0</notify_after_seconds>\n"
        )
        for config, step in (
            (side_tabs, program_notice(bus)),
            (quiet, program_notice_quiet(bus)),
        ):
            if not with_window(config, step, env):
                GATHERED.append("a window did not start")
    finally:
        bus.close()
    check("N12", not GATHERED, "; ".join(GATHERED))


# ---------------------------------------------------------------- the windows


# ---------------------------------------------------------------- N15: chips that give way

CHIP_MIN, CHIP_GAP, CHIP_TOLERANCE = 96, 6, 8
CHIP_KINDS = ("folder", "branch", "shell")
CHIP_FOLDER = "HIH/atlas-platform/services/web-frontend"
CHIP_BRANCH = "feature/restore-sessions-on-start"
CHIP_WINDOW = 1440


def git_fixture(win):
    repo = win.work / "home" / CHIP_FOLDER
    repo.mkdir(parents=True)
    env = {**os.environ, "GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1", "HOME": str(win.work / "home")}
    identity = ["-c", "user.name=gate", "-c", "user.email=gate@example.invalid"]

    def git(*args):
        subprocess.run(["git", *identity, "-C", str(repo), *args], env=env, check=True, capture_output=True)

    git("init", "-q", "-b", CHIP_BRANCH)
    (repo / "main.txt").write_text("one\n", encoding="utf-8")
    git("add", "main.txt")
    git("commit", "-q", "-m", "fixture")
    (repo / "main.txt").write_text("one\ntwo\n", encoding="utf-8")


def fact_chips(win, place):
    """{kind: landmark line} of pane `place`'s fact chips, each line as last written."""
    return {kind: win.landmark_lines("input-chip").get(place * 4 + k) or {} for k, kind in enumerate(CHIP_KINDS)}


def chip_state(line):
    box = line.get("box") or [0, 0, 0, 0]
    if not box[2]:
        return "gone", 0
    return ("full" if line.get("shown") == line.get("text") else "cut"), box[2]


def chip_problems(win, place, area):
    """The rule's invariants for one pane: no stubs, the order of giving way, the cut sides, the controls inside."""
    chips = fact_chips(win, place)
    if not all(chips.values()):
        return [f"pane {place}: no input-chip lines for {[k for k, line in chips.items() if not line]}"]
    states = {kind: chip_state(line)[0] for kind, line in chips.items()}
    problems = []
    for kind, line in chips.items():
        state, width = chip_state(line)
        box = line.get("box")
        if state == "cut" and width < CHIP_MIN:
            problems.append(f"pane {place}: the {kind} chip is a stub, {width} px ({line.get('shown')!r})")
        if state != "gone" and not inside(box, area):
            problems.append(f"pane {place}: the {kind} chip {box} reaches outside the pane {area}")
    if states["shell"] == "cut":
        problems.append(f"pane {place}: the shell chip is cut")
    if states["shell"] != "gone" and (states["branch"], states["folder"]) != ("full", "full"):
        problems.append(f"pane {place}: the shell chip stays while others give way: {states}")
    if states["branch"] != "gone" and states["folder"] != "full":
        problems.append(f"pane {place}: the folder chip gives way before the branch chip is gone: {states}")
    shown = str(chips["branch"].get("shown"))
    if states["branch"] == "cut" and not (shown.endswith("\u2026") and shown.startswith("\u2387 ")):
        problems.append(f"pane {place}: the branch chip is not cut at its end: {shown!r}")
    shown = str(chips["folder"].get("shown"))
    if states["folder"] == "cut" and not (shown.startswith("\u2026") and shown.endswith("web-frontend")):
        problems.append(f"pane {place}: the folder chip is not cut from its start: {shown!r}")
    controls = (win.screen("main-window") or {}).get("controls", [])
    for kind, label in (("switch", "Agent access"), ("segment", "Shell"), ("segment", "Agent")):
        found = [c for c in controls if c.get("kind") == kind and c.get("label") == label
                 and area[0] <= c["box"][0] < area[0] + area[2]]
        if not found or not inside(found[0]["box"], area):
            problems.append(f"pane {place}: {label!r} is not inside the pane")
    change = win.landmark_lines("change-chip").get(place) or {}
    if not (change.get("box") or [0, 0, 0, 0])[2] or not inside(change["box"], area):
        problems.append(f"pane {place}: the change chip is not inside the pane ({change.get('box')})")
    return problems


def chips_wanted(room, full):
    """The rule's state of (folder, branch, shell) with `room` px for the facts; a cut chip with its width."""
    f, b, s = full
    if f + b + s + 2 * CHIP_GAP <= room:
        return [("full", f), ("full", b), ("full", s)]
    if f + b + CHIP_GAP <= room:
        return [("full", f), ("full", b), ("gone", 0)]
    if room - f - CHIP_GAP >= CHIP_MIN:
        return [("full", f), ("cut", room - f - CHIP_GAP), ("gone", 0)]
    if f <= room:
        return [("full", f), ("gone", 0), ("gone", 0)]
    if room >= CHIP_MIN:
        return [("cut", room), ("gone", 0), ("gone", 0)]
    return [("gone", 0), ("gone", 0), ("gone", 0)]


def chips_match(win, want):
    got = [chip_state(line) for line in fact_chips(win, 0).values()]
    return all(g[0] == w[0] and (g[0] != "cut" or abs(g[1] - w[1]) <= CHIP_TOLERANCE)
               for g, w in zip(got, want, strict=True))


def resize(win, width):
    win.x("windowsize", "--sync", win.wid, str(width), "800")
    time.sleep(SETTLE_SECONDS)


def chips_give_way(win):
    pane = shell_ready(win)
    git_fixture(win)
    run_quietly(win, pane, f"cd ~/{CHIP_FOLDER}")
    resize(win, CHIP_WINDOW)
    time.sleep(CHIPS_SECONDS)
    problems = chip_problems(win, 0, win.landmark_box("pane", 0))
    chips = fact_chips(win, 0)
    states = [chip_state(line) for line in chips.values()]
    if [state for state, _ in states] != ["full"] * 3:
        check("N15", False, "; ".join([*problems, f"at {CHIP_WINDOW} px the chips are {states}, want all full"]))
        return
    full = [width for _, width in states]
    last = main_control(win, "switch", "Classic")
    shell_segment = main_control(win, "segment", "Shell")
    # The pane's last switch, Classic, ends the chips' side; the segments' tray starts 2 px left of the first one.
    free = (shell_segment["box"][0] - 2) - (last["box"][0] + last["box"][2]) - 2 * CHIP_GAP
    wide_room = sum(full) + 2 * CHIP_GAP + free
    f, b, s = full
    steps = {
        "shell gone": (f + b + s + 2 * CHIP_GAP + f + b + CHIP_GAP) // 2,
        "branch cut": (f + b + CHIP_GAP + f + CHIP_GAP + CHIP_MIN) // 2,
        "branch gone": (f + CHIP_GAP + CHIP_MIN + f) // 2,
        "folder cut": (f + CHIP_MIN) // 2,
    }
    for name, room in steps.items():
        width = CHIP_WINDOW - (wide_room - room)
        resize(win, width)
        want = chips_wanted(room, full)
        if not wait_for(lambda want=want: chips_match(win, want), 2):
            got = [chip_state(line) for line in fact_chips(win, 0).values()]
            problems.append(f"{name} ({width} px wide, {room} px for the facts): chips {got}, want {want}")
        problems += chip_problems(win, 0, win.landmark_box("pane", 0))
    resize(win, CHIP_WINDOW)
    win.key("ctrl+shift+d")
    until(lambda: win.pane_of(0) != pane, "the split", 10)
    to_shell(win, win.pane_of(0), f"cd ~/{CHIP_FOLDER}\r".encode())
    time.sleep(CHIPS_SECONDS)
    for place in (0, 1):
        problems += chip_problems(win, place, win.landmark_box("pane", place))
    check("N15", not problems, "; ".join(problems[:8]))


def config_writer(panes="1", extra="", tools="on"):
    """A config.xml writer: new_window_panes `panes` (left out when None) and the lines in `extra`."""

    def write(work):
        work.mkdir(parents=True, exist_ok=True)
        path = work / "config.xml"
        path.write_text(
            '<?xml version="1.0"?>\n<boltty version="1">\n'
            + (
                f"  <new_window_panes>{panes}</new_window_panes>\n"
                if panes is not None
                else ""
            )
            + "  <restore_layout>false</restore_layout>\n"
            f"  <tools_panel>{tools}</tools_panel>\n"
            "  <command_input>editor</command_input>\n" + extra + "</boltty>\n",
            encoding="utf-8",
        )
        return path

    return write


def with_window(config, step, extra_env=None):
    """Runs `step(win)` in a fresh window written by `config` (and `extra_env` added to its environment); False when
    the window did not start."""
    work = Path(tempfile.mkdtemp(prefix="boltty-minor-"))
    try:
        try:
            win = SideWindow(
                work,
                APP,
                {},
                fault=FAULT,
                extra_env={
                    "SHELL": "/bin/bash",
                    "PATH": FIXED_PATH,
                    **(extra_env or {}),
                },
                keep=KEEP,
                config_file=config,
            )
        except Fail:
            return False
        try:
            until(lambda: win.screen("main-window"), "the window draws", 20)
            time.sleep(SETTLE_SECONDS)
            step(win)
        finally:
            win.close()
        return True
    finally:
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)


def run_window(number, step, config=None):
    try:
        if not with_window(config or config_writer(), step):
            check(number, False, "the window did not start")
    except (Fail, KeyError, IndexError, TypeError, ValueError) as error:
        if number not in results:
            check(number, False, f"stopped: {error!r}")


MISSING_FAMILY = "No Such Mono Gate"
MISSING_SENTENCE = (
    f'font_family "{MISSING_FAMILY}" is not installed, so the terminal uses JetBrains Mono; install that font, or '
    "choose an installed one in Settings > Appearance"
)
NOTICE_SECONDS_N13 = 5


def font_window(family):
    """(stderr, the notice's text or "", the cell width in device px) of a window whose font_family is `family`."""
    seen = {}

    def step(win):
        pane = win.pane_of(0)
        box = until(
            lambda: win.landmark_box("pane-text", 0), "the pane-text landmark", 10
        )
        cols = win.owner.call(
            4, "screen", tab_id=pane, history_offset=0, history_limit=1
        )["cols"]
        seen["cell"] = box[2] / cols if cols else 0.0

        def notice():
            line = win.landmark_lines("notice").get(0) or {}
            return line.get("text") or ""

        if family == MISSING_FAMILY:
            wait_for(lambda: MISSING_SENTENCE in notice(), NOTICE_SECONDS_N13)
        seen["notice"] = notice()
        seen["stderr"] = win.errors()

    config = config_writer(
        extra=f"  <font_family>{family}</font_family>\n  <font_size>16</font_size>\n"
    )
    if not with_window(config, step):
        raise Fail(f"the window with font_family {family!r} did not start")
    return seen["stderr"], seen["notice"], seen["cell"]


def missing_font():
    sys.path.insert(0, str(HERE.parent))
    from boltty_gate_app import gpui_cell

    want = gpui_cell("JetBrains Mono", 12, 1.0)[0]  # 12 pt = 16 px
    problems = []
    said, notice, cell = font_window(MISSING_FAMILY)
    if MISSING_SENTENCE not in said:
        problems.append(
            f"the window's error output lacks the sentence (it says {said.strip()[-200:]!r})"
        )
    if MISSING_SENTENCE not in notice:
        problems.append(f"the status line's notice is {notice!r}, not the sentence")
    if abs(cell - want) > 0.05:
        problems.append(
            f"with {MISSING_FAMILY!r} the cell is {cell:.3f} px, JetBrains Mono's is {want:.3f}"
        )
    said_jb, _, cell_jb = font_window("JetBrains Mono")
    if "is not installed" in said_jb:
        problems.append(
            f"the JetBrains Mono window says a font is missing: {said_jb.strip()[-200:]!r}"
        )
    if abs(cell_jb - want) > 0.05:
        problems.append(
            f"the JetBrains Mono window's cell is {cell_jb:.3f} px, want {want:.3f}"
        )
    check("N13", not problems, "; ".join(problems))


BAD_LINE = "  <scrollback_lines>-5</scrollback_lines>\n"
CONFIG_SAID = re.compile(r"config [^\n]*?: (line \d+: [^\n]*); using the default settings")


def notices_about(win, words, mark=0):
    """How often the notice began to hold `words`, by the record since line `mark`."""
    count, was = 0, False
    for line in win.records()[mark:]:
        if line.get("record") == "landmark" and line.get("name") == "notice":
            now = any(line.get("box") or [0]) and words in str(line.get("text") or "")
            count += now and not was
            was = now
    return count


def bad_setting_said():
    problems = []

    def broken(work):
        path = config_writer()(work)
        text = path.read_text(encoding="utf-8")
        path.write_text(text[: text.index("</command_input>")], encoding="utf-8")
        return path

    def said(label, wanted):
        def step(win):
            found = until(lambda: CONFIG_SAID.search(win.errors()), f"{label}: the error is printed", 5)[1]
            if missing := [word for word in wanted if word not in found]:
                problems.append(f"{label}: standard error says {found!r}, without {missing}")
            wait_for(lambda: notices_about(win, found), 5)
            time.sleep(10)
            times = notices_about(win, found)
            if times != 1:
                notice = (win.landmark_lines("notice").get(0) or {}).get("text")
                problems.append(f"{label}: the notice said {found!r} {times} times, want once (it says {notice!r})")

        return step

    def cut_short(win):
        words = ("not complete", "line 6", "tools_panel", "goes on with the settings it had")
        wait_for(lambda: notices_about(win, words[0]), 5)
        time.sleep(10)
        text = (win.landmark_lines("notice").get(0) or {}).get("text") or ""
        if missing := [word for word in words if word not in text]:
            problems.append(f"(b): the notice says {text!r}, without {missing}")
        elif (times := notices_about(win, words[0])) != 1:
            problems.append(f"(b): the notice came up {times} times, want once")

    def later(win):
        time.sleep(3)
        text = (win.landmark_lines("notice").get(0) or {}).get("text") or ""
        if CONFIG_SAID.search(win.errors()) or "config" in text:
            problems.append(f"(c) with a good file the window says {text!r}, {win.errors()[-200:]!r}")
        mark = len(win.records())
        path = Path(win.config_path)
        path.write_text(path.read_text(encoding="utf-8").replace("</boltty>", BAD_LINE + "</boltty>"), encoding="utf-8")
        wait_for(lambda: notices_about(win, "scrollback_lines", mark), 5)
        time.sleep(5)
        times = notices_about(win, "scrollback_lines", mark)
        if times != 1:
            problems.append(f"(c) changed while open: the notice named scrollback_lines {times} times, want once")

    def unknown(win):
        named = 'Unknown setting "frobnicate"'
        wait_for(lambda: notices_about(win, named), 5)
        time.sleep(5)
        if (times := notices_about(win, named)) != 1:
            problems.append(f"control: the notice named the unknown setting {times} times, want once")

    windows = (
        ("control", config_writer(extra="  <frobnicate>1</frobnicate>\n"), unknown),
        ("(a)", config_writer(extra=BAD_LINE), said("(a)", ("scrollback_lines", "100000"))),
        ("(b)", broken, cut_short),
        ("(c)", config_writer(), later),
    )
    for label, config, step in windows:
        try:
            if not with_window(config, step):
                problems.append(f"{label}: the window did not start")
        except Fail as error:
            problems.append(f"{label}: {error}")
    check("N16", not problems, "; ".join(problems))


# ---------------------------------------------------------------- N17, N18: folders others can write to


def shared_group():
    """A group of this user's that has another member, so a folder may be given to it; None without one."""
    me = pwd.getpwuid(os.getuid()).pw_name
    for gid in os.getgroups():
        try:
            members = grp.getgrgid(gid).gr_mem
        except KeyError:
            continue
        if gid != pwd.getpwuid(os.getuid()).pw_gid and set(members) - {me}:
            return gid
    return None


def private_group():
    """This user's primary group when nobody else is in it, else None."""
    user = pwd.getpwuid(os.getuid())
    others = [entry.pw_name for entry in pwd.getpwall() if entry.pw_gid == user.pw_gid and entry.pw_uid != user.pw_uid]
    others += [name for name in grp.getgrgid(user.pw_gid).gr_mem if name != user.pw_name]
    return None if others else user.pw_gid


def open_path(name, mode, group):
    """A `prepare` for plain_start: the settings written, then <work>/`name` given to `group` with `mode`."""

    def prepare(work):
        settings = work / "config/boltty/config.xml"
        settings.write_text(
            '<?xml version="1.0"?>\n<boltty version="1">\n  <tab_style>vertical</tab_style>\n</boltty>\n',
            encoding="utf-8",
        )
        settings.chmod(0o600)
        path = work / name
        if path != settings:
            path.mkdir(mode=0o700, parents=True, exist_ok=True)
        # The work folder may hand its own group down, so each case sets the one it is about.
        os.chown(path, -1, group)
        path.chmod(mode)

    return prepare


def folder_watch(name, seconds):
    """A watch for plain_start: up to CONFIG_ERROR_SECONDS for the notice's chmod line, then until `seconds` after
    the start; returns (how often the notice began to hold it, every text that says "chmod", whether a side tab was
    drawn, whether the window is still open)."""

    def watch(work, window, said, record):
        wanted = f"chmod go-w {work / name}"

        def lines(landmark):
            found = []
            for line in record.read_text(errors="replace").splitlines() if record.exists() else []:
                try:
                    entry = json.loads(line)
                except ValueError:
                    continue  # the line being written now
                if entry.get("record") == "landmark" and entry.get("name") == landmark and any(entry.get("box") or [0]):
                    found.append(entry)
            return found

        def texts():
            return [str(entry.get("text") or "") for entry in lines("notice")]

        end = time.monotonic() + seconds
        in_time = wait_for(
            lambda: any(wanted in text for text in texts()) or window.poll() is not None, CONFIG_ERROR_SECONDS
        )
        while time.monotonic() < end and window.poll() is None:
            time.sleep(0.5)
        holds = [wanted in text for text in texts()]
        times = sum(now and not was for was, now in zip([False, *holds], holds, strict=False))
        chmod = [text for text in [*texts(), said.read_text(errors="replace")] if "chmod" in text]
        return times if in_time else 0, chmod, bool(lines("side-tab-row")), window.poll() is None

    return watch


def settings_folder_open():
    problems = []
    shared, private = shared_group(), private_group()
    if shared is None:
        problems.append("not tried: this user has no group with another member")
    if private is None:
        problems.append("not tried: this user's primary group is not private")
    cases = (
        ("folder 0777", "config/boltty", 0o777, os.getgid(), True),
        ("folder 0775 with a shared group", "config/boltty", 0o775, shared, True),
        ("folder 0775 with the user's private group", "config/boltty", 0o775, private, False),
        ("file 0666", "config/boltty/config.xml", 0o666, os.getgid(), True),
        ("file 0664 with the user's private group", "config/boltty/config.xml", 0o664, private, False),
    )
    for label, name, mode, group, told in cases:
        if group is None:
            continue
        times, chmod, vertical, is_open = plain_start(
            0o700, 0o700, folder_watch(name, 25 if told else 15), open_path(name, mode, group)
        )
        if told and times != 1:
            problems.append(f"{label}: the notice gave the chmod line {times} times, want once (said: {chmod[-1:]})")
        if not told and chmod:
            problems.append(f"{label}: want nothing said, got {chmod[-1][-200:]!r}")
        if not (vertical and is_open):
            problems.append(f"{label}: the settings are not in use (side tabs {vertical}, window open {is_open})")
    check("N17", not problems, "; ".join(problems))


def state_folder_open():
    times, chmod, vertical, is_open = plain_start(
        0o700, 0o700, folder_watch("state/boltty", 15), open_path("state/boltty", 0o777, os.getgid())
    )
    problems = []
    if not times:
        problems.append(f"the notice did not give the chmod line in {CONFIG_ERROR_SECONDS:g} s (said: {chmod[-1:]})")
    if not (vertical and is_open):
        problems.append(f"side tabs {vertical}, window open {is_open}, want both")
    private = private_group()
    if private is None:
        problems.append("not tried: this user's primary group is not private")
    else:
        _, chmod, _, is_open = plain_start(
            0o700, 0o700, folder_watch("state/boltty", 15), open_path("state/boltty", 0o775, private)
        )
        if chmod or not is_open:
            problems.append(f"0775 with the user's private group: window open {is_open}, said {chmod[-1:]}, want nothing")
    check("N18", not problems, "; ".join(problems))


class ShellServer:
    """A private session server with no window, for N14: its own HOME and XDG folders, its runtime folder `run`
    (mode 700) holding an unused older scripts folder, and an owner connection."""

    def __init__(self, work):
        self.work = work
        private_folder(work)
        for name in (*FOLDERS, "run", "tmux"):
            private_folder(work / name)
        self.uid = os.getuid()
        self.boltty = work / "run" / "boltty"
        private_folder(self.boltty)
        self.old = self.boltty / f"shell-0.0.1-{self.uid}"
        private_folder(self.old)
        (self.old / "boltty.bash").write_text("# an older server's scripts\n")
        self.sock = work / "s.sock"
        mark_logo_shown(str(work / "state"))
        env = {
            "PATH": FIXED_PATH,
            "HOME": str(work / "home"),
            "SHELL": "/bin/bash",
            "XDG_CONFIG_HOME": str(work / "config"),
            "XDG_DATA_HOME": str(work / "data"),
            "XDG_STATE_HOME": str(work / "state"),
            "XDG_CACHE_HOME": str(work / "cache"),
            "XDG_RUNTIME_DIR": str(work / "run"),
            "TMUX_TMPDIR": str(work / "tmux"),
            "TERM": "xterm-256color",
        }
        if FAULT:
            env["BOLTTY_CONTROL_FAULT"] = FAULT
        self.process = subprocess.Popen(
            [str(Path(APP).with_name("boltty-server")), "--server", "--socket", str(self.sock)],
            env=env,
            stdout=subprocess.DEVNULL,
            stderr=(work / "server.err").open("wb"),
        )

        def ready():
            if self.process.poll() is not None:
                raise Fail(
                    f"server exited: {(work / 'server.err').read_text(errors='replace')[-300:]}"
                )
            return Path(str(self.sock) + ".owner").exists()

        until(ready, "the server's socket", 20)
        self.owner = Conn(self.sock)
        self.owner.call(
            3, "auth", token=Path(str(self.sock) + ".owner").read_text().strip()
        )

    def run(self, argv):
        """Starts `argv` alone in a new tab, as the owner."""
        tab = self.owner.call(1, "open_tab", rows=24, cols=80)["tab_id"]
        self.owner.call(1, "run", tab_id=tab, argv=argv, cwd=str(self.work / "home"))

    def folders(self):
        """The shell-* entries of the runtime folder's boltty/ other than the older one made beforehand."""
        return sorted(
            p.name
            for p in self.boltty.iterdir()
            if p.name.startswith("shell-") and p != self.old
        )

    def old_untouched(self):
        return (
            self.old.is_dir()
            and (self.old / "boltty.bash").read_text()
            == "# an older server's scripts\n"
        )

    def close(self):
        if self.process.poll() is None:
            self.process.terminate()
            try:
                self.process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait()
        # tmux's server outlives the pane; it is found by the same TMUX_TMPDIR.
        subprocess.run(
            ["tmux", "kill-server"],
            env={"PATH": FIXED_PATH, "TMUX_TMPDIR": str(self.work / "tmux")},
            check=False,
            capture_output=True,
        )


def shell_folder_only_shells():
    """N14: only a lone bash or zsh makes the server install its shell scripts folder (and clean up old ones)."""
    problems = []
    tmux = shutil.which("tmux", path=FIXED_PATH) or "/usr/bin/tmux"
    work = Path(tempfile.mkdtemp(prefix="boltty-n14-"))
    try:
        server = ShellServer(work)
        try:
            for argv in (["/usr/bin/cat"], ["/usr/bin/python3"], [tmux]):
                server.run(argv)
                time.sleep(2)
                if server.folders():
                    problems.append(
                        f"{argv[0]} alone made {server.folders()} in the runtime folder"
                    )
                if not server.old_untouched():
                    problems.append(f"{argv[0]} alone removed or changed shell-0.0.1")
                if problems:
                    break
            if not problems:
                server.run(["/bin/bash"])
                made = (
                    wait_for(lambda: len(server.folders()) == 1, 2) and server.folders()
                )
                if not made or not (server.boltty / made[0] / "boltty.bash").is_file():
                    problems.append(
                        f"control: bash gave the folders {server.folders()}, want one holding boltty.bash"
                    )
                elif server.old.exists():
                    problems.append(
                        "control: bash's server left the unused shell-0.0.1"
                    )
        finally:
            server.close()
        zsh = shutil.which("zsh", path=FIXED_PATH)
        if zsh and not problems:
            second = ShellServer(work / "zsh")
            try:
                second.run([zsh])
                made = (
                    wait_for(lambda: len(second.folders()) == 1, 2) and second.folders()
                )
                if not made or not (second.boltty / made[0] / "boltty.zsh").is_file():
                    problems.append(
                        f"control: zsh gave the folders {second.folders()}, want one holding boltty.zsh"
                    )
            finally:
                second.close()
    except (Fail, OSError, KeyError, ValueError) as error:
        problems.append(f"stopped: {error!r}")
    finally:
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)
    check("N14", not problems, "; ".join(problems))


def main():
    if ONLY and ONLY not in NAMES:
        print(f"no such check: {ONLY}; the checks are {', '.join(NAMES)}", file=sys.stderr)
        return 2
    side_tabs = config_writer(extra="  <tab_style>vertical</tab_style>\n")
    windows = {
        "N1": (chips_fit, None),
        "N2": (sticky_line, None),
        "N3": (meta_in_pane, None),
        "N4": (settings_place, None),
        "N5": (middle_click_input, None),
        "N8": (idle_not_needs_you, side_tabs),
        "N10": (palette_shortcuts, None),
    }
    windows["N15"] = (chips_give_way, config_writer(tools="off"))
    for number, (step, config) in windows.items():
        if not ONLY or number == ONLY:
            run_window(number, step, config)
    if not ONLY or ONLY == "N6":
        startup_error()
    if not ONLY or ONLY == "N7":
        try:
            pane_counts()
        except (Fail, KeyError, IndexError, TypeError, ValueError) as error:
            check("N7", False, f"stopped: {error!r}")
    if not ONLY or ONLY == "N9":
        config_error_fix()
    if not ONLY or ONLY == "N11":
        shell_folder_cleanup()
    if not ONLY or ONLY == "N14":
        shell_folder_only_shells()
    if not ONLY or ONLY == "N13":
        try:
            missing_font()
        except (
            Fail,
            KeyError,
            IndexError,
            TypeError,
            ValueError,
            ZeroDivisionError,
        ) as error:
            check("N13", False, f"stopped: {error!r}")
    if not ONLY or ONLY == "N16":
        bad_setting_said()
    if not ONLY or ONLY == "N17":
        settings_folder_open()
    if not ONLY or ONLY == "N18":
        state_folder_open()
    if not ONLY or ONLY == "N12":
        try:
            program_notices()
        except (Fail, KeyError, IndexError, TypeError, ValueError) as error:
            check("N12", False, f"stopped: {error!r}")
    wanted = [n for n in NAMES if not ONLY or n == ONLY]
    passed = all(results.get(n) for n in wanted)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
