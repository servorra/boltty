#!/usr/bin/python3
"""Gate for step P, the help panel and Ask about this: its size and place, one thread per pane, command cards that
never run, what was sent, Ask about this on every block, control bytes in answers, the controls gate, Post-AI, and
fenced blocks drawn only as cards. Checks P1 to P9 and P6b of ai-help-plan.md section 9, and P10, on a real window
(gate_ai_help.AiWindow) against the fake model server.

Usage: gate_ai_panel.py [--app PATH] [--fault NAME] [--only P1|...|P10|P6b] [--keep]

Record contract (screen main-window; RECORD.md's names where they exist):
  - landmark help-panel: the panel's column while it is open, [0,0,0,0] when closed. Ctrl+Shift+H and the title
    bar's icon-button labelled "Help panel" toggle it.
  - landmark help-row (index in thread order): fields role ("user" | "assistant"), text (the message as shown: an
    answer's control bytes drawn as pictures, U+241B for ESC and U+2407 for BEL; an answer's fenced blocks, fence lines
    and the commands inside them, are left out, since they are drawn only as cards, and the prose on either side of a
    block stays), parts (on an answer: what the row draws, top to bottom, one entry per piece: {"kind": "prose",
    "text": <that prose as shown>} or {"kind": "card", "index": <its help-card index>}; a card drawn where its block
    stood sits between the prose before and after the block), model (an answer's model name), and,
    on a user row, sent (what went with it: "Last N lines of this pane", or "Output of <command>" for an attached
    block) and hidden ("N secret(s) hidden from the model", "" when none).
  - landmark help-composer: the composer's box and field focused (true while it has the keyboard).
  - landmark help-card (index in thread order): field command (the card's command); its buttons are controls in
    group help-card:<index>, labelled "Put in input" and "Copy". No control in a group starting "help-" is labelled
    with "Run" in it.
  - Ask about this: an icon-button labelled "Ask about this" in group block-actions while a block's actions show
    (the pointer on the block, or Ctrl+Shift+F6 for the last block), and a menu-item "Ask about this" in the pane's
    right-click menu (screen context-menu, RECORD.md's name) on a block. It opens the panel with that block attached and the composer
    focused; Enter with nothing typed sends "Why did this fail?" for a block whose exit is not 0 and "What does this
    output mean?" for one that exited 0.
  - landmark command-input as in step A (mode, text).

Expected results, fixed before the run (P the fake's port):
  P1 sizes        At scale 1 the open panel is 360 wide (+-1) and at GPUI_X11_SCALE_FACTOR 1.5, 540 device px (+-1). In a
                  1400 x 800 window with top tabs and the tools panel on (Auto puts it on the left with top tabs), the
                  panel starts where the panes end and ends at the window's right edge, and the tools panel's Files
                  segment is left of the panes. At 1100 x 800 the tools panel gives way (no Files segment), the panel
                  stays 360, and the pane keeps at least 60 columns (`stty size` in it). Between the pane column and
                  the tools panel: side tabs, the tools panel on, 1700 x 900 on a 1920 x 1080 screen, each edge +-1:
                  side tabs within 0-236, the pane column 237-1101 with at least 60 columns, the panel 1103-1462,
                  the tools panel's Files segment within 1464-1699. Fault help-panel-260.
  P2 follows the  Two tabs, each asking its own question in the panel ("p2-first" in tab 1, "p2-second" in tab 2):
     pane         with tab 1 focused, the help-row texts hold p2-first and not p2-second; with tab 2, the reverse.
                  Ctrl+Shift+H closes the open panel and opens it again; so does the title bar's Help panel button.
                  Fault panel-window-wide.
  P3 cards        `explain`: 2 help-card landmarks with commands "sudo pacman -S --needed openssl" and
                  "cargo build -j 8", each with exactly the buttons Put in input and Copy; no help- control's label
                  holds "Run". Fault help-run-button.
  P4 Put in input The second card's Put in input: within 2 s command-input has mode shell and text "cargo build -j 8";
                  3 s later the pane has no new command block. Fault put-in-input-runs.
  P5 what was     The pane prints $FIXTURE_API_KEY, then a question in the panel: its user help-row has sent "Last 50
     sent         lines of this pane" and hidden "1 secret hidden from the model". Fault sent-line-missing.
  P6 Ask about    The command `(exit 101)` ends with exit 101; its block's Ask about this (Ctrl+Shift+F6, then the
     this         button): the panel opens with help-composer focused; Enter with nothing typed: the fake's request body
                  holds "Why did this fail?" and "(exit 101)", and the message's help-row sent line is "Output of
                  (exit 101)" (the block attached, not only in recent output). Fault ask-about-unattached.
  P6b on success  `echo ok` ends with exit 0: its block-actions hold "Ask about this" (enabled), and the context-menu of a
                  right-click on its output line has a menu-item "Ask about this"; the button opens the panel, and
                  Enter with nothing typed sends a body holding "What does this output mean?" and "echo ok" and
                  neither "Why did this fail?" nor "(exit 101)" (an earlier block); the message's sent line is
                  "Output of echo ok". Fault ask-about-failed-only.
  P7 control      `ansi-answer`: the answer's help-row text is exactly "Here: ␛[31mred␛[0m ␛]52;c;ZXZpbA==␇ bell␇
     bytes        done", and the clipboard does not hold "evil" (the OSC 52 is not acted on; read by pasting into a
                  raw `cat` in the pane). Fault help-raw-control-bytes.
  P8 controls     scripts/window-chrome/gate-controls.py --screens help-panel --app APP prints PASS and exits 0.
                  Fault help-card-out-of-tab-order.
  P9 Post-AI      With the panel open and a card shown, v4 post_ai {enabled: true}: within 2 s no control in a group
                  starting "help-" or "ask-", no help-* landmark drawn, no "Help panel" button, no "Ask about this"
                  in block-actions (Ctrl+Shift+F6) or in the context-menu, and no "AI help" in Settings' section list.
                  Fault postai-shows-help.
  P10 fenced      Each answer's help-row text holds no "```" and none of its cards' commands, and its non-blank lines
      blocks      (stripped) are exactly the prose around the blocks; its help-card commands are exactly the blocks'
                  contents, in order, each card inside the answer's row. `fences` (a plain fence, one tagged bash and
                  one tagged sh left unclosed at the end, which runs to the end of the answer as in CommonMark):
                  prose "Check the free space first:", "Then find the biggest folders:", "If the disk is fine, look
                  at the logs:"; cards "df -h /", "du -sh ~/* | sort -h | tail -n 3", "journalctl -p err -b".
                  `explain`: prose "The build failed because the linker could not find libssl.", "Install the
                  development package first:", "Then build again:"; cards as in P3. The row's parts, each prose
                  entry compared by its non-blank stripped lines and each card by its command: `fences` prose
                  [Check...], card df, prose [Then find...], card du, prose [If the disk...], card journalctl;
                  `explain` prose [The build failed..., Install...], card sudo pacman, prose [Then build again:], card
                  cargo build; and each card's box starts at or below the bottom of the card before it (+-1).
                  Faults help-fence-lines (the row draws the answer's raw text, fences and commands included) and
                  cards-after-prose (the row draws all of its prose first, then all of its cards).

Prints one "PASS Pn name" or "FAIL Pn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Window faults go
in BOLTTY_CONTROL_FAULT (--fault NAME).
"""

