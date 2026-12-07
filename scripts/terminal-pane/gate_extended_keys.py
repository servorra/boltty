#!/usr/bin/env python3
"""Extended keys gate: the Kitty keyboard protocol (flags 1 and 8) and xterm's modifyOtherKeys, asked for by a program.

Usage: gate_extended_keys.py --app WINDOW --server SERVER --cli CLI [--reference-app OLD_WINDOW] [--fault NAME]
       [--only E1,E2] [--keep]

Every check runs a private server and window (its own Xvfb, keys typed with xdotool) or a private server alone. The
pane runs a driver: it writes the asking sequences the gate hands it (a command file) and logs, as hex, every byte it
reads, which holds both the keys typed and the terminal's answers to `CSI ? u` and `CSI ? 4 m`. Bytes below are text:
CSI is ESC [.

Checks (expected bytes fixed before the build; the agreed contract, tmp/p2d/contract.md):
  E1   CSI ? u: extended keys on: CSI ? 0 u, after CSI > 1 u: CSI ? 1 u; off: no answer within 1 s
  E2   after CSI > 1 u: Shift+Enter, Ctrl+Enter, Alt+Enter, Esc, Ctrl+I, Tab, Ctrl+M, Enter, a: CSI 13;2u, CSI 13;5u,
       CSI 13;3u, CSI 27u, CSI 105;5u, 09, CSI 109;5u, 0d, a
  E3   after CSI > 9 u: the same keys all as CSI code[;mods]u; CSI ? u answers CSI ? 9 u
  E4   after CSI > 4 ; 2 m: Shift+Enter, Ctrl+Enter, Ctrl+I as CSI 27;mods;code~; reset to 0: 0d; CSI ? 4 m answers
       CSI > 4 ; 2 m
  E5   CSI > 31 u: CSI ? u answers CSI ? 9 u (only the kept flags)
  E6   nothing asked: today's bytes
  E7   the setting turned off while a pane that pushed flag 1 is open: it keeps CSI 13;2u; a new pane: no answer, 0d
  E8   a push on the alternate screen is gone after leaving it
  E9   CSI < u after one push: today's bytes, CSI ? 0 u
  E10  modifyOtherKeys level 1: Shift+Enter, Ctrl+Enter, Shift+Backspace as CSI 27;mods;code~; Ctrl+A 01, Alt+A 1b 61,
       Shift+Tab CSI Z; Ctrl+Tab stays the window's Next tab (nothing reaches the program)
  E11  both asked: Kitty's bytes
  E12  CSI = F ; M u with M 1, 2, 3 and CSI < 2 u: the answers to CSI ? u
  E13  the snapshot's keyboard field
  E14  a paste stays text with flag 8 (bracketed)
  E15  the attached terminal passes CSI 13;2u through as sent
  E16  extended_keys = "yes": the config error
  E17  Settings > Terminal, Extended keys: title, help text, writes, Reset
  E18  (--reference-app) nothing asked: Ctrl+A-Z, Alt+A-Z, modified arrows, F1-F12, Shift+Tab, Ctrl+Space byte for
       byte as the reference window (today's encoder), none a CSI ... u
  E19  a server update keeps a pane's pushed flags and that it was made with extended keys

Planted faults (BOLTTY_CONTROL_FAULT) and the checks each must fail are in FAULTS below.

Prints "PASS En name" or "FAIL En name: why" per check, then "gate-extended-keys: PASS" or "... FAIL ..." (exit 1).
"""

from __future__ import annotations

import argparse
import os
import sys
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "sessions"))
sys.path.insert(0, str(HERE.parent / "window-chrome"))
sys.path.insert(0, str(HERE.parent))
from gate_handover import Server, raw_call
from gate_sessions_p1 import Sessions, config_said, front
from gate_sessions_p2a import write_config
from gate_sessions_p2b import Attached
from pane_gate_kit import Expect, need, take_lock, until, wait

GATE = "gate-extended-keys"
DRIVER = r"""
import os, select, sys, tty
log, command = sys.argv[1], sys.argv[2]
tty.setraw(0)
open(log + ".ready", "w").close()
while True:
    readable, _, _ = select.select([0], [], [], 0.05)
    if readable:
        data = os.read(0, 4096)
        if not data:
            break
        with open(log, "a") as f:
            f.write(data.hex())
    if os.path.exists(command):
        data = open(command, "rb").read()
        os.unlink(command)
        os.write(1, data)
"""


