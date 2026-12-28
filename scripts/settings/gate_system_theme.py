#!/usr/bin/env python3
"""Gate: the "system" theme follows the desktop's colour scheme.

With `theme` "system" the window shows the appearance the desktop asks for through the XDG desktop portal (Settings,
org.freedesktop.appearance color-scheme): dark for 1, light for 2, and the new one when the desktop changes it while
the window runs. This is the path the window really uses (gpui-ce reads the portal); the gate puts a stand-in portal
(fake_portal.py) on a private session bus of its own.

Usage: gate_system_theme.py [--app PATH] [--only T1,...,T5] [--fault NAME] [--keep]

Each check: a private dbus-daemon (a config of its own: a unix socket in the work folder, no services it could
start) and fake_portal.py on it; a window
(boltty, --app, else $BOLTTY_BIN, else target/release/boltty, built with control-faults) in the side tabs harness
(Xvfb) with DBUS_SESSION_BUS_ADDRESS set to that bus and config {theme system, tools_panel off}. The appearance shown
is the "appearance" of the window's last `theme` record line. Both helpers are ended (and their exit checked) when the
check ends, whatever its result.

Expected results, fixed before the run:
  T1 desktop-dark    the portal says 1 (prefer dark) from the start: within 5 s of the window drawing, the portal has
                     logged a Read or ReadOne of org.freedesktop.appearance color-scheme (the bus works) and the
                     appearance is "dark", unchanged 2 s later.
  T2 desktop-light   the portal says 2 (prefer light): the same, with "light".
  T3 desktop-change  the portal says 2: "light" as in T2. Then it changes to 1 (SettingChanged): within 2 s "dark".
                     Then back to 2: within 2 s "light".
  T4 no-preference   the portal says 0 (no preference), as docs/themes.md has it: "dark" as in T1. Then it changes to 2:
                     within 2 s "light", and back to 0: within 2 s "dark".
  T5 no-desktop      no session bus at all: "dark" within 5 s of the window drawing, unchanged 2 s later.

Prints one "PASS Tn name" or "FAIL Tn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted fault
(BOLTTY_CONTROL_FAULT): system-theme-always-dark, "system" shows dark whatever the desktop says (as 2.5.0); it must
fail T2, T3 and T4 (T1 and T5 pass, dark is what they expect). A window from 2.6.0 to 2.7.1 takes no preference and no
desktop for light: T4 and T5 fail there.
"""

from __future__ import annotations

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
sys.path.insert(0, str(REPO / "scripts/side-tabs"))
sys.path.insert(0, str(REPO / "scripts/window-chrome"))
from chrome_harness import Fail, until
from side_window import SideWindow

ARGS = sys.argv[1:]


def arg(name: str, default: str | None = None) -> str | None:
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(arg("--app", os.environ.get("BOLTTY_BIN", str(REPO / "target/release/boltty"))) or "").resolve()
FAULT = arg("--fault")
ONLY = set((arg("--only", "") or "").split(",")) - {""}
KEEP = "--keep" in ARGS
NAMES = {"T1": "desktop-dark", "T2": "desktop-light", "T3": "desktop-change", "T4": "no-preference", "T5": "no-desktop"}
FAULTS = {"system-theme-always-dark": {"T2", "T3", "T4"}}
NONE, DARK, LIGHT = 0, 1, 2
APPEARANCE = {NONE: "dark", DARK: "dark", LIGHT: "light"}
FIRST_SECONDS, STEADY_SECONDS, CHANGE_SECONDS = 5.0, 2.0, 2.0
results: dict[str, bool] = {}


def check(number: str, passed: bool, why: str = "") -> None:
    if number in results:
        return
    results[number] = bool(passed)
    print(f"PASS {number} {NAMES[number]}" if passed else f"FAIL {number} {NAMES[number]}: {why}", flush=True)


class Desktop:
    """A private session bus with the stand-in portal on it."""

    def __init__(self, work: Path, scheme: int) -> None:
        self.work = work
        self.scheme_file = work / "scheme"
        self.log = work / "portal.log"
        self.scheme_file.write_text(f"{scheme}\n")
        self.log.write_text("")
        bus = work / "bus.sock"
        self.address = f"unix:path={bus}"
        # A bus of its own that starts no services: the stock session config would start a real keyring when the
        # session server looks for one, and the server's start then waits for it.
        config = work / "bus.conf"
        config.write_text(
            "<!DOCTYPE busconfig PUBLIC \"-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN\"\n"
            " \"http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd\">\n"
            "<busconfig><type>session</type><listen>" + self.address + "</listen><auth>EXTERNAL</auth>"
            "<policy context=\"default\"><allow send_destination=\"*\" eavesdrop=\"true\"/>"
            "<allow eavesdrop=\"true\"/><allow own=\"*\"/></policy></busconfig>\n",
            encoding="utf-8",
        )
        self.daemon = subprocess.Popen(
            ["dbus-daemon", f"--config-file={config}", "--nofork", "--nopidfile"],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            start_new_session=True,
        )
        self.portal: subprocess.Popen | None = None
        until(bus.exists, "the private session bus starts", 5)
        ready = work / "portal.ready"
        self.portal = subprocess.Popen(
            [sys.executable, "-I", str(HERE / "fake_portal.py"), str(self.scheme_file), str(self.log), str(ready)],
            env={"PATH": "/usr/bin:/bin", "DBUS_SESSION_BUS_ADDRESS": self.address},
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            start_new_session=True,
        )
        until(ready.exists, "the stand-in portal owns its name", 5)

    def set(self, scheme: int) -> None:
        self.scheme_file.write_text(f"{scheme}\n")
        assert self.portal is not None
        self.portal.send_signal(signal.SIGUSR1)

    def read_logged(self) -> bool:
        return any(
            line.split()[:3] in (["Read", "org.freedesktop.appearance", "color-scheme"],
                                 ["ReadOne", "org.freedesktop.appearance", "color-scheme"])
            for line in self.log.read_text().splitlines()
        )

    def close(self) -> None:
        for process in (self.portal, self.daemon):
            if process is None or process.poll() is not None:
                continue
            os.killpg(process.pid, signal.SIGTERM)
            try:
                process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                os.killpg(process.pid, signal.SIGKILL)
                process.wait(timeout=5)


