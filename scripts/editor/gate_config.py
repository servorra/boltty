#!/usr/bin/env python3
"""Gates C1 and C2: the editor's config keys and Settings > Editor's language server rows (editor-plan.md sections 8,
12 and 13.1, step C).

Usage: gate_config.py [--app PATH] [--only C1|C2] [--fault NAME] [--keep]

  C1  crates/boltty-state/tests/editor_config_gate.rs (its module comment holds the contract and the expected values:
      defaults, every key changed in JSON, the same in the XML form written and loaded again, and the exact errors),
      each test in a process of its own, `cargo test --release -j 4` into the repository's target/ under the build
      lock. C1 passes when all four tests pass.
  C2  a real window: boltty (--app, else $BOLTTY_BIN, else target/release/boltty, built with
      control-faults) in the side tabs harness at scale 1, PATH ~/bin:/usr/bin:/bin, with ~/bin/rust-analyzer a
      stand-in (a shell script that writes a marker file if anything runs it) and no pyright-langserver anywhere on
      that PATH. Settings opens with Ctrl+, and its Editor page with a click on the section list's "Editor".

Record contract (to go into scripts/window-chrome/RECORD.md): Settings > Editor's "Language servers" group writes one
landmark "settings-lsp-row" per language, index in the rows' order (by language name), with fields "language" (as
shown: "Rust", "Python", ...), "command" (the argv joined by spaces), "found" (the full path PATH gave, or null) and
"state" ("found, starts with the first <Language> file", "running, N files open", or "not found"). The row's button
is a "button" control in group "row:language_servers.<lang>": "Edit" when the command is found, "Set command" when not.
The page looks the commands up on PATH each time it opens; it never starts a server.

Expected results, fixed before the run (seconds are the longest wait):
  C2 rows    Settings > Editor (the page scrolled until both rows show): the Rust row's found is the stand-in (a path
             under the window's HOME ending in "/bin/rust-analyzer"), state "found, starts with the first Rust file", and an "Edit" button in group
             row:language_servers.rust; the Python row has found null, state "not found" and a "Set command" button.
             Then Settings closed (Escape), ~/bin/rust-analyzer removed, Settings > Editor opened again: within 3 s
             the Rust row has found null and state "not found" and a "Set command" button. The stand-in's marker does
             not exist at the end: nothing ran it.

Prints one "PASS Cn name" or "FAIL Cn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted faults
(BOLTTY_CONTROL_FAULT for the window; for C1 boltty-state reads it when built with its feature `faults`), each must
fail exactly its check:
  command-string-split  a string `command` is accepted and split on spaces       -> C1
  settings-row-lies     a row says found for a command that is not on PATH       -> C2
"""

import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(REPO / "scripts/side-tabs"))
sys.path.insert(0, str(REPO / "scripts/window-chrome"))

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(arg("--app", os.environ.get("BOLTTY_BIN", REPO / "target/release/boltty"))).resolve()
FAULT = arg("--fault")
ONLY = arg("--only")
KEEP = "--keep" in ARGS
TARGET = Path(os.environ.get("CARGO_TARGET_DIR") or REPO / "target")
TMP = os.environ.get("BOLTTY_GATE_TMP") or os.environ.get("TMPDIR") or "/tmp"
LOCK = os.environ.get("BOLTTY_BUILD_LOCK") or f"{TMP}/boltty-build.lock"
TESTS = ["c1a_defaults", "c1b_json", "c1c_xml_round_trip", "c1d_errors"]
NAMES = {"C1": "config-keys", "C2": "server-rows"}
FAULTS = {"command-string-split": "C1", "settings-row-lies": "C2"}
results = {}


def check(number, passed, why=""):
    if number in results:
        return
    results[number] = bool(passed)
    print(f"PASS {number} {NAMES[number]}" if passed else f"FAIL {number} {NAMES[number]}: {why}", flush=True)


def wait(test, seconds, step=0.15):
    deadline = time.monotonic() + seconds
    while True:
        value = test()
        if value or time.monotonic() >= deadline:
            return value
        time.sleep(step)


def first_error(output):
    for line in output.splitlines():
        if line.startswith("error"):
            return line.strip()
    return output.strip().splitlines()[-1] if output.strip() else "no output"


