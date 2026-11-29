#!/usr/bin/env python3
"""Gate M1: the control record never holds a secret. The window's control record (controls.jsonl, RECORD.md) is read
by the gates and by anyone debugging a window; whatever it writes is masked as an agent connection reads text, so a
secret an agent or a program shows never lands in it.

Usage: gate_record_masked.py [--app PATH] [--fault NAME] [--keep]

One boltty-gpui window (built with control-faults) in the window chrome harness (chrome_harness.RealWindow: scratch
HOME and XDG folders, two tabs). The fixture secret is the masker's GitHub token pattern, "ghp_" and 36 A's, made at
run time so no file and no typed command holds it.
  - Tab 1: the fake ACP agent (fake_acp_agent.py) on a scenario written at run time whose one turn says
    "Using <secret>", runs a tool titled "check <secret>" whose output is "token <secret>", and asks a permission
    titled "deploy with <secret>" (left waiting, so its Blocks card shows). The tool row is opened (a click on it) so
    its output is drawn.
  - Tab 2: the shell prints the secret: `printf 'ghp_%s\\n' "$(printf 'A%.0s' $(seq 36))"`, so only the output holds
    it, as a finished command block.
Each tab is shown in turn for 2 s, with the pointer over the agent's rows and the block, so hover-only parts draw.

Expected, fixed before the run: no line of the record holds the secret, in any field (controls, their labels,
landmarks and every one of their fields, activations). On failure the gate names each record line that does: its
record kind, screen or landmark name and index, and the field path where the secret is.

Planted fault: record-unmasked (the leak this gate found, put back after its fix) must fail M1.

Prints "PASS M1 record-masked" or "FAIL M1 record-masked: why", then PASS (exit 0) or FAIL (exit 1).
"""

import base64
import json
import os
import shutil
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(REPO / "scripts/window-chrome"))
import chrome_harness

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(arg("--app", os.environ.get("BOLTTY_GPUI_BIN", REPO / "target/release/boltty-gpui"))).resolve()
FAULT = arg("--fault")
KEEP = "--keep" in ARGS
FAULTS = {"record-unmasked": "M1"}
PYTHON = "/usr/bin/python3"
FAKE = HERE / "fake_acp_agent.py"
SECRET = "ghp_" + "A" * 36
CONFIG = {
    "restore_layout": False,
    "new_window_panes": 1,
    "startup_animation": False,
    "history": False,
    "animations": False,
    "cursor_blink": "off",
    "theme": "dark",
}


def wait(test, seconds, step=0.1):
    deadline = time.monotonic() + seconds
    while True:
        value = test()
        if value or time.monotonic() >= deadline:
            return value
        time.sleep(step)


def where(value, path=""):
    """The field paths inside `value` whose text holds the secret."""
    if isinstance(value, str):
        return [path or "."] if SECRET in value else []
    if isinstance(value, dict):
        return [p for key, item in value.items() for p in where(item, f"{path}.{key}" if path else key)]
    if isinstance(value, list):
        return [p for i, item in enumerate(value) for p in where(item, f"{path}[{i}]")]
    return []


def leaks(record_path):
    """{"<record> <name> <index>": sorted field paths} for every record line that holds the secret."""
    found = {}
    for raw in record_path.read_text(encoding="utf-8", errors="replace").splitlines():
        if SECRET not in raw:
            continue
        try:
            line = json.loads(raw)
        except ValueError:
            found.setdefault("unparsed line", set()).add(raw[:80])
            continue
        kind = line.get("record", "?")
        name = line.get("name") or line.get("screen") or ""
        paths = where(line)
        if kind == "screen":
            # Name the controls themselves: "controls[12].label" says little without the control's kind and group.
            for control in line.get("controls", []):
                inner = where(control)
                if inner:
                    key = f"control {control.get('kind')} group={control.get('group')!r} on {name}"
                    found.setdefault(key, set()).update(inner)
            paths = [p for p in paths if not p.startswith("controls[")]
        if paths:
            found.setdefault(f"{kind} {name} {line.get('index', '')}".strip(), set()).update(paths)
    return {key: sorted(value) for key, value in found.items()}


