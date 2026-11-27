#!/usr/bin/env python3
"""Gate for the minor findings of the usability triage that are bugs against the docs or the approved designs.

Usage: gate_minor.py [--app PATH] [--fault NAME] [--keep] [--only N1|N2|...]

Runs boltty-gpui (--app, else $BOLTTY_GPUI_BIN, else target/release/boltty-gpui) under Xvfb at scale 1 in the side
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
     Enter), and on each of its pages (the segments of group settings-pages).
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

Prints one "PASS Nn name" or "FAIL Nn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted faults
(a boltty-gpui built with the control-faults feature, see control_record.rs), each failing its check:
  chips-overflow N1, sticky-wrong-block N2, meta-overflow N3, settings-moves N4, middle-click-dead N5,
  startup-error-hidden N6.
"""

import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "side-tabs"))
sys.path.insert(0, str(HERE.parent / "window-chrome"))
from chrome_harness import VULKAN_ICD, Fail, start_xvfb, until
from pane_api import blocks, click_output, cursor_row_text, to_shell, wait_for
from side_window import SideWindow

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(
    arg("--app", os.environ.get("BOLTTY_GPUI_BIN", REPO / "target/release/boltty-gpui"))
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
SETTLE_SECONDS = 1.0
PASTE_LINE, PASTE_OUTPUT = "echo m7-pasted-ok", "m7-pasted-ok"

NAMES = {
    "N1": "chips-fit",
    "N2": "sticky-line",
    "N3": "meta-in-pane",
    "N4": "settings-place",
    "N5": "middle-click-input",
    "N6": "startup-error",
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
        if c.get("kind") == "segment" and c.get("group") == "settings-pages"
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
        else "no settings-pages segments to visit",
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
        "VK_DRIVER_FILES": VULKAN_ICD,
    }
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


# ---------------------------------------------------------------- the windows


def config_writer(work):
    work.mkdir(parents=True, exist_ok=True)
    path = work / "config.xml"
    path.write_text(
        '<?xml version="1.0"?>\n<boltty version="1">\n'
        "  <new_window_panes>1</new_window_panes>\n"
        "  <restore_layout>false</restore_layout>\n"
        "  <tools_panel>on</tools_panel>\n"
        "  <command_input>editor</command_input>\n"
        "</boltty>\n",
        encoding="utf-8",
    )
    return path


def run_window(number, step):
    work = Path(tempfile.mkdtemp(prefix="boltty-minor-"))
    try:
        try:
            win = SideWindow(
                work,
                APP,
                {},
                fault=FAULT,
                extra_env={"SHELL": "/bin/bash", "PATH": FIXED_PATH},
                keep=KEEP,
                config_file=config_writer,
            )
        except Fail as error:
            check(number, False, f"the window did not start: {error}")
            return
        try:
            until(lambda: win.screen("main-window"), "the window draws", 20)
            time.sleep(SETTLE_SECONDS)
            try:
                step(win)
            except (Fail, KeyError, IndexError, TypeError, ValueError) as error:
                if number not in results:
                    check(number, False, f"stopped: {error!r}")
        finally:
            win.close()
    finally:
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)


def main():
    steps = {
        "N1": chips_fit,
        "N2": sticky_line,
        "N3": meta_in_pane,
        "N4": settings_place,
        "N5": middle_click_input,
    }
    for number, step in steps.items():
        if not ONLY or number == ONLY:
            run_window(number, step)
    if not ONLY or ONLY == "N6":
        startup_error()
    wanted = [n for n in NAMES if not ONLY or n == ONLY]
    passed = all(results.get(n) for n in wanted)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
