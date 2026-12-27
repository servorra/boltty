#!/usr/bin/env python3
"""Gate for the actions on command blocks in the gpui-ce window: the hover bar (Quiet and Cards), its keyboard route,
Copy output, Copy command, Run again, Ask agent and Ask about this.

Usage: gate_block_actions.py [--app PATH] [--fault NAME] [--keep] [--only A1|A2|...]

Runs boltty (--app, else $BOLTTY_BIN, else target/release/boltty) under Xvfb at scale 1 in the side
tabs harness, one fresh window per check: bash, Editor input, one pane, tools panel off, cursor blink and animations
off, PATH=/usr/bin:/bin. Commands go to the shell through the owner API; blocks, tasks and pane text come from the
server; boxes and focus from the control record.

The rules and their sources:
  [T] docs/terminal.md: "Hovering a block shows one floating bar over the meta text: Copy output, Copy command, Run
      again, Ask agent (not in Post-AI mode) and ⋯ (the right-click menu)".
  [A] AI help (Marc, 2026-11-27, Y56 B; pane/actions.rs): "Ask about this" on every block, before ⋯ (at the end
      of a card's bar, which has no ⋯); none in Post-AI mode. docs/terminal.md's sentence in [T] predates it.
  [P] docs/post-ai.md: Post-AI leaves Ask agent out; outside it Ask agent shows whatever the pane's agent access, as
      in the old window.
  [S] docs/shortcuts.md: Ctrl+Shift+F6 focuses a block's actions; Card:ArrowRight and Card:Tab choose the next one,
      Card:Enter activates it, Card:Escape gives the keyboard back to the pane.
  [G] docs/getting-started.md: "Copy gives the masked text, including stars". [I] docs/agent-api.md: send queues the
      block's selected bytes as a task (tasks lists it, task_get returns its payload).
  [M] the window's right-click menu rows of the same names (context_menu.rs): Copy command writes the trimmed
      command, Copy output the server's masked copy of the output, Run again types the command and Enter into the
      pane, which runs it at once (the maintainer's decision, 2026-11-26, as the old window and the menu do).
  [R] the design rulebook: the block toolbar 18 high (h_block_bar), its buttons 22 x 18; opacity 72 % / 100 % and the
      shadow are not measured here.
  [H] the maintainer's ruling (2026-11-26): each action's hit is 24 x 24 (the 24 px minimum), centred
      on its drawn 22 x 18 box, the hits not overlapping, so the buttons stand 2 apart (a quiet bar 142 wide, a card's
      94, with Ask about this [A]).
  [D] the decided placement (the maintainer, 2026-11-26): the bar shows while the pointer is over any row
      of a block, on that block only. Quiet: its right edge 12 inside the pane's right edge (the pane padding),
      centred on the block's meta row. Cards: in the header band, centred in it, its right edge 8 left of the
      duration. Quiet shows Copy output, Copy command, Run again, Ask agent, ⋯; Cards show Copy, Rerun, Ask agent
      (each with Ask about this added [A]);
      Ask agent queues the block with the label "Look at this command and its output"; ⋯ opens the right-click menu.

Record contract (to go into scripts/window-chrome/RECORD.md): while a bar shows, landmark block-actions has its box,
and the main-window screen lists one control per action, kind icon-button, group "block-actions", labelled as above
(the ⋯ action labelled "⋯"); written only while the bar shows, on the pane that last had the keyboard. Keyboard
focus on an action is the screen line's "focus" (its id) with "keyboard" true.

The clipboard is read straight from the gate's X display (`xclip -o -selection clipboard`), so a check sees what
Copy put there and nothing else: a paste into the pane would go to Boltty's input, which takes typed and pasted
text whenever the shell waits at a prompt or a program reads a line. After each read the gate puts a marker of its
own on the clipboard, so a later Copy that writes nothing reads as the marker, never as an earlier Copy's text. Grid
geometry comes from the pane-text landmark.

Expected results, fixed before the run:
  A1 hover-quiet   block_style quiet, after `echo a1-first` and `echo a1-second`: the pointer on the second block's
                   output row shows, within 1 s, one bar (no other block's) whose actions are, left to right, Copy
                   output, Copy command, Run again, Ask agent, Ask about this, ⋯ [T][D][A], each 22 x 18 and the bar 18 high [R], each
                   action's hit 24 x 24 centred on its button, no two hits overlapping [H]; the bar's right edge 12
                   inside the pane's right edge and its centre on the meta row above the block's command (the
                   meta-text box ending nearest above it) [D], all within 1 px; neither the bar nor an action
                   overlaps a grid cell holding a character; ⋯ opens the right-click menu (the context-menu screen
                   lists controls within 1 s); the pointer moved to an empty row of the pane hides the bar within
                   1 s, and so does the pointer moved out of the pane (just above it).
  A2 hover-cards   block_style cards, the same block: the actions are Copy, Rerun, Ask agent, Ask about this [D][A], each 22 x 18
                   with a 24 x 24 hit as in A1, the bar 18 high, inside the block's header band (block-card-header)
                   and centred in it, its right edge 8 left of the duration (block-card-duration) [D], within 1 px,
                   over no character; hidden within 1 s of the pointer leaving, both ways as in A1.
  A3 copy-masked   after `echo ghp_` and 36 A's (a known token pattern [G]): Copy command puts "echo " and 40 "*" on the
                   clipboard; Copy output puts 40 "*" (and a line end, if any); neither holds the token.
  A4 run-again     after `echo a4-$((20+3))`: Run again gives, within 5 s, one new finished block in the same pane with
                   the same command and output "a4-23", and the window still has one pane [M].
  A5 ask-agent-gate with Agent access off, Ask agent is among the actions; in a window started with post_ai true it is
                   not, and the other actions still are [P].
  A6 ask-agent-send after `printf 'a6-payload-text\\n'`: Ask agent queues, within 2 s, exactly one new task on that pane
                   (v2 tasks) labelled "Look at this command and its output", whose payload (v2 task_get) is
                   "a6-payload-text" after trailing whitespace [I][D].
  A7 keyboard      after `echo a7-keys`: Ctrl+Shift+F6 shows the newest block's actions with keyboard focus on one of
                   them; Right moves the focus to the action right of it; moving to "Copy command" and Enter puts
                   "echo a7-keys" on the clipboard; Escape hides the actions [S].
  A8 sticky-masked after `seq 200; : ghp_` and 36 A's, so that the command has scrolled off the top: the line above the
                   output (landmark sticky-line) reads exactly "seq 200; : " and 40 "*".
  A9 run-again-as-typed  after `sh ~/note-args ghp_` and 36 A's, a script that writes down its arguments and prints "noted":
                   Run again gives, within 5 s, a second line in its file, and both are exactly the token. Neither the
                   server's answer the window draws from (v3 snapshot) nor the window's own record holds the token.
  A10 secret-known-later  after `: plum-orchard-lantern-meadow; echo a10-done`, words no pattern knows: v3 snapshot names
                   that command as typed. The words are then stored in a private keyring as a model's key, the server is
                   told of the model (v4 ai_models_set) and `echo a10-next` runs: within 5 s snapshot names the first
                   command as ": " and 27 "*" and "; echo a10-done", and Copy command puts exactly that on the clipboard.
  A11 stars-never-run  a window from before v3 run_again types a command again as the screen named it, and a shell takes the
                   stars for a file pattern. After A9's command, v3 input with that masked command and Enter in one piece
                   is refused with the code masked_command and the script notes nothing more within 2 s; so it is when the
                   command was typed with a blank in front and is sent without it, as such a window's menu does. The text
                   sent one byte at a time, as a person types, goes through: within 5 s the script notes a second line.

Prints one "PASS An name" or "FAIL An name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted faults
(a boltty built with the control-faults feature, see control_record.rs and faults.rs), each failing its checks:
actions-stay A1, actions-over-text A2, copy-unmasked and card-command-raw A3 A8 A9 A10, run-again-dead A4 A9,
ask-agent-in-post-ai A5, ask-agent-not-sent A6, card-keys-dead A7, run-again-masked A9, card-mask-kept A10,
masked-command-typed A11. --only takes one check or several with commas; a name that is no check is an error.
"""