def csi(text: str) -> str:
    """The hex of CSI followed by `text`."""
    return "1b5b" + text.encode().hex()


class Driver:
    """The pane program: asks what the gate hands it, logs what it reads."""

    def __init__(self, home: Path, name: str) -> None:
        self.log = home / f"{name}.log"
        self.command = home / f"{name}.cmd"
        self.script = home / "driver.py"
        self.script.write_text(DRIVER, encoding="utf-8")
        self.log.write_text("", encoding="utf-8")

    def line(self) -> str:
        return f"python3 {self.script} {self.log} {self.command}\r"

    def ready(self) -> None:
        until(lambda: Path(str(self.log) + ".ready").exists(), "the driver starts", 10)
        time.sleep(0.3)

    def ask(self, text: str, settle: float = 0.4) -> None:
        staged = self.command.with_suffix(".tmp")
        staged.write_bytes(text.encode().decode("unicode_escape").encode("latin-1"))
        os.replace(staged, self.command)
        until(lambda: not self.command.exists(), "the driver wrote the request", 5)
        time.sleep(settle)

    def take(self) -> str:
        """What the driver read since the last take."""
        text = self.log.read_text(encoding="utf-8")
        self.log.write_text("", encoding="utf-8")
        return text


class Suite(Sessions):
    def __init__(self, app: Path, server: Path, cli: Path, reference: Path | None, fault: str | None, keep: bool):
        super().__init__(app, server, fault, keep, "ek")
        self.cli_path = cli
        self.server_path = server
        self.reference = Sessions(reference, None, None, keep, "ekr") if reference else None


def driven(win: Any, name: str, pane: str | None = None) -> Driver:
    """A driver in `pane` (default the window's first), the window's keys going to it."""
    driver = Driver(win.home, name)
    win.input_to(pane or win.pane_of(0), driver.line())
    driver.ready()
    front(win)
    return driver


def keys(win: Any, driver: Driver, names: list[str]) -> list[str]:
    """The bytes the driver read for each key, as hex, one key at a time."""
    driver.take()
    out = []
    for name in names:
        win.key(name)
        time.sleep(0.35)
        out.append(driver.take())
    return out


E2_KEYS = ["shift+Return", "ctrl+Return", "alt+Return", "Escape", "ctrl+i", "Tab", "ctrl+m", "Return", "a"]


# ---------------------------------------------------------------- checks