def c1():
    env = {**os.environ, "CARGO_TARGET_DIR": str(TARGET)}
    env.pop("BOLTTY_CONTROL_FAULT", None)
    features = []
    if FAULT == "command-string-split":
        features = ["--features", "faults"]
        env["BOLTTY_CONTROL_FAULT"] = FAULT
    base = ["cargo", "test", "--release", "-p", "boltty-state", "--test", "editor_config_gate", *features, "-j", "4"]
    built = subprocess.run(["flock", LOCK, *base, "--no-run"], cwd=REPO, env=env, capture_output=True, text=True)
    if built.returncode:
        check("C1", False, f"the tests do not build: {first_error(built.stderr)}")
        return
    wrong = []
    for test in TESTS:
        ran = subprocess.run([*base, "-q", "--", "--exact", test, "--nocapture"], cwd=REPO, env=env,
                             capture_output=True, text=True)
        output = ran.stdout + ran.stderr
        if ran.returncode != 0 or "test result: ok. 1 passed" not in output:
            panic = re.search(r"panicked at [^\n]*\n(.*)", output)
            wrong.append(f"{test}: " + (panic.group(1).strip() if panic else first_error(output))[:300])
    check("C1", not wrong, "; ".join(wrong))


def c2():
    from side_window import SideWindow  # noqa: E402  (the window part only)
    from chrome_harness import Fail, until  # noqa: E402

    work = Path(tempfile.mkdtemp(prefix="boltty-editor-config-"))
    win = None
    try:
        # The window's HOME is under the scale folder the harness makes (chrome_harness RealWindow: work/scale-1),
        # and PATH must name it before the window starts.
        home_bin_note = work / "scale-1/home/bin"
        win = SideWindow(work, APP, {}, fault=FAULT,
                         extra_env={"SHELL": "/bin/bash", "PATH": f"{home_bin_note}:/usr/bin:/bin"}, keep=KEEP)
        until(lambda: win.screen("main-window"), "the window draws", 20)
        home = win.work / "home"
        marker = work / "stand-in-ran"
        stand_in = home / "bin/rust-analyzer"
        stand_in.parent.mkdir(parents=True, exist_ok=True)
        stand_in.write_text(f"#!/bin/sh\ntouch '{marker}'\n")
        stand_in.chmod(0o755)

        def rows():
            return {line.get("language"): line for line in win.landmark_lines("settings-lsp-row").values()
                    if line.get("box") not in (None, [0, 0, 0, 0])}

        def button(language, label):
            group = f"row:language_servers.{language}"
            screen = win.screen("settings") or {}
            controls = screen.get("controls", []) + win.controls()
            return next((c for c in controls if c.get("group") == group and c.get("label") == label), None)

        def open_editor_page():
            win.x("windowfocus", "--sync", win.wid)
            win.key("ctrl+comma")
            page = wait(lambda: next((c for c in (win.screen("settings") or {}).get("controls", [])
                                      if c.get("label") == "Editor" and c.get("group") == "settings-pages"), None), 5)
            if page is None:
                raise Fail("Settings has no Editor page in its section list")
            win.click_box(page["box"])
            time.sleep(0.6)
            for _ in range(25):
                if {"Rust", "Python"} <= set(rows()):
                    return
                body = (win.landmark_lines("settings-body").get(0) or {}).get("box")
                if body:
                    win.wheel(body[0] + body[2] // 2, body[1] + body[3] // 2, 2, down=True)
                time.sleep(0.3)

        wrong = []
        open_editor_page()
        shown = rows()
        rust, python = shown.get("Rust") or {}, shown.get("Python") or {}
        found = rust.get("found") or ""
        if not (found.endswith("/bin/rust-analyzer") and found.startswith(str(home))):
            wrong.append(f"Rust found {rust.get('found')!r}, want the stand-in under HOME")
        if rust.get("state") != "found, starts with the first Rust file":
            wrong.append(f"Rust state {rust.get('state')!r}")
        if not button("rust", "Edit"):
            wrong.append("no Edit button for Rust")
        if python.get("found") is not None or python.get("state") != "not found" or not button("python", "Set command"):
            wrong.append(f"Python row {python}, Set command {bool(button('python', 'Set command'))}; want not found")
        win.key("Escape")
        time.sleep(0.6)
        stand_in.unlink()
        open_editor_page()

        def rust_gone():
            row = rows().get("Rust") or {}
            return row.get("found") is None and row.get("state") == "not found" and button("rust", "Set command")

        if not wait(rust_gone, 3):
            wrong.append(f"after removing the stand-in: Rust row {rows().get('Rust')}, want not found and Set command")
        if marker.exists():
            wrong.append("something ran the stand-in rust-analyzer")
        check("C2", not wrong, "; ".join(wrong))
    except Exception as error:  # a crash fails the check, never passes it
        check("C2", False, f"stopped: {type(error).__name__}: {error}")
    finally:
        if win is not None:
            win.close()
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)


def main():
    if unknown := [ONLY] if ONLY and ONLY not in NAMES else []:
        print(f"no such check: {', '.join(unknown)}; the checks are {', '.join(NAMES)}", file=sys.stderr)
        return 2
    if FAULT and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    chosen = [ONLY] if ONLY else list(NAMES)
    if "C1" in chosen:
        c1()
    if "C2" in chosen:
        c2()
    passed = all(results.get(n) for n in chosen)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