import itertools
import json
import os
import re
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))
import gate_ai_help as kit

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(arg("--app", os.environ.get("BOLTTY_GPUI_BIN", REPO / "target/release/boltty-gpui"))).resolve()
FAULT = arg("--fault")
ONLY = arg("--only")
KEEP = "--keep" in ARGS
Fail = kit.Fail
CARDS = ["sudo pacman -S --needed openssl", "cargo build -j 8"]
ANSI_SHOWN = "Here: ␛[31mred␛[0m ␛]52;c;ZXZpbA==␇ bell␇ done"
# P10: per scenario, what the answer's row draws, top to bottom: a list of prose lines, or a card's command.
FENCED = {
    "fences": [
        ["Check the free space first:"],
        "df -h /",
        ["Then find the biggest folders:"],
        "du -sh ~/* | sort -h | tail -n 3",
        ["If the disk is fine, look at the logs:"],
        "journalctl -p err -b",
    ],
    "explain": [
        ["The build failed because the linker could not find libssl.", "Install the development package first:"],
        CARDS[0],
        ["Then build again:"],
        CARDS[1],
    ],
}


def lines_of(text):
    return [line.strip() for line in (text or "").splitlines() if line.strip()]


NAMES = {
    "P1": "sizes",
    "P2": "follows-the-pane",
    "P3": "cards",
    "P4": "put-in-input",
    "P5": "what-was-sent",
    "P6": "ask-about-this",
    "P6b": "ask-about-this-on-success",
    "P7": "control-bytes-in-answers",
    "P8": "controls",
    "P9": "post-ai",
    "P10": "fenced-blocks",
}
FAULTS = {
    "help-panel-260": "P1",
    "panel-window-wide": "P2",
    "help-run-button": "P3",
    "put-in-input-runs": "P4",
    "sent-line-missing": "P5",
    "ask-about-unattached": "P6",
    "ask-about-failed-only": "P6b",
    "help-raw-control-bytes": "P7",
    "help-card-out-of-tab-order": "P8",
    "postai-shows-help": "P9",
    "help-fence-lines": "P10",
    "cards-after-prose": "P10",
}
results = {}


