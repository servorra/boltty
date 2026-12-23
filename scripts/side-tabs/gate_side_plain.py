#!/usr/bin/env python3
"""Gate: the side tabs scroll in the window as people run it, with no control record.

Usage: gate_side_plain.py [--app PATH]

The other side-tab gates read the control record, and recording adds elements to the window, so a layout that is right
only while it records passes them all. This gate starts the program with no BOLTTY_ variable set, in a private headless
sway (Wayland, 2560 x 1440), with 40 tabs grouped per project in 5 open projects, each tab with a name that never
changes, turns a real wheel over the side tabs through a virtual pointer and judges screenshots. It works on a packaged
program too.

  P1 wheel-down    6 notches down change at least 2 % of the list's pixels (still rows change none)
  P2 wheel-back    12 notches up bring the list back: at most 0.2 % of its pixels differ from the start
  P3 last-tab      200 notches down, then 6 more, change at most 0.2 %: the list has an end, and it differs from the start
  P4 status-line   the status line under the column is the same before and after P1 (at most 0.2 %)

Prints one "PASS Pn name" or "FAIL Pn name: why" per check, then PASS (exit 0) or FAIL (exit 1).
"""

from __future__ import annotations

import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
for folder in ("scripts", "scripts/side-tabs", "scripts/window-chrome", "scripts/windows", "scripts/editor",
               "scripts/terminal-pane"):
    sys.path.insert(0, str(REPO / folder))
import boltty_config_xml
from boltty_gate_app import render_env, stop_processes, window_servers
from chrome_harness import Fail, until
from gate_close_time import SWAY_CONFIG, SwayIPC, make_repos
from virtual_pointer import VirtualPointer
from windows_kit import RawConn

TABS, PROJECTS = 40, 5
# The window is 1600 x 1000 in the middle of the output.
LEFT, TOP, WIDTH, HEIGHT = 480, 220, 1600, 1000
LIST = (LEFT, TOP + 150, 232, 780)
STATUS = (LEFT, TOP + HEIGHT - 28, 232, 26)
MOVED, SAME = 0.02, 0.002


def differs(one: Path, two: Path, box: tuple[int, int, int, int]) -> float:
    """The share of the pixels in `box` that differ between two screenshots of the whole window."""
    x, y, width, height = box
    crop = f"{width}x{height}+{x - LEFT}+{y - TOP}"
    result = subprocess.run(
        ["compare", "-metric", "AE", "-fuzz", "8%", "-extract", crop, str(one), str(two), "null:"],
        check=False, capture_output=True, text=True,
    )
    if result.returncode > 1:
        raise Fail(f"compare: {result.stderr.strip()[-200:]}")
    return float(result.stderr.split()[0]) / (width * height)