def appearance(win: SideWindow) -> str | None:
    lines = [line for line in win.records() if line.get("record") == "theme"]
    return str(lines[-1].get("appearance")) if lines else None


def shows(win: SideWindow, want: str, seconds: float) -> bool:
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        if appearance(win) == want:
            return True
        time.sleep(0.05)
    return appearance(win) == want


def run(number: str, scheme: int, step) -> None:
    work = Path(tempfile.mkdtemp(prefix="boltty-system-theme-"))
    desktop = None
    try:
        desktop = Desktop(work, scheme)
        (work / "window").mkdir()
        win = SideWindow(
            work / "window",
            APP,
            {"theme": "system", "tools_panel": "off"},
            fault=FAULT,
            extra_env={"DBUS_SESSION_BUS_ADDRESS": desktop.address},
            keep=KEEP,
        )
        try:
            until(lambda: win.screen("main-window"), "the window draws", 20)
            step(win, desktop)
        finally:
            win.close()
    except Fail as error:
        check(number, False, str(error))
    finally:
        if desktop is not None:
            desktop.close()
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)


def first(win: SideWindow, desktop: Desktop, scheme: int) -> str | None:
    want = APPEARANCE[scheme]
    if not shows(win, want, FIRST_SECONDS) and not desktop.read_logged():
        return f"the window never read color-scheme from the portal (log {desktop.log.read_text()!r})"
    if not desktop.read_logged():
        return "the window shows the appearance without reading color-scheme from the portal"
    if appearance(win) != want:
        return f"desktop {scheme}: appearance {appearance(win)!r} after {FIRST_SECONDS:g} s, want {want!r}"
    time.sleep(STEADY_SECONDS)
    if appearance(win) != want:
        return f"desktop {scheme}: appearance {appearance(win)!r} {STEADY_SECONDS:g} s later, want {want!r}"
    return None


def t1(win: SideWindow, desktop: Desktop) -> None:
    why = first(win, desktop, DARK)
    check("T1", not why, why or "")


def t2(win: SideWindow, desktop: Desktop) -> None:
    why = first(win, desktop, LIGHT)
    check("T2", not why, why or "")


def t3(win: SideWindow, desktop: Desktop) -> None:
    changes("T3", win, desktop, LIGHT, (DARK, LIGHT))


def t4(win: SideWindow, desktop: Desktop) -> None:
    changes("T4", win, desktop, NONE, (LIGHT, NONE))


def t5() -> None:
    """A window with no session bus: SideWindow passes none on."""
    work = Path(tempfile.mkdtemp(prefix="boltty-system-theme-"))
    try:
        win = SideWindow(work, APP, {"theme": "system", "tools_panel": "off"}, fault=FAULT, keep=KEEP)
        try:
            until(lambda: win.screen("main-window"), "the window draws", 20)
            shows(win, "dark", FIRST_SECONDS)
            time.sleep(STEADY_SECONDS)
            check("T5", appearance(win) == "dark", f"no desktop: appearance {appearance(win)!r}, want 'dark'")
        finally:
            win.close()
    except Fail as error:
        check("T5", False, str(error))
    finally:
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)


def changes(number: str, win: SideWindow, desktop: Desktop, start: int, then: tuple[int, ...]) -> None:
    """The appearance at `start`, then after each change of the desktop."""
    why = first(win, desktop, start)
    if why:
        check(number, False, why)
        return
    problems = []
    for scheme in then:
        desktop.set(scheme)
        if not shows(win, APPEARANCE[scheme], CHANGE_SECONDS):
            problems.append(f"desktop changed to {scheme}: appearance {appearance(win)!r} after "
                            f"{CHANGE_SECONDS:g} s, want {APPEARANCE[scheme]!r}")
            break
    check(number, not problems, "; ".join(problems))


def main() -> int:
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(1))
    if unknown := [number for number in sorted(ONLY) if number not in NAMES]:
        print(f"no such check: {', '.join(unknown)}; the checks are {', '.join(NAMES)}", file=sys.stderr)
        return 2
    if FAULT and FAULT not in FAULTS:
        raise SystemExit(f"unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
    for number, scheme, step in (("T1", DARK, t1), ("T2", LIGHT, t2), ("T3", LIGHT, t3), ("T4", NONE, t4)):
        if ONLY and number not in ONLY:
            continue
        run(number, scheme, step)
    if not ONLY or "T5" in ONLY:
        t5()
    passed = all(results.values()) and bool(results)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