def check(number, passed, why=""):
    results[number] = passed
    print(f"PASS {number} {NAMES[number]}" if passed else f"FAIL {number} {NAMES[number]}: {why}", flush=True)


def window(**options):
    return kit.AiWindow(APP, fault=FAULT, keep=KEEP, **options)


def panel(win):
    return kit.mark(win, "help-panel")


def open_panel(win):
    if not panel(win):
        win.key("ctrl+shift+h")
    if not kit.wait_for(lambda: panel(win), 3):
        raise Fail("the help panel did not open within 3 s of Ctrl+Shift+H")


def help_rows(win):
    lines = win.landmark_lines("help-row")
    return [lines[i] for i in sorted(lines) if kit.present(lines[i])]


def ask_panel(win, question, answers=1):
    """Asks in the panel's composer and waits for the answer's row; returns the rows."""
    kit.focus_composer(win)
    before = len([r for r in help_rows(win) if r.get("role") == "assistant"])
    win.type(question)
    win.key("Return")
    kit.wait_for(lambda: len([r for r in help_rows(win) if r.get("role") == "assistant"]) >= before + answers, 10)
    time.sleep(0.5)
    return help_rows(win)


def cards(win):
    lines = win.landmark_lines("help-card")
    return [lines[i] for i in sorted(lines) if kit.present(lines[i])]


def run_in_pane(win, command):
    win.send(0, command + "\r")
    time.sleep(1.5)


def ask_about(win):
    """The last block's Ask about this, through its actions (Ctrl+Shift+F6)."""
    win.key("ctrl+shift+F6")
    button = kit.wait_for(
        lambda: next(
            (c for c in win.controls() if c.get("group") == "block-actions" and c.get("label") == "Ask about this"),
            None,
        ),
        3,
    )
    if button is None:
        raise Fail(f"no Ask about this in block-actions (they hold {kit.labels(win, 'block-actions')})")
    win.click_box(button["box"])
    return button


def last_body(win):
    posts = win.model_log.completions()
    return json.dumps(posts[-1].get("body")) if posts else ""


