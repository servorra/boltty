#!/usr/bin/env python3
"""Gate for a window on a session server from an older build: after a package upgrade the running server stays the old
one until it restarts. Marc hit a dev.94 window on a dev.52 server that could not switch tabs: since dev.61 the window
sends "name": null in every workspace group, and servers before dev.61 refuse unknown fields, so every workspace_set
was refused. The fix leaves out a name that is None, and the window shows the server-build notice at start.

Usage: gate_old_server.py --app NEW --server OLD [--only N1,N2,W1,W2] [--fault NAME] [--keep]

NEW is the window's build (control-faults for --fault), OLD an older build (v2.0.0-dev.60 or earlier) whose
`--server --socket PATH` serves the window. For N1, W1 and W2 the gate starts OLD's server on the window's socket
first, in the window's environment (side_window.SideWindow: private home, display and runtime folder); the window then
attaches to it instead of starting its own. Setup: the only session server whose command line names the work folder is
OLD's process; otherwise the check fails as "setup". W1 and W2 open a second tab (Ctrl+Shift+T) first.

Expected results, fixed before the run:
  N1 notice-old    on OLD's server, within 5 s of the window's first frame, the landmark window-notice's "text" is
                   exactly "Session server is another vV build. Reset it to update (boltty-cli server reset or the
                   palette); that ends its shells.", V the "version" of the "build" in the server's v3 hello;
                   when the hello has no build version, "Session server is an older build. Reset it to update
                   (boltty-cli server reset or the palette); that ends its shells." (the text of
                   boltty_client::session::server_build_notice). Since 2.5 `server restart` hands a server of 2.1 or
                   later over with its shells kept; OLD is older than 2.1 and cannot hand them over, so its notice
                   names `server reset`, which ends them (agreed with the window's builder, 2026-12-17).
  N2 notice-own    on the server the window starts itself (its own build): no window-notice text holding
                   "Restart it to update" or "Reset it to update" in the 5 s after the first frame.
  W1 ctrl-tab      on OLD's server, top tabs: Ctrl+Tab 4 times, 0.5 s apart: after each, workspace_get's "active" is
                   the other tab within 1 s, and the window shows it (its checked tab control) within 1 s.
  W2 side-click    on OLD's server, side tabs: a click on the other tab's row (the list-row in group side-tabs under
                   its side-tab-row landmark), 4 times: the same as W1, the window's shown tab read from the checked
                   row. (Since v2.1.0-dev.3 the project header is a list-row of the same group, and clicking it as
                   if it were a tab folds the project.)

Planted faults (NEW built with control-faults, BOLTTY_CONTROL_FAULT), each with the checks it must fail:
  workspace-name-null   the window sends "name": null in every workspace group again           W1 W2
  build-notice-off      the window shows no server-build notice                                N1
On v2.0.0-dev.96 (0596c38, before the fix) on a dev.52 server: W1 and W2 fail, N1 fails, N2 passes.

Prints one "PASS Xn name" or "FAIL Xn name: why" line per check, then PASS (exit 0) or FAIL (exit 1).
"""

import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "window-chrome"))
import side_window
from chrome_harness import Fail, until
from side_window import SideWindow

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(arg("--app", REPO / "target/release/boltty")).resolve()
OLD = arg("--server")
FAULT = arg("--fault")
KEEP = "--keep" in ARGS
ORDER = ("N1", "N2", "W1", "W2")
ONLY = [n.strip() for n in arg("--only", ",".join(ORDER)).split(",") if n.strip()]

NAMES = {"N1": "notice-old", "N2": "notice-own", "W1": "ctrl-tab", "W2": "side-click"}
SHOWN_LIMIT = 1.0
NOTICE_LIMIT = 5.0
BUILD_WORDS = ("Restart it to update", "Reset it to update")
TAIL = ". Reset it to update (boltty-cli server reset or the palette); that ends its shells."
SWITCHES = 4
LOOK_EVERY = 0.02
CONFIG = {
    "tools_panel": "off",
    "animations": False,
    "cursor_blink": "off",
    "ask_before_closing": False,
}

results = []


def check(number, passed, why=""):
    results.append(passed)
    name = NAMES[number]
    print(
        f"PASS {number} {name}" if passed else f"FAIL {number} {name}: {why}",
        flush=True,
    )


class OldServerWindow(SideWindow):
    """A SideWindow whose socket is served by OLD's server, started first in the window's own environment."""

    def _start(self):
        real_popen = subprocess.Popen
        window = self

        def popen(argv, *args, **kwargs):
            if (
                argv
                and argv[0] == str(window.app)
                and "--socket" in argv
                and not hasattr(window, "old_server")
            ):
                sock = Path(argv[argv.index("--socket") + 1])
                window.old_server = real_popen(
                    [OLD, "--server", "--socket", str(sock)],
                    env=kwargs.get("env"),
                    cwd=kwargs.get("cwd"),
                    stdout=subprocess.DEVNULL,
                    stderr=(window.work / "old-server.err").open("wb"),
                )
                window.procs.append(window.old_server)
                until(lambda: sock.exists(), "the old server's socket", 20)
            return real_popen(argv, *args, **kwargs)

        side_window.subprocess.Popen = popen
        try:
            super()._start()
        finally:
            side_window.subprocess.Popen = real_popen