import base64
import itertools
import os
import shutil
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
sys.path.insert(0, str(HERE.parent / "sessions"))
from chrome_harness import Fail, until
from pane_api import blocks, click_output, screen, to_shell, wait_for
from private_keyring import Keyring
from side_window import SideWindow

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(
    arg("--app", os.environ.get("BOLTTY_BIN", REPO / "target/release/boltty"))
).resolve()
FAULT = arg("--fault")
KEEP = "--keep" in ARGS
ONLY = [number for number in (arg("--only") or "").split(",") if number]

FIXED_PATH = "/usr/bin:/bin"
QUIET_ACTIONS = ["Copy output", "Copy command", "Run again", "Ask agent", "Ask about this", "⋯"]  # [T][D][A]
CARD_ACTIONS = ["Copy", "Rerun", "Ask agent", "Ask about this"]  # [D][A]
BAR_HEIGHT = 18  # [R] h_block_bar
BUTTON = (22, 18)  # [R]
HIT = (24, 24)  # the 24 px hit minimum, centred on the drawn button [H]
PANE_PADDING = 12  # [D] the quiet bar's right edge inside the pane's
DURATION_GAP = 8  # [D] the card bar's right edge left of the duration
ASK_LABEL = "Look at this command and its output"  # [D]
SLACK = 1
HOVER_SECONDS = 1.0
LIVE_SECONDS = 2.0
RUN_SECONDS = 5.0
SETTLE_SECONDS = 1.0
TOKEN = (
    "ghp_" + "A" * 36
)  # a made-up value in a GitHub token's shape, never a real credential