def main() -> int:
    app = Path(sys.argv[sys.argv.index("--app") + 1] if "--app" in sys.argv else REPO / "target/release/boltty").resolve()
    results: list[bool] = []

    def check(name: str, passed: bool, why: str) -> None:
        results.append(passed)
        print(f"PASS {name}" if passed else f"FAIL {name}: {why}", flush=True)

    work = Path(tempfile.mkdtemp(prefix="boltty-side-plain-"))
    procs: list[subprocess.Popen[bytes]] = []
    sock = work / "window.sock"
    ipc = owner = pointer = None
    try:
        for name in ("home", "config", "data", "state/boltty", "cache", "runtime"):
            (work / name).mkdir(parents=True, mode=0o700)
        home, runtime = work / "home", work / "runtime"
        (home / ".bashrc").write_text("unset PROMPT_COMMAND\nPS1='$ '\n", encoding="utf-8")
        boltty_config_xml.mark_logo_shown(str(work / "state"))
        repos = make_repos(work / "repos", PROJECTS)
        config = work / "config.json"
        config.write_text(json.dumps({
            "post_ai": False, "tab_style": "vertical", "tab_groups": "project", "tools_panel": "off",
            "restore_layout": False, "cursor_blink": "off", "change_counts": False,
        }), encoding="utf-8")
        folds = {"": True, str(home): True, **{str(repo): True for repo in repos}}
        (work / "state/boltty/side-folds.json").write_text(json.dumps(folds), encoding="utf-8")
        dropped = ("XDG_", "BOLTTY", "WAYLAND", "DISPLAY", "DBUS", "SWAYSOCK", "GIT_")
        env = {key: value for key, value in os.environ.items() if not key.startswith(dropped)}
        env.update(HOME=str(home), XDG_CONFIG_HOME=str(work / "config"), XDG_DATA_HOME=str(work / "data"),
                   XDG_STATE_HOME=str(work / "state"), XDG_CACHE_HOME=str(work / "cache"),
                   XDG_RUNTIME_DIR=str(runtime), SHELL="/bin/bash", TZ="UTC", GSETTINGS_BACKEND="memory")
        render_env(env)
        env = {key: value for key, value in env.items() if not key.startswith("BOLTTY_")}
        (work / "sway.conf").write_text(SWAY_CONFIG, encoding="utf-8")
        headless = {"WLR_BACKENDS": "headless", "WLR_HEADLESS_OUTPUTS": "1", "WLR_LIBINPUT_NO_DEVICES": "1",
                    "WLR_RENDERER": "pixman"}
        with (work / "sway.err").open("wb") as errors:
            procs.append(subprocess.Popen(["sway", "--config", str(work / "sway.conf")], env={**env, **headless},
                                          stdout=subprocess.DEVNULL, stderr=errors))
        ipc_path = until(lambda: next(iter(runtime.glob("sway-ipc.*.sock")), None), "sway's socket", 20)
        display = until(lambda: next((p for p in runtime.glob("wayland-*") if p.suffix != ".lock"), None),
                        "the Wayland socket", 20)
        env["WAYLAND_DISPLAY"] = display.name
        ipc = SwayIPC(ipc_path)
        with (work / "window.err").open("wb") as errors:
            window = subprocess.Popen(
                [str(app), "--socket", str(sock), "--config", str(config), "--size", f"{WIDTH}x{HEIGHT}"],
                env=env, cwd=home, stdout=subprocess.DEVNULL, stderr=errors)
        procs.append(window)
        until(lambda: window.poll() is not None or sock.exists(), "the window's server", 25)
        until(lambda: ipc.has_pid(window.pid), "the window", 25)
        owner = RawConn(sock)
        owner.auth(Path(f"{sock}.owner").read_text(encoding="utf-8").strip())
        group = owner.call(3, "windows_list")["windows"][0]["id"]
        for index in range(1, TABS):
            tab = owner.call(1, "open_tab", rows=24, cols=80)["tab_id"]
            owner.call(1, "run", tab_id=tab, argv=["bash", "-i"], cwd=str(repos[index % PROJECTS]))
            owner.call(3, "tab_rename", tab_id=tab, name=f"Tab number {index}")
            owner.call(3, "tab_move", tab_id=tab, window=group)
        pointer = VirtualPointer(str(display), 2560, 1440)
        # On the gap at the column's left edge, where no row lights up under the pointer.
        pointer.move(LEFT + 300, TOP + 500)
        time.sleep(5.0)

        def shot(name: str) -> Path:
            pointer.move(LEFT + 700, TOP + 500)
            time.sleep(1.0)
            path = work / f"{name}.png"
            subprocess.run(["grim", "-g", f"{LEFT},{TOP} {WIDTH}x{HEIGHT}", str(path)], env=env, check=True)
            return path

        def wheel(notches: int) -> None:
            pointer.move(LEFT + 110, TOP + 500)
            time.sleep(0.3)
            for _ in range(abs(notches)):
                pointer.pointer.axis_source(0)
                pointer.pointer.axis_discrete(int(time.monotonic() * 1000) & 0xFFFFFFFF, 0, 15.0,
                                              1 if notches > 0 else -1)
                pointer.pointer.frame()
                pointer.display.roundtrip()
                time.sleep(0.02)
            time.sleep(0.6)

        start = shot("start")
        wheel(6)
        down = shot("down")
        change = differs(start, down, LIST)
        check("P1 wheel-down", change >= MOVED, f"{change:.2%} of the list changed, want at least {MOVED:.0%}")
        status = differs(start, down, STATUS)
        wheel(-12)
        change = differs(start, shot("back"), LIST)
        check("P2 wheel-back", change <= SAME, f"{change:.2%} of the list differs from the start, want at most {SAME:.1%}")
        wheel(200)
        end = shot("end")
        wheel(6)
        change, far = differs(end, shot("past"), LIST), differs(start, end, LIST)
        check("P3 last-tab", change <= SAME and far >= MOVED,
              f"past the end {change:.2%} changed (want at most {SAME:.1%}); end and start differ by {far:.2%}")
        check("P4 status-line", status <= SAME, f"{status:.2%} of the status line changed, want at most {SAME:.1%}")
        if "--keep" in sys.argv:
            print(f"kept: {work}", file=sys.stderr)
    except (Fail, OSError, subprocess.SubprocessError) as error:
        check("P0 fixture", False, str(error))
    finally:
        for thing in (pointer, ipc, owner):
            if thing is not None:
                try:
                    thing.close()
                except (OSError, RuntimeError):
                    pass
        for proc in reversed(procs):
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    proc.kill()
        stop_processes(window_servers(sock))
        if "--keep" not in sys.argv:
            shutil.rmtree(work, ignore_errors=True)
    passed = bool(results) and all(results)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