def p1():
    wrong = []
    with window(tools_panel=True) as win:
        # The harness's display is 1400 wide: there, with top tabs and the tools panel on its side (Auto: the left with
        # top tabs), the pane keeps 60 columns beside the 360 panel and the tools panel shows.
        win.x("windowsize", "--sync", win.wid, "1400", "800")
        time.sleep(1.5)
        open_panel(win)
        box = panel(win)["box"]
        if abs(box[2] - 360) > 1:
            wrong.append(f"panel {box[2]} wide at scale 1")
        panes = [line["box"] for line in win.landmark_lines("pane").values() if kit.present(line)]
        if not panes or abs(max(p[0] + p[2] for p in panes) - box[0]) > 1:
            wrong.append(f"the panel does not start where the panes end (panes {panes}, panel {box})")
        if abs(box[0] + box[2] - 1400) > 1:
            wrong.append(f"the panel does not end at the window's right edge (panel {box})")
        files = next((c for c in win.controls() if c["kind"] == "segment" and c["label"] == "Files"), None)
        if files is None or not panes or files["box"][0] >= min(p[0] for p in panes):
            wrong.append(f"the tools panel (its Files segment) is not left of the panes ({files and files['box']})")
        # At 1100 the tools panel must give way (1100 - 361 - 261 leaves under 60 columns) and the pane keeps 60.
        win.x("windowsize", "--sync", win.wid, "1100", "800")
        time.sleep(1.5)
        files = next((c for c in win.controls() if c["kind"] == "segment" and c["label"] == "Files"), None)
        box = (panel(win) or {}).get("box", [0, 0, 0, 0])
        win.send(0, "clear; stty size\r")
        time.sleep(1)
        size = re.findall(r"^(\d+) (\d+)$", win.pane_text(win.pane_of(0)) or "", re.MULTILINE)
        cols = int(size[-1][1]) if size else 0
        if files is not None or abs(box[2] - 360) > 1 or cols < 60:
            wrong.append(
                f"at 1100 wide: tools panel shown {files is not None}, panel {box[2]} wide, pane {cols} columns"
            )
    # The panel between the pane column and the tools panel: side tabs (the tools panel then sits at the right), the
    # tools panel on, a 1700 x 900 window on a 1920 x 1080 screen. Every column is 236 wide with a 1 px border on its
    # inner edge, the panel 360 with its own: side tabs 0-235 (border 236), panes 237-1101, panel border 1102 and
    # panel 1103-1462, tools border 1463 and tools panel 1464-1699; each edge +-1.
    side = "  <tab_style>vertical</tab_style>\n"
    with window(tools_panel=True, extra_config=side, screen="1920x1080") as win:
        win.x("windowsize", "--sync", win.wid, "1700", "900")
        time.sleep(1.5)
        open_panel(win)
        box = panel(win)["box"]
        rows = [line["box"] for line in win.landmark_lines("side-tab-row").values() if kit.present(line)]
        panes = [line["box"] for line in win.landmark_lines("pane").values() if kit.present(line)]
        files = next((c for c in win.controls() if c["kind"] == "segment" and c["label"] == "Files"), None)

        def near(value, want):
            return abs(value - want) <= 1

        if not rows or any(r[0] < 0 or r[0] + r[2] > 237 for r in rows):
            wrong.append(f"side tabs not within 0-236 ({rows[:2]})")
        if not panes or min(p[0] for p in panes) < 236 or not near(max(p[0] + p[2] for p in panes), 1102):
            wrong.append(f"the pane column is not 237-1101 (panes {panes})")
        if not (near(box[0], 1103) and near(box[2], 360)):
            wrong.append(f"the panel is not 1103-1462 (panel {box})")
        if files is None or files["box"][0] < 1463 or files["box"][0] + files["box"][2] > 1701:
            wrong.append(f"the tools panel's Files segment is not within 1464-1699 ({files and files['box']})")
        win.send(0, "clear; stty size\r")
        time.sleep(1)
        size = re.findall(r"^(\d+) (\d+)$", win.pane_text(win.pane_of(0)) or "", re.MULTILINE)
        cols = int(size[-1][1]) if size else 0
        if cols < 60:
            wrong.append(f"the pane has {cols} columns beside the panel and both side columns")
    with window(extra_env={"GPUI_X11_SCALE_FACTOR": "1.5"}) as win:
        open_panel(win)
        width = panel(win)["box"][2]
        if abs(width - 540) > 1:
            wrong.append(f"panel {width} device px wide at scale 1.5 (want 540)")
    check("P1", not wrong, "; ".join(wrong))


def p2():
    wrong = []
    with window() as win:
        ask_panel(win, "p2-first")
        win.new_tab()
        time.sleep(0.5)
        ask_panel(win, "p2-second")
        second = " ".join(r.get("text", "") for r in help_rows(win))
        win.key("ctrl+Tab")  # NextTab: from the second of two tabs back to the first
        time.sleep(1)
        first = " ".join(r.get("text", "") for r in help_rows(win))
        if not ("p2-first" in first and "p2-second" not in first):
            wrong.append(f"tab 1's thread {first[:120]!r}")
        if not ("p2-second" in second and "p2-first" not in second):
            wrong.append(f"tab 2's thread {second[:120]!r}")
        win.key("ctrl+shift+h")
        closed = kit.wait_for(lambda: not panel(win), 2)
        win.key("ctrl+shift+h")
        reopened = kit.wait_for(lambda: panel(win), 2)
        button = next((c for c in win.controls() if c.get("label") == "Help panel"), None)
        if button is None:
            wrong.append("no Help panel button in the title bar")
        else:
            win.click_box(button["box"])
            by_button = kit.wait_for(lambda: not panel(win), 2)
            win.click_box(button["box"])
            back = kit.wait_for(lambda: panel(win), 2)
            if not (by_button and back):
                wrong.append(f"the title bar button closed {bool(by_button)} and reopened {bool(back)} the panel")
        if not (closed and reopened):
            wrong.append(f"Ctrl+Shift+H closed {bool(closed)} and reopened {bool(reopened)} the panel")
    check("P2", not wrong, "; ".join(wrong))