NAMES = {
    "A1": "hover-quiet",
    "A2": "hover-cards",
    "A3": "copy-masked",
    "A4": "run-again",
    "A5": "ask-agent-gate",
    "A6": "ask-agent-send",
    "A7": "keyboard",
    "A8": "sticky-masked",
    "A9": "run-again-as-typed",
    "A10": "secret-known-later",
    "A11": "stars-never-run",
}

results = {}


def check(number, passed, why=""):
    results[number] = passed
    print(
        f"PASS {number} {NAMES[number]}"
        if passed
        else f"FAIL {number} {NAMES[number]}: {why}",
        flush=True,
    )


def shown(box):
    return bool(box) and box[2] > 0 and box[3] > 0


def overlaps(a, b):
    return (
        a[0] < b[0] + b[2]
        and b[0] < a[0] + a[2]
        and a[1] < b[1] + b[3]
        and b[1] < a[1] + a[3]
    )


# ---------------------------------------------------------------- the window and its blocks


def ready(win):
    pane = win.pane_of(0)
    until(lambda: win.cwd(pane).endswith("/HIH"), "the shell starts", 20)
    time.sleep(SETTLE_SECONDS)
    return pane


def run(win, pane, command):
    count = len(blocks(win, pane))
    to_shell(win, pane, (command + "\r").encode())
    until(
        lambda: any(b.get("complete") for b in blocks(win, pane)[count:]),
        f"{command!r} finishes",
        RUN_SECONDS * 2,
    )
    time.sleep(SETTLE_SECONDS)


def action_controls(win):
    """{label: control} of the block actions the main-window line lists now."""
    line = win.screen("main-window")
    return {
        c.get("label"): c
        for c in (line.get("controls", []) if line else [])
        if c.get("group") == "block-actions" and c.get("kind") == "icon-button"
    }


def in_order(found):
    return [label for label, _ in sorted(found.items(), key=lambda kv: kv[1]["box"][0])]


def near(a, b):
    return abs(a - b) <= SLACK


def bars(win):
    return [
        line["box"]
        for line in win.landmark_lines("block-actions").values()
        if shown(line.get("box"))
    ]


def text_cells(win, pane):
    """The boxes of the grid cells that hold a character, from the server's screen and the pane-text landmark."""
    line = win.landmark_lines("pane-text").get(0) or {}
    box = line.get("box")
    if not shown(box):
        raise Fail("no pane-text landmark to place the grid")
    reply = screen(win, pane)
    cw, ch = box[2] / reply["cols"], box[3]
    tops = line.get("row_tops") or []
    cells = []
    for row, text in enumerate(reply["lines"]):
        top = box[1] + (tops[row] if row < len(tops) else row * ch)
        for col, char in enumerate(text):
            if not char.isspace():
                cells.append([box[0] + col * cw, top, cw, ch])
    return cells


def row_centre(win, pane, text):
    """The centre of the screen row whose text is `text`, as the window draws it."""
    line = win.landmark_lines("pane-text").get(0) or {}
    box = line["box"]
    reply = screen(win, pane)
    tops = line.get("row_tops") or []
    for row, line_text in enumerate(reply["lines"]):
        if line_text.strip() == text:
            top = box[1] + (tops[row] if row < len(tops) else row * box[3])
            return box[0] + 40, top + box[3] / 2
    raise Fail(f"no screen row reading {text!r}")


def hover(win, pane, text):
    x, y = row_centre(win, pane, text)
    win.move(x, y)
    time.sleep(0.2)
    win.move(x + 1, y)