def main():
    if FAULT is not None and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    if not APP.is_file():
        print(f"FAIL: no boltty-gpui at {APP}")
        return 1
    root = Path(tempfile.mkdtemp(prefix="boltty-masked-"))
    wrong = []
    win = None
    try:
        win = chrome_harness.RealWindow(1, root, APP, CONFIG, FAULT, KEEP)
        chrome_harness.until(lambda: win.screen("main-window"), "the window draws", 20)
        tabs = win.owner.call(1, "list_tabs")["tabs"]
        agent_tab, shell_tab = tabs[0]["tab_id"], tabs[1]["tab_id"]
        scenario = root / "secret.json"
        options = [
            {"optionId": "allow_once", "name": "Allow once", "kind": "allow_once"},
            {"optionId": "reject_once", "name": "Deny", "kind": "reject_once"},
        ]
        turn = [
            {"say": f"Using {SECRET}"},
            {"tool": {"id": "t1", "kind": "execute", "title": f"check {SECRET}", "status": "in_progress"}},
            {"tool_update": {"id": "t1", "status": "completed", "output": f"token {SECRET}\n"}},
            {"tool": {"id": "d1", "kind": "execute", "title": f"deploy with {SECRET}", "status": "pending"}},
            {"ask": {"tool": "d1", "title": f"deploy with {SECRET}", "kind": "execute", "options": options}},
        ]
        scenario.write_text(json.dumps({"about": "gate_record_masked", "turns": [turn]}), encoding="utf-8")
        log = win.work / "fake.log"
        win.owner.call(3, "agent_tool_set", tab_id=agent_tab, name="claude")
        win.owner.call(4, "agent_start", tab_id=agent_tab,
                       argv=[PYTHON, str(FAKE), "--scenario", str(scenario), "--log", str(log)],
                       cwd=str(win.work / "home/HIH"))
        win.owner.call(4, "agent_prompt", tab_id=agent_tab, text="Go")
        # The shell's command never holds the secret; only its output does.
        command = "printf 'ghp_%s\\n' \"$(printf 'A%.0s' $(seq 36))\"\n"
        win.owner.call(3, "input", tab_id=shell_tab, data=base64.b64encode(command.encode()).decode())
        time.sleep(2)
        # Show each tab, the agent's first: open its tool row and pass the pointer over its rows and cards.
        for _ in range(2):
            win.key("ctrl+Tab")
            time.sleep(1.5)
            screen = win.screen("main-window") or {}
            for control in screen.get("controls", []):
                if control.get("group") == "agent-turn" and control.get("kind") == "agent-row":
                    x, y, w, h = control["box"]
                    win.move(x + w / 2, y + h / 2)
                    win.x("click", "1")
                    time.sleep(0.4)
            for x in range(100, win.pw, 300):
                for y in range(120, win.ph, 120):
                    win.move(x, y)
                    time.sleep(0.03)
            time.sleep(0.5)
        found = leaks(win.record_path)
        if found:
            wrong.append("the record holds the secret in " + "; ".join(f"{k}: {', '.join(v)}" for k, v in found.items()))
    except (chrome_harness.Fail, KeyError, IndexError, TypeError, ValueError, OSError) as error:
        wrong.append(f"{type(error).__name__}: {error}")
    finally:
        if win is not None:
            win.close()
        if not KEEP:
            shutil.rmtree(root, ignore_errors=True)
    print("PASS M1 record-masked" if not wrong else f"FAIL M1 record-masked: {'; '.join(wrong)}", flush=True)
    print("PASS" if not wrong else "FAIL")
    return 0 if not wrong else 1


if __name__ == "__main__":
    sys.exit(main())