def e1(suite: Suite, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical"}) as win:
        d = driven(win, "e1")
        d.take()
        d.ask("\\x1b[?u")
        expect.equal("on: CSI ? u", d.take(), csi("?0u"))
        d.ask("\\x1b[>1u\\x1b[?u")
        expect.equal("on: after a push", d.take(), csi("?1u"))
    with suite.window({"tab_style": "vertical", "extended_keys": False}) as win:
        d = driven(win, "e1off")
        d.take()
        d.ask("\\x1b[?u", settle=1.0)
        expect.equal("off: no answer", d.take(), "")


def e2(suite: Suite, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical"}) as win:
        d = driven(win, "e2")
        d.ask("\\x1b[>1u")
        want = [csi("13;2u"), csi("13;5u"), csi("13;3u"), csi("27u"), csi("105;5u"), "09", csi("109;5u"), "0d", "61"]
        expect.equal("flag 1", keys(win, d, E2_KEYS), want)


def e3(suite: Suite, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical"}) as win:
        d = driven(win, "e3")
        d.ask("\\x1b[>9u")
        want = [
            csi("13;2u"),
            csi("13;5u"),
            csi("13;3u"),
            csi("27u"),
            csi("105;5u"),
            csi("9u"),
            csi("109;5u"),
            csi("13u"),
            csi("97u"),
        ]
        expect.equal("flags 9", keys(win, d, E2_KEYS), want)
        d.take()
        d.ask("\\x1b[?u")
        expect.equal("CSI ? u", d.take(), csi("?9u"))


def e4(suite: Suite, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical"}) as win:
        d = driven(win, "e4")
        d.ask("\\x1b[>4;2m")
        d.take()
        d.ask("\\x1b[?4m")
        expect.equal("CSI ? 4 m", d.take(), csi(">4;2m"))
        got = keys(win, d, ["shift+Return", "ctrl+Return", "ctrl+i"])
        expect.equal("level 2", got, [csi("27;2;13~"), csi("27;5;13~"), csi("27;5;105~")])
        d.ask("\\x1b[>4;0m")
        expect.equal("after the reset", keys(win, d, ["shift+Return"]), ["0d"])


def e5(suite: Suite, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical"}) as win:
        d = driven(win, "e5")
        d.ask("\\x1b[>31u")
        d.take()
        d.ask("\\x1b[?u")
        expect.equal("the kept flags", d.take(), csi("?9u"))


def e6(suite: Suite, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical"}) as win:
        d = driven(win, "e6")
        # The bytes the contract fixes for a program that asks nothing; every other key is E18's, against today's build.
        got = keys(win, d, ["shift+Return", "Escape", "ctrl+i"])
        expect.equal("nothing asked", got, ["0d", "1b", "09"])


def e7(suite: Suite, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical"}) as win:
        d = driven(win, "e7")
        d.ask("\\x1b[>1u")
        write_config(Path(win.config_path), {"extended_keys": False})
        time.sleep(1.5)
        front(win)
        expect.equal("the open pane", keys(win, d, ["shift+Return"]), [csi("13;2u")])
        # The open pane keeps what it was made with: it still answers, with its pushed flag.
        d.take()
        d.ask("\\x1b[?u")
        expect.equal("the open pane: CSI ? u", d.take(), csi("?1u"))
        _, pane = win.open_tab()
        n = driven(win, "e7new", pane)
        n.take()
        n.ask("\\x1b[?u", settle=1.0)
        expect.equal("the new pane: CSI ? u", n.take(), "")
        expect.equal("the new pane: Shift+Enter", keys(win, n, ["shift+Return"]), ["0d"])


def e8(suite: Suite, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical"}) as win:
        d = driven(win, "e8")
        d.ask("\\x1b[?1049h\\x1b[>1u\\x1b[?1049l")
        d.take()
        d.ask("\\x1b[?u")
        expect.equal("after leaving the alternate screen", d.take(), csi("?0u"))


def e9(suite: Suite, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical"}) as win:
        d = driven(win, "e9")
        d.ask("\\x1b[>1u\\x1b[<u")
        expect.equal("after a pop", keys(win, d, ["shift+Return", "Escape"]), ["0d", "1b"])
        d.ask("\\x1b[?u")
        expect.equal("CSI ? u", d.take(), csi("?0u"))


def e10(suite: Suite, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical"}) as win:
        d = driven(win, "e10")
        d.ask("\\x1b[>4;1m")
        got = keys(
            win, d, ["shift+Return", "ctrl+Return", "ctrl+Tab", "shift+BackSpace", "ctrl+a", "alt+a", "shift+Tab"]
        )
        # Ctrl+Tab is the window's Next tab whatever a program asks: nothing of it reaches the program.
        want = [csi("27;2;13~"), csi("27;5;13~"), "", csi("27;2;127~"), "01", "1b61", csi("Z")]
        expect.equal("level 1", got, want)


def e11(suite: Suite, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical"}) as win:
        d = driven(win, "e11")
        d.ask("\\x1b[>4;2m\\x1b[>1u")
        expect.equal("both asked", keys(win, d, ["shift+Return", "ctrl+i"]), [csi("13;2u"), csi("105;5u")])


def e12(suite: Suite, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical"}) as win:
        d = driven(win, "e12")
        answers = []
        for request in ("\\x1b[=1;1u", "\\x1b[=8;2u", "\\x1b[=1;3u", "\\x1b[<u\\x1b[>1u\\x1b[>1u\\x1b[<2u"):
            d.ask(request)
            d.take()
            d.ask("\\x1b[?u")
            answers.append(d.take())
        expect.equal("the answers", answers, [csi("?1u"), csi("?9u"), csi("?8u"), csi("?0u")])


def e13(suite: Suite, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical"}) as win:
        pane = win.pane_of(0)
        d = driven(win, "e13")

        def keyboard() -> Any:
            return win.owner.call(3, "snapshot", tab_id=pane)["snapshot"].get("keyboard")

        expect.equal("nothing asked", keyboard(), None)
        d.ask("\\x1b[>1u")
        expect.equal("after a push", keyboard(), {"kitty": 1, "modify_other_keys": 0})
        d.ask("\\x1b[<u\\x1b[>4;2m")
        expect.equal("after a pop and level 2", keyboard(), {"kitty": 0, "modify_other_keys": 2})


def e14(suite: Suite, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical"}) as win:
        d = driven(win, "e14")
        d.ask("\\x1b[?2004h\\x1b[>9u")
        win.set_clipboard("p q")
        d.take()
        front(win)
        win.key("ctrl+shift+v")
        time.sleep(0.8)
        expect.equal("a paste", d.take(), csi("200~") + b"p q".hex() + csi("201~"))


def e15(suite: Suite, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical"}) as win:
        driver = Driver(win.home, "e15")
        reply = raw_call(
            win.owner,
            3,
            "session_new",
            name="ek",
            argv=["python3", str(driver.script), str(driver.log), str(driver.command)],
            cwd=str(win.home),
        )
        need(reply.get("ok") is True, f"session_new: {reply.get('error')}")
        driver.ready()
        driver.ask("\\x1b[>1u")
        env = {
            "TERM": "xterm-256color",
            "HOME": str(win.home),
            "PATH": "/usr/bin:/bin",
            "LANG": "C.UTF-8",
            "XDG_CONFIG_HOME": str(win.work / "client-config"),
        }
        a = Attached(suite.cli_path, ["--socket", str(win.work / "window.sock"), "attach", "ek"], env)
        try:
            need(wait(lambda: a.text(), 10), "the text client drew nothing")
            time.sleep(0.5)
            driver.take()
            a.write("\x1b[13;2u")
            a.write("\r")
            time.sleep(0.5)
            expect.equal("passed through", driver.take(), csi("13;2u") + "0d")
        finally:
            a.close()


def e16(suite: Suite, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical", "extended_keys": "yes"}, prompt=False) as win:
        text = "extended_keys must be a boolean"
        wait(lambda: text in config_said(win), 5)
        expect.that(text in config_said(win), f"shown {config_said(win)[-200:]!r}")


def e17(suite: Suite, expect: Expect) -> None:
    with suite.window({"tab_style": "vertical"}) as win:
        win.open_settings("Terminal")
        row = need(win.settings_row("extended_keys"), "no extended_keys row")
        index = row[0].get("index")
        expect.equal("title", (win.landmark_lines("settings-row-title").get(index) or {}).get("text"), "Extended keys")
        expect.equal(
            "help text",
            (win.landmark_lines("settings-row-description").get(index) or {}).get("text"),
            "Programs that ask can tell Shift+Enter, Ctrl+Enter and Esc apart. New terminals take a change.",
        )
        switch = need(next((c for c in row[1] if c.get("checked") is not None), None), "no switch")
        win.click_control(switch)
        expect.that(wait(lambda: win.config_values().get("extended_keys") is False, 3), "off not written")
        reset = next(
            (c for c in need(win.settings_row("extended_keys"), "no row")[1] if c.get("label") == "Reset to default"),
            None,
        )
        if expect.that(reset is not None, "no Reset to default"):
            win.click_control(reset)
            expect.that(wait(lambda: "extended_keys" not in win.config_values(), 3), "Reset left the key")


E18_KEYS = (
    [f"ctrl+{c}" for c in "abcdefghijklmnopqrstuvwxyz"]
    + [f"alt+{c}" for c in "abcdefghijklmnopqrstuvwxyz"]
    + [f"{m}+{k}" for m in ("shift", "ctrl", "alt") for k in ("Up", "Down", "Left", "Right")]
    + [f"F{n}" for n in range(1, 13)]
    + ["shift+Tab", "ctrl+space"]
)


def e18(suite: Suite, expect: Expect) -> None:
    reference = need(suite.reference, "E18 needs --reference-app (a window from v2.1.0-dev.24)")
    results = {}
    for label, source in (("under test", suite), ("reference", reference)):
        with source.window({"tab_style": "vertical"}) as win:
            d = driven(win, "e18")
            results[label] = keys(win, d, E18_KEYS)
    differ = [
        (name, results["under test"][i], results["reference"][i])
        for i, name in enumerate(E18_KEYS)
        if results["under test"][i] != results["reference"][i]
    ]
    # The comparison means something only when the keys reached the program: nearly every key gives bytes (a few,
    # such as a window's own shortcut, may give none in both).
    silent = [name for name, got in zip(E18_KEYS, results["reference"], strict=True) if not got]
    expect.that(len(silent) <= len(E18_KEYS) // 10, f"the reference read nothing for {len(silent)} keys: {silent[:8]}")
    expect.equal("keys whose bytes differ from the reference", differ[:6], [])
    kitty = [
        name
        for name, got in zip(E18_KEYS, results["under test"], strict=True)
        if got.startswith("1b5b") and got.endswith("75")
    ]
    expect.equal("keys sent as CSI ... u", kitty, [])


def e19(suite: Suite, expect: Expect) -> None:
    folder = suite.folder()
    h = Server(suite.server_path, folder, suite.fault, None)
    try:
        driver = Driver(h.home, "e19")
        reply = raw_call(
            h.owner,
            3,
            "session_new",
            name="ek",
            argv=["python3", str(driver.script), str(driver.log), str(driver.command)],
            cwd=str(h.home),
        )
        need(reply.get("ok") is True, f"session_new: {reply.get('error')}")
        tab = str(reply["result"]["tab_id"])
        driver.ready()
        driver.ask("\\x1b[>1u")
        h.fresh_build()
        need(h.update().get("ok") is True, "the update failed")
        time.sleep(1)
        expect.equal(
            "keyboard after the update",
            h.owner.call(3, "snapshot", tab_id=tab)["snapshot"].get("keyboard"),
            {"kitty": 1, "modify_other_keys": 0},
        )
        driver.take()
        driver.ask("\\x1b[?u")
        expect.equal("CSI ? u after the update", driver.take(), csi("?1u"))
    finally:
        h.close()


CHECKS: dict[str, tuple[str, Callable[[Suite, Expect], None]]] = {
    "E1": ("ask", e1),
    "E2": ("flag-1-keys", e2),
    "E3": ("flag-8-keys", e3),
    "E4": ("modify-other-keys-2", e4),
    "E5": ("kept-flags", e5),
    "E6": ("unasked", e6),
    "E7": ("new-terminals-only", e7),
    "E8": ("alternate-stack", e8),
    "E9": ("pop", e9),
    "E10": ("modify-other-keys-1", e10),
    "E11": ("kitty-wins", e11),
    "E12": ("set-forms", e12),
    "E13": ("snapshot-field", e13),
    "E14": ("paste-is-text", e14),
    "E15": ("attached-passes-through", e15),
    "E16": ("config-error", e16),
    "E17": ("settings-row", e17),
    "E18": ("unasked-as-before", e18),
    "E19": ("survives-update", e19),
}
# Each planted fault (BOLTTY_CONTROL_FAULT) and the checks it must fail; every other check passes under it.
FAULTS: dict[str, list[str]] = {
    "extended-keys-ignored": ["E1", "E2", "E3", "E4", "E5", "E8", "E9", "E10", "E11", "E12", "E13"],
    "extended-keys-unasked": ["E6", "E18"],
    "extended-keys-live": ["E7"],
    "extended-flags-claimed": ["E5"],
    "session-setting-ignored": ["E1", "E7"],
    "extended-keys-handover-drop": ["E19"],
}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--app", required=True, help="the window program")
    parser.add_argument("--server", required=True, help="the boltty-server program")
    parser.add_argument("--cli", required=True, help="the boltty-cli program")
    parser.add_argument("--reference-app", help="a window built from v2.1.0-dev.24 (E18)")
    parser.add_argument("--fault", choices=FAULTS)
    parser.add_argument("--only", help="comma-separated check numbers")
    parser.add_argument("--keep", action="store_true")
    arguments = parser.parse_args()
    wanted = (
        arguments.only.split(",") if arguments.only else [n for n in CHECKS if n != "E18" or arguments.reference_app]
    )
    if unknown := [number for number in wanted if number not in CHECKS]:
        parser.error(f"unknown checks: {unknown}")
    take_lock(Path(__file__).resolve(), sys.argv[1:])
    paths = {name: Path(getattr(arguments, name)).resolve() for name in ("app", "server", "cli")}
    for name, path in paths.items():
        if not path.is_file():
            print(f"{GATE}: FAIL no {name} binary at {path}")
            return 1
    if arguments.fault:
        os.environ["BOLTTY_CONTROL_FAULT"] = arguments.fault
    reference = Path(arguments.reference_app).resolve() if arguments.reference_app else None
    suite = Suite(paths["app"], paths["server"], paths["cli"], reference, arguments.fault, arguments.keep)
    for number in wanted:
        name, check = CHECKS[number]
        suite.run(number, name, check)
    return suite.finish(GATE)


if __name__ == "__main__":
    sys.exit(main())