def click_action(win, label):
    control = action_controls(win).get(label)
    if control is None:
        raise Fail(f"no {label!r} action shows")
    win.click_box(control["box"])


CLIPBOARD_MARKER = "gate-clipboard-read"


def read_clipboard(win, pane):
    """What the window's X clipboard holds (None when nothing owns it), read with xclip on the gate's display; the
    gate's marker then takes the clipboard over, so the next read shows only what a later Copy writes. `pane` is
    unused: the clipboard belongs to the display, not to a pane."""
    del pane
    done = subprocess.run(
        ["xclip", "-o", "-selection", "clipboard"],
        env=win.env,
        capture_output=True,
        timeout=5,
        check=False,
    )
    got = done.stdout.decode(errors="replace") if done.returncode == 0 else None
    # xclip -i stays in the background serving the marker until another owner takes the clipboard or the display
    # ends with the window's Xvfb.
    subprocess.run(
        ["xclip", "-i", "-selection", "clipboard"],
        env=win.env,
        input=CLIPBOARD_MARKER.encode(),
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        timeout=5,
        check=False,
    )
    return got


def tasks(win, pane):
    return win.owner.call(2, "tasks", tab_id=pane).get("tasks", [])


# ---------------------------------------------------------------- the checks


def row_box(win, pane, text):
    """[x, y, w, h] of the screen row whose text is `text`, as drawn."""
    line = win.landmark_lines("pane-text").get(0) or {}
    box = line["box"]
    tops = line.get("row_tops") or []
    for row, line_text in enumerate(screen(win, pane)["lines"]):
        if line_text.strip() == text:
            top = box[1] + (tops[row] if row < len(tops) else row * box[3])
            return [box[0], top, box[2], box[3]]
    raise Fail(f"no screen row reading {text!r}")


def common(win, pane, found, want, problems):
    """The checks the two block styles share: the actions and their order, sizes, one bar, over no text."""
    if in_order(found) != want:
        problems.append(f"actions left to right {in_order(found)} (want {want})")
    odd = {
        label: c["box"]
        for label, c in found.items()
        if not (near(c["box"][2], BUTTON[0]) and near(c["box"][3], BUTTON[1]))
    }
    if odd:
        problems.append(f"actions not {BUTTON[0]} x {BUTTON[1]}: {odd}")
    off = {}
    for label, c in found.items():
        box, hit = c["box"], c.get("hit") or [0, 0, 0, 0]
        centred = near(hit[0] + hit[2] / 2, box[0] + box[2] / 2) and near(
            hit[1] + hit[3] / 2, box[1] + box[3] / 2
        )
        if not (near(hit[2], HIT[0]) and near(hit[3], HIT[1]) and centred):
            off[label] = (box, hit)
    if off:
        problems.append(
            f"hit boxes not {HIT[0]} x {HIT[1]} centred on the button: {off}"
        )
    hits = sorted(
        (c.get("hit") or [0, 0, 0, 0] for c in found.values()), key=lambda h: h[0]
    )
    crossing = [(a, b) for a, b in itertools.pairwise(hits) if overlaps(a, b)]
    if crossing:
        problems.append(f"hit boxes overlap: {crossing}")
    shown_bars = bars(win)
    if len(shown_bars) != 1:
        problems.append(f"{len(shown_bars)} bars show (want 1, the hovered block's)")
        return None
    bar = shown_bars[0]
    if not near(bar[3], BAR_HEIGHT):
        problems.append(f"the bar {bar} is not {BAR_HEIGHT} high")
    cells = text_cells(win, pane)
    covering = [
        box
        for box in [bar] + [c["box"] for c in found.values()]
        if any(overlaps(box, cell) for cell in cells)
    ]
    if covering:
        problems.append(f"over text: {covering[:3]}")
    return bar


def leaves(win, pane, text, problems):
    """The pointer leaving the block hides its actions, both to an empty row of the pane and out of the pane."""
    win.away()
    if not wait_for(lambda: not action_controls(win) and not bars(win), HOVER_SECONDS):
        problems.append(
            f"after the pointer moved to an empty row, still shown: {in_order(action_controls(win))} {bars(win)}"
        )
    hover(win, pane, text)
    if not wait_for(lambda: action_controls(win), HOVER_SECONDS):
        problems.append("hovering the block again showed no actions")
        return
    pane_box = win.landmark_box("pane", 0)
    if pane_box[1] < 8:
        problems.append(
            f"no room above the pane {pane_box} to move the pointer out of it"
        )
        return
    win.away((int(pane_box[0] + pane_box[2] / 2), int(pane_box[1] - 6)))
    if not wait_for(lambda: not action_controls(win) and not bars(win), HOVER_SECONDS):
        problems.append(
            f"after the pointer left the pane, still shown: {in_order(action_controls(win))} {bars(win)}"
        )