def servers_of(work):
    """The pids of the session servers whose command line names this work folder."""
    found = []
    for entry in Path("/proc").iterdir():
        if not entry.name.isdigit():
            continue
        try:
            argv = (entry / "cmdline").read_bytes().split(b"\0")
        except OSError:
            continue
        if b"--server" in argv and str(work).encode() in b" ".join(argv):
            found.append(int(entry.name))
    return sorted(found)


def notice(win):
    line = win.landmark_lines("window-notice").get(0) or {}
    return line.get("text") or ""


def tabs(win):
    return [
        c
        for c in win.controls()
        if c.get("kind") == "tab" and c.get("group") != "editor-tabs"
    ]


def tab_rows(win):
    """{tab index: the side-tabs list-row control drawn for that tab}. Since the side tabs' project headers became
    list-rows of the same group, a tab's row is the list-row under the centre of its drawn side-tab-row landmark."""
    found = {}
    for tab, line in win.rows_by_tab().items():
        x, y, w, h = line.get("box") or [0, 0, 0, 0]
        if w <= 0 or h <= 0:
            continue
        cx, cy = x + w / 2, y + h / 2
        for row in win.rows():
            rx, ry, rw, rh = row["box"]
            if rx <= cx < rx + rw and ry <= cy < ry + rh:
                found[tab] = row
    return found


def shown(win, side):
    if side:
        return next(
            (tab for tab, row in sorted(tab_rows(win).items()) if row.get("checked")),
            None,
        )
    return next((place for place, c in enumerate(tabs(win)) if c.get("checked")), None)


def start(work, name, side=False, old=True):
    config = dict(CONFIG, tab_style="vertical" if side else "horizontal")
    kind = OldServerWindow if old else SideWindow
    win = kind(work / name, APP, config, fault=FAULT)
    until(lambda: win.screen("main-window") is not None, "the window draws", 20)
    win.first = time.monotonic()
    if old:
        server = getattr(win, "old_server", None)
        servers = servers_of(win.work)
        if server is None or servers != [server.pid]:
            err = (win.work / "old-server.err").read_text(errors="replace")[-200:]
            raise Fail(
                f"setup: servers for this window {servers}, old server {server.pid if server else 'none'} ({err})"
            )
    return win


def expected_notice(win):
    version = (win.owner.call(3, "hello").get("build") or {}).get("version")
    head = (
        f"Session server is another v{version} build"
        if version
        else "Session server is an older build"
    )
    return head + TAIL


def n1(work):
    win = start(work, "n1")
    try:
        want = expected_notice(win)
        until_time = win.first + NOTICE_LIMIT
        while notice(win) != want and time.monotonic() < until_time:
            time.sleep(0.1)
        check(
            "N1",
            notice(win) == want,
            f"window-notice {notice(win)!r}, want {want!r} within {NOTICE_LIMIT:g} s",
        )
    finally:
        win.close()


def n2(work):
    win = start(work, "n2", old=False)
    try:
        seen = []
        while time.monotonic() < win.first + NOTICE_LIMIT:
            if any(words in notice(win) for words in BUILD_WORDS):
                seen.append(notice(win))
                break
            time.sleep(0.1)
        check(
            "N2",
            not seen,
            f"a build notice on the window's own server: {seen[0] if seen else ''!r}",
        )
    finally:
        win.close()


def switches(number, work, side):
    win = start(work, number.lower(), side=side)
    try:
        win.new_tab()
        win.focus_window()
        win.away()
        late = []
        for round_number in range(1, SWITCHES + 1):
            target = 0 if shown(win, side) == 1 else 1
            since = time.monotonic()
            if side:
                rows = tab_rows(win)
                if target not in rows:
                    raise Fail(
                        f"no side-tab row for tab {target} to click (rows for tabs {sorted(rows)})"
                    )
                win.click_box(rows[target]["box"])
            else:
                win.x("key", "ctrl+Tab")
            seen = served = None
            while time.monotonic() - since < SHOWN_LIMIT:
                if served is None and win.workspace()["active"] == target:
                    served = time.monotonic() - since
                if seen is None and shown(win, side) == target:
                    seen = time.monotonic() - since
                if seen is not None and served is not None:
                    break
                time.sleep(LOOK_EVERY)
            if seen is None or served is None:
                late.append(
                    f"switch {round_number} to tab {target}: server active {win.workspace()['active']}, window "
                    f"shows {shown(win, side)} after {SHOWN_LIMIT:g} s"
                )
            time.sleep(0.5)
        check(
            number,
            not late,
            "; ".join(late) + (f"; notice {notice(win)!r}" if late else ""),
        )
    finally:
        win.close()


def main():
    if unknown := [number for number in sorted(ONLY) if number not in NAMES]:
        print(f"no such check: {', '.join(unknown)}; the checks are {', '.join(NAMES)}", file=sys.stderr)
        return 2
    if not OLD or not Path(OLD).is_file():
        print(f"FAIL: --server must name the old build (got {OLD!r})")
        return 2
    work = Path(tempfile.mkdtemp(prefix="boltty-old-server-"))
    runs = {
        "N1": lambda: n1(work),
        "N2": lambda: n2(work),
        "W1": lambda: switches("W1", work, side=False),
        "W2": lambda: switches("W2", work, side=True),
    }
    wanted = [n for n in ORDER if n in ONLY]
    try:
        for number in wanted:
            try:
                runs[number]()
            except Fail as error:
                check(number, False, f"stopped: {error}")
    finally:
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)
    passed = len(results) == len(wanted) and all(results)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