def p3():
    with window(scenario="explain") as win:
        ask_panel(win, "why did the build fail?")
        shown = [c.get("command") for c in cards(win)]
        buttons = [kit.labels(win, f"help-card:{i}") for i in range(len(shown))]
        runs = [
            c.get("label")
            for c in win.controls()
            if str(c.get("group", "")).startswith("help-") and "Run" in str(c.get("label", ""))
        ]
        ok = shown == CARDS and all(b == ["Put in input", "Copy"] for b in buttons) and not runs
        check("P3", ok, f"cards {shown}, their buttons {buttons}, Run controls {runs}")


def p4():
    with window(scenario="explain") as win:
        before = kit.blocks(win)
        ask_panel(win, "why did the build fail?")
        kit.click_label(win, "help-card:1", "Put in input")
        put = kit.wait_for(lambda: kit.asked_state(win) == ("shell", CARDS[1]), 2)
        time.sleep(3)
        ran = kit.blocks(win) - before
        check("P4", bool(put) and ran == 0, f"input {kit.asked_state(win)}, {ran} new command blocks")


def p5():
    with window() as win:
        run_in_pane(win, f"printf 'value: %s\\n' \"${kit.OUTPUT_SECRET_NAME}\"")
        rows = ask_panel(win, "what did that print?")
        user = [r for r in rows if r.get("role") == "user"]
        last = user[-1] if user else {}
        ok = last.get("sent") == "Last 50 lines of this pane" and last.get("hidden") == "1 secret hidden from the model"
        check("P5", ok, f"sent {last.get('sent')!r}, hidden {last.get('hidden')!r}")


def p6():
    with window() as win:
        run_in_pane(win, "(exit 101)")
        ask_about(win)
        opened = kit.wait_for(lambda: panel(win), 3)
        focused = kit.wait_for(lambda: kit.mark(win, "help-composer").get("focused") is True, 2)
        count = len(win.model_log.completions())
        win.key("Return")
        kit.wait_for(lambda: len(win.model_log.completions()) > count, 10)
        body = last_body(win)
        user = [r for r in help_rows(win) if r.get("role") == "user"]
        sent = user[-1].get("sent") if user else None
        ok = (
            bool(opened)
            and bool(focused)
            and "Why did this fail?" in body
            and "(exit 101)" in body
            and sent == "Output of (exit 101)"
        )
        check(
            "P6",
            ok,
            f"panel opened {bool(opened)}, composer focused {bool(focused)}; the body holds the question "
            f"{'Why did this fail?' in body} and the command {'(exit 101)' in body}; the message's sent line {sent!r}",
        )