def hover_quiet(win):
    pane = ready(win)
    run(win, pane, "echo a1-first")
    run(win, pane, "echo a1-second")
    hover(win, pane, "a1-second")
    if not wait_for(lambda: action_controls(win), HOVER_SECONDS):
        check(
            "A1", False, "hovering the block's output row showed no actions within 1 s"
        )
        return
    problems = []
    bar = common(win, pane, action_controls(win), QUIET_ACTIONS, problems)
    if bar:
        pane_box = win.landmark_box("pane", 0)
        if not near(bar[0] + bar[2], pane_box[0] + pane_box[2] - PANE_PADDING):
            problems.append(
                f"the bar {bar} should end {PANE_PADDING} inside the pane's right edge ({pane_box})"
            )
        command_top = row_box(win, pane, "echo a1-second")[1]
        metas = [
            line["box"]
            for line in win.landmark_lines("meta-text").values()
            if shown(line.get("box"))
            and line["box"][1] + line["box"][3] <= command_top + SLACK
        ]
        meta = max(metas, key=lambda b: b[1]) if metas else None
        if not meta or not near(bar[1] + bar[3] / 2, meta[1] + meta[3] / 2):
            problems.append(f"the bar {bar} should be centred on the meta row {meta}")
    more = action_controls(win).get("⋯")
    if more:
        win.click_box(more["box"])
        if not wait_for(
            lambda: (win.screen("context-menu") or {}).get("controls"), HOVER_SECONDS
        ):
            problems.append("⋯ did not open the right-click menu")
        win.key("Escape")
        time.sleep(0.3)
        hover(win, pane, "a1-second")
        wait_for(lambda: action_controls(win), HOVER_SECONDS)
    leaves(win, pane, "a1-second", problems)
    check("A1", not problems, "; ".join(problems))


def hover_cards(win):
    pane = ready(win)
    run(win, pane, "echo a1-first")
    run(win, pane, "echo a1-second")
    hover(win, pane, "a1-second")
    if not wait_for(lambda: action_controls(win), HOVER_SECONDS):
        check(
            "A2", False, "hovering the card's output row showed no actions within 1 s"
        )
        return
    problems = []
    bar = common(win, pane, action_controls(win), CARD_ACTIONS, problems)
    if bar:
        cards = {
            i: line
            for i, line in win.landmark_lines("block-card").items()
            if shown(line.get("box"))
        }
        index = next(
            (i for i, line in cards.items() if line.get("command") == "echo a1-second"),
            None,
        )
        header = (
            (win.landmark_lines("block-card-header").get(index) or {}).get("box")
            if index is not None
            else None
        )
        duration = (
            (win.landmark_lines("block-card-duration").get(index) or {}).get("box")
            if index is not None
            else None
        )
        if not header or not (
            bar[1] >= header[1] - SLACK
            and bar[1] + bar[3] <= header[1] + header[3] + SLACK
        ):
            problems.append(f"the bar {bar} should lie in the header band {header}")
        elif not near(bar[1] + bar[3] / 2, header[1] + header[3] / 2):
            problems.append(
                f"the bar {bar} should be centred in the header band {header}"
            )
        if not duration or not near(bar[0] + bar[2], duration[0] - DURATION_GAP):
            problems.append(
                f"the bar {bar} should end {DURATION_GAP} left of the duration {duration}"
            )
    leaves(win, pane, "a1-second", problems)
    check("A2", not problems, "; ".join(problems))


def copy_masked(win):
    pane = ready(win)
    run(win, pane, "echo " + TOKEN)
    problems = []
    for label, want in (
        ("Copy command", "echo " + "*" * len(TOKEN)),
        ("Copy output", "*" * len(TOKEN)),
    ):
        hover(win, pane, "*" * len(TOKEN))
        if not wait_for(lambda name=label: name in action_controls(win), HOVER_SECONDS):
            problems.append(f"no {label!r} action on hover")
            continue
        click_action(win, label)
        time.sleep(0.5)
        got = read_clipboard(win, pane)
        if got is None or got.rstrip("\n") != want or TOKEN in (got or ""):
            problems.append(f"{label}: clipboard {got!r} (want {want!r})")
    check("A3", not problems, "; ".join(problems))


def sticky_masked(win):
    pane = ready(win)
    run(win, pane, f"seq 200; : {TOKEN}")
    want = "seq 200; : " + "*" * len(TOKEN)

    def text():
        return (win.landmark_lines("sticky-line").get(0) or {}).get("text")

    wait_for(text, LIVE_SECONDS)
    said = text()
    check("A8", said == want, f"the line above the output reads {said!r} (want {want!r})")


def shown_commands(win, pane):
    """The commands the server names to the window with the pane's screen."""
    anchors = win.owner.call(3, "snapshot", tab_id=pane)["block_anchors"]
    return [(block.get("command") or "").strip() for block in anchors["blocks"]]


def noting_script(win):
    """Puts ~/note-args there, which writes down its arguments and prints "noted"; gives what reads its lines."""
    noted = win.work / "home/noted"
    (win.work / "home/note-args").write_text(f'printf "%s\\n" "$*" >> {noted}\necho noted\n', encoding="utf-8")
    return lambda: noted.read_text(encoding="utf-8").splitlines() if noted.exists() else []


def run_again_as_typed(win):
    pane = ready(win)
    lines = noting_script(win)
    run(win, pane, f"sh ~/note-args {TOKEN}")
    if lines() != [TOKEN]:
        check("A9", False, f"the script noted {lines()} the first time, want the token once")
        return
    hover(win, pane, "noted")
    if not wait_for(lambda: "Run again" in action_controls(win), HOVER_SECONDS):
        check("A9", False, "no 'Run again' action on hover")
        return
    click_action(win, "Run again")
    wait_for(lambda: len(lines()) > 1, RUN_SECONDS)
    time.sleep(0.5)
    problems = [] if lines() == [TOKEN, TOKEN] else [f"the script noted {lines()}, want the token twice"]
    if any(TOKEN in command for command in shown_commands(win, pane)):
        problems.append("the server names the token to the window")
    if TOKEN in win.record_path.read_text(encoding="utf-8", errors="replace"):
        problems.append("the window's record holds the token")
    check("A9", not problems, "; ".join(problems))


def stars_never_run(win):
    pane = ready(win)
    lines = noting_script(win)
    masked = f"note-args {'*' * len(TOKEN)}"
    problems = []
    # The path is written in two ways, so that the second case is not refused for the command of the first.
    for case, typed, line in (
        ("as typed", f"sh ~/note-args {TOKEN}", f"sh ~/{masked}"),
        ("without its blank", f" sh ~/./note-args {TOKEN}", f"sh ~/./{masked}"),
    ):
        before = len(lines())
        run(win, pane, typed)
        if lines()[before:] != [TOKEN] or line not in shown_commands(win, pane):
            check("A11", False, f"{case}: the script noted {lines()}, the server names {shown_commands(win, pane)}")
            return
        try:
            to_shell(win, pane, f"{line}\r".encode())
            problems.append(f"{case}: the masked command and Enter were taken")
        except Fail as refusal:
            if "masked_command" not in str(refusal):
                problems.append(f"{case}: refused with {refusal}, want the code masked_command")
        time.sleep(2)
        if lines()[before:] != [TOKEN]:
            problems.append(f"{case}: the stars ran, the script noted {lines()[before:]}")
    count = len(lines())
    for byte in f"sh ~/{masked}\r".encode():
        to_shell(win, pane, bytes([byte]))
    if not wait_for(lambda: len(lines()) == count + 1, RUN_SECONDS):
        problems.append(f"typed byte by byte the command did not run: the script noted {lines()}")
    check("A11", not problems, "; ".join(problems))