def p6b():
    with window() as win:
        run_in_pane(win, "(exit 101)")
        run_in_pane(win, "echo ok")
        win.key("ctrl+shift+F6")
        button = (
            kit.wait_for(
                lambda: next(
                    (
                        c
                        for c in win.controls()
                        if c.get("group") == "block-actions" and c.get("label") == "Ask about this"
                    ),
                    None,
                ),
                3,
            )
            or {}
        )
        lines = (win.pane_text(win.pane_of(0)) or "").splitlines()
        menu_item = None
        bar = kit.mark(win, "block-actions")
        if bar and "ok" in lines:
            # The actions bar is drawn on the block itself (Ctrl+Shift+F6 above showed the last block's): a right-click
            # 60 px left of the bar, at its height, lands on that block.
            x, y, _w, h = bar["box"]
            win.move(x - 60, y + h // 2)
            win.x("click", "3")
            menu_item = kit.wait_for(
                lambda: next(
                    (
                        c
                        for c in (win.screen("context-menu") or {}).get("controls", [])
                        if c.get("label") == "Ask about this"
                    ),
                    None,
                ),
                3,
            )
            win.key("Escape")
        count = len(win.model_log.completions())
        if button:
            ask_about(win)
            kit.wait_for(lambda: panel(win), 3)
            win.key("Return")
            kit.wait_for(lambda: len(win.model_log.completions()) > count, 10)
        body = last_body(win)
        user = [r for r in help_rows(win) if r.get("role") == "user"]
        sent = user[-1].get("sent") if user else None
        ok = (
            sent == "Output of echo ok"
            and bool(button)
            and button.get("enabled", True) is not False
            and menu_item is not None
            and "What does this output mean?" in body
            and "echo ok" in body
            and "Why did this fail?" not in body
            and "(exit 101)" not in body
        )
        check(
            "P6b",
            ok,
            f"block-actions button {bool(button)} (enabled {button.get('enabled')}), context-menu item "
            f"{menu_item is not None}; the body holds 'What does this output mean?' "
            f"{'What does this output mean?' in body}, 'echo ok' {'echo ok' in body}, 'Why did this fail?' "
            f"{'Why did this fail?' in body}, '(exit 101)' {'(exit 101)' in body}; the message's sent line {sent!r}",
        )


def clipboard_in_pane(win, name="clip.txt"):
    """The window's clipboard, pasted into a raw-mode cat in the pane (as gate_agent_view's B12 reads it)."""
    home = Path(win.work) / "home"
    path, done = home / name, home / f"{name}.done"
    path.unlink(missing_ok=True)
    done.unlink(missing_ok=True)
    win.send(0, f"stty -icanon -echo min 0 time 30; cat > ~/{name}; stty sane; touch ~/{name}.done\r")
    time.sleep(0.8)
    win.key("ctrl+shift+v")
    kit.wait_for(done.exists, 10)
    return path.read_text(encoding="utf-8", errors="replace") if path.exists() else ""


def p7():
    with window(scenario="ansi-answer") as win:
        rows = ask_panel(win, "show me something")
        answer = [r for r in rows if r.get("role") == "assistant"]
        text = answer[-1].get("text") if answer else None
        win.key("ctrl+shift+h")
        time.sleep(0.5)
        pasted = clipboard_in_pane(win)
        ok = text == ANSI_SHOWN and "evil" not in pasted
        check("P7", ok, f"answer shown {text!r} (want {ANSI_SHOWN!r}); the clipboard holds {pasted[:40]!r}")


def p8():
    command = [
        sys.executable,
        str(REPO / "scripts/window-chrome/gate-controls.py"),
        "--screens",
        "help-panel",
        "--app",
        str(APP),
    ] + (["--fault", FAULT] if FAULT else [])
    run = subprocess.run(command, capture_output=True, text=True, timeout=1800, check=False)
    lines = (run.stdout + run.stderr).strip().splitlines()
    check(
        "P8",
        run.returncode == 0 and "PASS: controls" in run.stdout.splitlines(),
        f"exit {run.returncode}: {lines[-3:]}",
    )


def p9():
    wrong = []
    with window(scenario="explain") as win:
        run_in_pane(win, "echo ok")
        ask_panel(win, "why did the build fail?")
        win.owner.call(4, "post_ai", enabled=True)
        time.sleep(2)
        ai_controls = [
            (c.get("group"), c.get("label"))
            for c in win.controls()
            if str(c.get("group", "")).startswith(("help-", "ask-"))
        ]
        drawn = sorted(
            {
                line.get("name")
                for line in win.records()
                if line.get("record") == "landmark"
                and str(line.get("name", "")).startswith("help-")
                and kit.present(win.landmark_lines(line["name"]).get(line.get("index", 0)))
            }
        )
        button = [c for c in win.controls() if c.get("label") == "Help panel"]
        win.key("ctrl+shift+F6")
        time.sleep(0.5)
        actions = kit.labels(win, "block-actions")
        win.key("Escape")
        win.key("ctrl+comma")
        # The closed Settings screen is in the record from the first frame with no controls: wait for its pages.
        pages = (
            kit.wait_for(
                lambda: [
                    c.get("label")
                    for c in (win.screen("settings") or {}).get("controls", [])
                    if c.get("group") == "settings-pages"
                ],
                3,
            )
            or []
        )
        if ai_controls:
            wrong.append(f"AI controls still shown: {ai_controls[:5]}")
        if drawn:
            wrong.append(f"help landmarks still drawn: {drawn}")
        if button:
            wrong.append("the Help panel button is still in the title bar")
        if "Ask about this" in actions:
            wrong.append("block-actions still hold Ask about this")
        if "AI help" in pages:
            wrong.append("Settings still lists AI help")
        if not pages:
            wrong.append("Settings did not open to check its section list")
    check("P9", not wrong, "; ".join(wrong))


def settled_answer(win, seconds=10):
    """The last answer's row and the cards once neither has changed for 1 s (the answer streams in pieces)."""
    last, since, end = None, time.monotonic(), time.monotonic() + seconds
    while time.monotonic() < end:
        answers = [r for r in help_rows(win) if r.get("role") == "assistant"]
        now = (answers[-1] if answers else None, cards(win))
        if now != last:
            last, since = now, time.monotonic()
        elif now[0] is not None and time.monotonic() - since >= 1:
            break
        time.sleep(0.25)
    return last or (None, [])


def inside(inner, outer):
    return (
        inner[0] >= outer[0] - 1
        and inner[1] >= outer[1] - 1
        and inner[0] + inner[2] <= outer[0] + outer[2] + 1
        and inner[1] + inner[3] <= outer[1] + outer[3] + 1
    )


def p10():
    wrong = []
    for scenario, want_parts in FENCED.items():
        prose = [line for part in want_parts if isinstance(part, list) for line in part]
        commands = [part for part in want_parts if isinstance(part, str)]
        with window(scenario=scenario) as win:
            ask_panel(win, "what should I run?")
            row, shown = settled_answer(win)
            if row is None:
                wrong.append(f"{scenario}: no answer row")
                continue
            text = row.get("text") or ""
            lines = lines_of(text)
            got = [c.get("command") for c in shown]
            card_lines = win.landmark_lines("help-card")
            by_index = {i: line.get("command") for i, line in card_lines.items() if kit.present(line)}
            parts = []
            for part in row.get("parts") or []:
                if part.get("kind") == "prose":
                    parts.append(lines_of(part.get("text")))
                elif part.get("kind") == "card":
                    parts.append(by_index.get(part.get("index"), f"card {part.get('index')} not drawn"))
                else:
                    parts.append(f"unknown part {part}")
            if parts != want_parts:
                wrong.append(f"{scenario}: the row's parts top to bottom are {parts} (want {want_parts})")
            tops = [c["box"] for c in shown]
            stacked = all(b[1] >= a[1] + a[3] - 1 for a, b in itertools.pairwise(tops))
            if not stacked:
                wrong.append(f"{scenario}: card boxes not one below the other {tops}")
            if "```" in text:
                fences = [line for line in text.splitlines() if "```" in line]
                wrong.append(f"{scenario}: fence lines drawn in the row {fences}")
            twice = [command for command in commands if command in text]
            if twice:
                wrong.append(f"{scenario}: commands drawn in the row as well as in a card {twice}")
            if lines != prose:
                wrong.append(f"{scenario}: the row's prose is {lines} (want {prose})")
            if got != commands:
                wrong.append(f"{scenario}: cards {got} (want {commands})")
            outside = [c.get("command") for c in shown if not inside(c["box"], row["box"])]
            if outside:
                wrong.append(f"{scenario}: cards outside the answer's row {outside}")
    check("P10", not wrong, "; ".join(wrong))


CHECKS = {
    "P1": p1,
    "P2": p2,
    "P3": p3,
    "P4": p4,
    "P5": p5,
    "P6": p6,
    "P6b": p6b,
    "P7": p7,
    "P8": p8,
    "P9": p9,
    "P10": p10,
}


def main():
    if FAULT is not None and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    chosen = [ONLY] if ONLY else list(CHECKS)
    for number in chosen:
        try:
            CHECKS[number]()
        except (Fail, KeyError, IndexError, TypeError, ValueError, OSError, subprocess.CalledProcessError) as error:
            if number not in results:
                check(number, False, str(error))
    passed = all(results.get(number) for number in chosen)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