def secret_known_later(keyring):
    def step(win):
        pane = ready(win)
        words, host = "plum-orchard-lantern-meadow", "127.0.0.1:9"
        typed, masked = f": {words}; echo a10-done", f": {'*' * len(words)}; echo a10-done"
        run(win, pane, typed)
        # Without this the check would pass on a command that was masked from the start.
        if typed not in shown_commands(win, pane):
            check("A10", False, f"before the words are a secret the server names {shown_commands(win, pane)}")
            return
        url = f"http://{host}/v1"
        keyring.store_key(host, url, words)
        model = {"name": "gate-model", "kind": "local", "server": "lmstudio", "protocol": "openai", "url": url}
        win.owner.call(4, "ai_models_set", ai_models=[{**model, "model": "gate"}], ai_default="gate-model")
        run(win, pane, "echo a10-next")
        problems = []
        if not wait_for(lambda: masked in shown_commands(win, pane), RUN_SECONDS):
            problems.append(f"the server names {shown_commands(win, pane)}, want {masked!r} among them")
        hover(win, pane, "a10-done")
        if wait_for(lambda: "Copy command" in action_controls(win), HOVER_SECONDS):
            click_action(win, "Copy command")
            time.sleep(0.5)
            got = read_clipboard(win, pane)
            if got != masked:
                problems.append(f"Copy command: clipboard {got!r} (want {masked!r})")
        else:
            problems.append("no 'Copy command' action on hover")
        check("A10", not problems, "; ".join(problems))

    return step


def run_again(win):
    pane = ready(win)
    command = "echo a4-$((20+3))"
    run(win, pane, command)
    count = len(blocks(win, pane))
    hover(win, pane, "a4-23")
    if not wait_for(lambda: "Run again" in action_controls(win), HOVER_SECONDS):
        check("A4", False, "no 'Run again' action on hover")
        return
    click_action(win, "Run again")
    wait_for(
        lambda: any(b.get("complete") for b in blocks(win, pane)[count:]), RUN_SECONDS
    )
    time.sleep(0.5)
    new = blocks(win, pane)[count:]
    ok = (
        len(new) == 1
        and new[0].get("command") == command
        and (new[0].get("output") or "").strip() == "a4-23"
        and len(win.panes()) == 1
    )
    check(
        "A4",
        ok,
        f"new blocks {[(b.get('command'), (b.get('output') or '').strip()) for b in new]} "
        f"(want one: {command!r} printing a4-23); panes {len(win.panes())} (want 1)",
    )


POST_AI_PROBLEMS = []


def ask_agent_gate(post_ai):
    def step(win):
        pane = ready(win)
        run(win, pane, "echo a5-block")
        hover(win, pane, "a5-block")
        wait_for(lambda: action_controls(win), HOVER_SECONDS)
        found = action_controls(win)
        if not found:
            POST_AI_PROBLEMS.append(
                f"{'Post-AI' if post_ai else 'normal'} window: no actions show on hover"
            )
        elif post_ai and "Ask agent" in found:
            POST_AI_PROBLEMS.append("in Post-AI mode Ask agent shows")
        elif not post_ai and "Ask agent" not in found:
            POST_AI_PROBLEMS.append(
                f"with Agent access off and Post-AI off, no Ask agent (actions {in_order(found)})"
            )

    return step


def ask_agent_send(win):
    pane = ready(win)
    run(win, pane, "printf 'a6-payload-text\\n'")
    before = {t.get("task_id") for t in tasks(win, pane)}
    hover(win, pane, "a6-payload-text")
    if not wait_for(lambda: "Ask agent" in action_controls(win), LIVE_SECONDS):
        check(
            "A6",
            False,
            f"no Ask agent on hover (actions {in_order(action_controls(win))})",
        )
        return
    click_action(win, "Ask agent")
    wait_for(
        lambda: len({t.get("task_id") for t in tasks(win, pane)} - before) >= 1,
        LIVE_SECONDS,
    )
    time.sleep(0.5)
    new = [t for t in tasks(win, pane) if t.get("task_id") not in before]
    if len(new) != 1:
        check("A6", False, f"{len(new)} new tasks on the pane (want 1)")
        return
    task = win.owner.call(2, "task_get", tab_id=pane, task_id=new[0]["task_id"])
    task = task.get("task", task)
    # task_get merges the payload into the task as {"encoding": "base64", "data": ..., "bytes": N}
    # (boltty-core actions.rs, payload() and task_value()).
    try:
        text = base64.b64decode(task.get("data") or "", validate=True).decode()
    except (ValueError, TypeError):
        text = repr(task.get("data"))
    if task.get("encoding") != "base64":
        text = f"<encoding {task.get('encoding')!r}> {text}"
    label = task.get("label", new[0].get("label"))
    check(
        "A6",
        text.rstrip() == "a6-payload-text" and label == ASK_LABEL,
        f"the task's payload is {text!r} (want 'a6-payload-text'), its label {label!r} (want {ASK_LABEL!r})",
    )


def keyboard(win):
    pane = ready(win)
    run(win, pane, "echo a7-keys")
    problems = []
    click_output(win, 0)
    win.key("ctrl+shift+F6")

    def focused():
        line = win.screen("main-window") or {}
        ident = line.get("focus")
        found = {c.get("id"): label for label, c in action_controls(win).items()}
        return found.get(ident) if line.get("keyboard") else None

    if not wait_for(lambda: focused(), LIVE_SECONDS):
        check(
            "A7",
            False,
            f"Ctrl+Shift+F6 gave no action the keyboard focus (actions {sorted(action_controls(win))})",
        )
        return
    order = in_order(action_controls(win))
    first = focused()
    win.key("Right")
    time.sleep(0.3)
    if (
        order.index(first) + 1 < len(order)
        and focused() != order[order.index(first) + 1]
    ):
        problems.append(
            f"Right moved the focus from {first!r} to {focused()!r} (want {order[order.index(first) + 1]!r})"
        )
    for _ in range(len(order) + 1):
        if focused() == "Copy command":
            break
        win.key("Right")
        time.sleep(0.2)
    if focused() != "Copy command":
        problems.append(
            f"Copy command could not be reached with Right (focus {focused()!r})"
        )
    else:
        win.key("Return")
        time.sleep(0.5)
        win.key("Escape")
        if not wait_for(lambda: not action_controls(win), LIVE_SECONDS):
            problems.append("Escape did not hide the actions")
        got = read_clipboard(win, pane)
        if (got or "").rstrip("\n") != "echo a7-keys":
            problems.append(
                f"Enter on Copy command put {got!r} on the clipboard (want 'echo a7-keys')"
            )
    check("A7", not problems, "; ".join(problems))


# ---------------------------------------------------------------- the windows


def config_writer(style="quiet", post_ai=False):
    def write(folder):
        folder.mkdir(parents=True, exist_ok=True)
        path = folder / "config.xml"
        path.write_text(
            '<?xml version="1.0"?>\n<boltty version="1">\n'
            "  <new_window_panes>1</new_window_panes>\n"
            "  <restore_layout>false</restore_layout>\n"
            "  <tools_panel>off</tools_panel>\n"
            "  <command_input>editor</command_input>\n"
            "  <cursor_blink>off</cursor_blink>\n"
            "  <animations>false</animations>\n"
            f"  <block_style>{style}</block_style>\n"
            f"  <post_ai>{'true' if post_ai else 'false'}</post_ai>\n"
            "</boltty>\n",
            encoding="utf-8",
        )
        return path

    return write


def run_window(number, step, config, environment=None):
    work = Path(tempfile.mkdtemp(prefix="boltty-block-actions-"))
    try:
        try:
            win = SideWindow(
                work,
                APP,
                {},
                fault=FAULT,
                extra_env={"SHELL": "/bin/bash", "PATH": FIXED_PATH, **(environment or {})},
                keep=KEEP,
                config_file=config,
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
    if unknown := [number for number in ONLY if number not in NAMES]:
        print(f"no such check: {', '.join(unknown)}; the checks are {', '.join(NAMES)}", file=sys.stderr)
        return 2
    steps = (
        ("A1", hover_quiet, config_writer("quiet")),
        ("A2", hover_cards, config_writer("cards")),
        ("A3", copy_masked, config_writer()),
        ("A4", run_again, config_writer()),
        ("A6", ask_agent_send, config_writer()),
        ("A7", keyboard, config_writer()),
        ("A8", sticky_masked, config_writer()),
        ("A9", run_again_as_typed, config_writer()),
        ("A11", stars_never_run, config_writer()),
    )
    for number, step, config in steps:
        if not ONLY or number in ONLY:
            run_window(number, step, config)
    if not ONLY or "A5" in ONLY:
        run_window("A5", ask_agent_gate(False), config_writer())
        run_window("A5", ask_agent_gate(True), config_writer(post_ai=True))
        if "A5" not in results:
            check("A5", not POST_AI_PROBLEMS, "; ".join(POST_AI_PROBLEMS))
    if not ONLY or "A10" in ONLY:
        with tempfile.TemporaryDirectory(prefix="ba-") as folder:
            keyring = Keyring(Path(folder) / "keyring", "open")
            try:
                bus = {"DBUS_SESSION_BUS_ADDRESS": keyring.address}
                run_window("A10", secret_known_later(keyring), config_writer(), bus)
            finally:
                keyring.close()
    wanted = [n for n in NAMES if not ONLY or n in ONLY]
    passed = all(results.get(n) for n in wanted)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
