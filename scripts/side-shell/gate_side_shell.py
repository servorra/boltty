#!/usr/bin/env python3
"""Gate for Boltty's side shell: commands in a shell of the pane's own, behind a coding agent or any other program.

Usage:
    gate_side_shell.py [--app PATH] [--only ID1,ID2] [--fault NAME] [--keep]

Checks (exact expected results fixed before the run):
  SS1  toggle-and-focus       Ctrl+Shift+S does nothing on a plain shell pane; in an agent pane it opens and focuses
                              the side-shell bar, Esc returns focus to the agent while keeping the bar open,
                              Ctrl+Shift+S refocuses, and a second Ctrl+Shift+S hides it. Ctrl+Shift+D splits right
                              and never folds the drawer; closing that split returns focus to the agent pane.
  SS2  separate-shell-blocks  Two commands run in the side shell (one ok, one exit 7) in the agent's folder produce
                              2 blocks (second marked failed with exit 7) while the agent terminal receives 0 bytes.
  SS3  drawer-fold-and-height Fold button collapses the drawer into a 30 px folded bar showing block count and exit 7;
                              clicking the folded bar reopens it; open drawer never overlaps agent-strip and leaves
                              at least 3 terminal rows for the agent.
  SS4  running-and-sigint     Running sleep 30 shows a running block with Stop; Ctrl+C interrupts only the side shell
                              (exit 130) while the agent PID stays alive and receives 0 bytes.
  SS5  hide-while-running     Ctrl+Shift+S while sleep 30 runs hides the bar while keeping sleep alive and marking the
                              strip Shell button as running; Ctrl+Shift+W asks before closing, Enter keeps it alive.
  SS6  sudo-password-secret   Echo-off fake-sudo enters secret mode with empty password field (0 chars, 0 dots) and
                              "Hidden · not logged · not sent"; Send to agent disabled; after Enter, fake-sudo receives
                              the password and exits 0 while the password appears 0 times in control record, blocks,
                              agent terminal, state/log files, and history SQLite.
  SS7  logging-off-and-masked Per-pane logging switch starts off (0 log files written); toggling on writes mode 0600
                              log with secrets replaced by stars (8 or more '*'); toggling off stops logging.
  SS8  agent-isolation-api    Agent socket API (v4 screen, list_tabs) never sees side-shell output or lists the side
                              shell as a tab.
  SS9  send-to-agent-paste    Clicking Send to agent on a failed block pastes exactly one bracketed paste
                              (ESC[200~...ESC[201~) containing command, exit 7, and masked output, with 0 trailing
                              bytes (no Enter).
  SS10 send-held-on-question  Send to agent is disabled and sends 0 bytes while an agent permission question bar is
                              open or when bracketed paste is off in the agent terminal.
  SS11 folder-sync-chip       When the agent changes folder, pwd in the side shell still reports the original folder
                              and a Sync folder chip appears; clicking it moves the side shell to the agent's folder
                              and pwd reports the new folder.
  SS12 agent-exits-stays      When the agent exits, the pane returns to its shell and side-shell-folded stays visible
                              until Dismiss is clicked.
  SS13 acp-blocks-view        In ACP Blocks view, Send to agent places block text in the prompt box without sending a
                              session/prompt RPC to the agent.
  SS14 post-ai-off            With post_ai = true (AI features off): at a bare shell prompt Ctrl+Shift+S opens no
                              side-shell-bar; over a running program that is not an agent (paste_target.py) it opens
                              and focuses the bar, a side command runs as a block, the block's button reads "Paste into
                              pane", and no control anywhere reads "Send to agent".
  SS15 non-agent-paste        A full-screen program that is not an agent (paste_target.py: alternate screen, raw mode,
                              bracketed paste on, logs every byte it reads, echoes nothing) runs in a plain pane:
                              Ctrl+Shift+S opens and focuses the bar; `sh -c 'echo PANE-OUT-66; echo Bearer <token>;
                              exit 4'` runs as a block marked failed with exit 4 while the program receives 0 bytes;
                              the block's button reads "Paste into pane" and no control reads "Send to agent"; clicking
                              it delivers exactly one bracketed paste (one ESC[200~ at the start, ESC[201~ at the very
                              end, 0 bytes after it) whose payload holds the command, "exit 4", PANE-OUT-66 and the
                              token masked (8 or more '*', the raw token 0 times); the program's screen (owner screen
                              op, v4) is the same before and after the click.
  SS16 bare-prompt            In a plain pane at its shell prompt, Ctrl+Shift+S opens no side-shell-bar (0 landmarks
                              shown 0.5 s later) and the keys typed next reach the shell: `echo ss16-$((2*8))` then
                              Enter prints ss16-16 in the pane's text within 3 s.
  SS17 folder-home-short      With the side shell open in the agent's folder (under the window's HOME), within 2.5 s
                              the side-shell-bar landmark's text, the folder as the bar draws it, is exactly "~"
                              followed by the folder's path below HOME (the pane chip's form) and holds no HOME path.

Planted faults (BOLTTY_CONTROL_FAULT):
  side-shell-missing, side-shell-steals-split, side-shell-runs-in-agent, side-shell-fold-broken,
  side-shell-sigint-hits-agent, side-shell-hide-kills, side-shell-password-leaks, side-shell-log-on-by-default,
  side-shell-log-unmasked, side-shell-visible-to-agent-api, side-shell-send-presses-enter, side-shell-send-unmasked,
  side-shell-send-during-question, side-shell-auto-cd, side-shell-closes-on-agent-exit, side-shell-acp-submits,
  side-shell-agent-only (Ctrl+Shift+S does nothing without an agent: SS15, SS14), side-shell-paste-presses-enter
  (the non-agent paste ends with Enter: SS15), side-shell-label-says-agent (the non-agent button reads "Send to
  agent": SS15, SS14), side-shell-opens-at-prompt (Ctrl+Shift+S opens the bar at a bare shell prompt: SS16, SS1),
  side-folder-full-path (the bar prints the folder in full: SS17).
  A run with --fault ends with "fault run: failed checks [...]".
"""

import argparse
import base64
import json
import os
import shutil
import sqlite3
import stat
import sys
import time
from pathlib import Path
from xml.sax.saxutils import escape

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE.parent / "side-tabs"))
sys.path.insert(0, str(HERE.parent / "window-chrome"))
sys.path.insert(0, str(HERE.parent / "agent-view"))

from agent_kit import AgentWindow, fake_log
from chrome_harness import Conn, Fail, until
from gate_work import work_folder
from side_window import SideWindow

PROBE_SCRIPT = HERE / "side_shell_probe_agent.py"
TARGET_SCRIPT = HERE / "paste_target.py"
FAKE_SUDO_SCRIPT = HERE / "fake_sudo.py"
TOOL_NAME = "Probe agent"
QUESTION = "Run cargo test?"
FOLDED_HEIGHT = 30
SECRET_PW = "SUPER-SECRET-PW-99182"
RAW_TOKEN = "ghp_1234567890abcdef1234567890abcdef1234"
SHORT_WAIT = 2.5

NAMES = {
    "SS1": "toggle-and-focus",
    "SS2": "separate-shell-blocks",
    "SS3": "drawer-fold-and-height",
    "SS4": "running-and-sigint",
    "SS5": "hide-while-running",
    "SS6": "sudo-password-secret",
    "SS7": "logging-off-and-masked",
    "SS8": "agent-isolation-api",
    "SS9": "send-to-agent-paste",
    "SS10": "send-held-on-question",
    "SS11": "folder-sync-chip",
    "SS12": "agent-exits-stays",
    "SS13": "acp-blocks-view",
    "SS14": "post-ai-off",
    "SS15": "non-agent-paste",
    "SS16": "bare-prompt",
    "SS17": "folder-home-short",
}

FAULTS = (
    "side-shell-missing",
    "side-shell-steals-split",
    "side-shell-runs-in-agent",
    "side-shell-fold-broken",
    "side-shell-sigint-hits-agent",
    "side-shell-hide-kills",
    "side-shell-password-leaks",
    "side-shell-log-on-by-default",
    "side-shell-log-unmasked",
    "side-shell-visible-to-agent-api",
    "side-shell-send-presses-enter",
    "side-shell-send-unmasked",
    "side-shell-send-during-question",
    "side-shell-auto-cd",
    "side-shell-closes-on-agent-exit",
    "side-shell-acp-submits",
    "side-shell-agent-only",
    "side-shell-paste-presses-enter",
    "side-shell-label-says-agent",
    "side-shell-opens-at-prompt",
    "side-folder-full-path",
)
PASTE_LABEL = "Paste into pane"
AGENT_LABEL = "Send to agent"


def shown(box) -> bool:
    return bool(box) and len(box) == 4 and box[2] > 0 and box[3] > 0


def wait_for(predicate, seconds: float = SHORT_WAIT, step: float = 0.08):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        val = predicate()
        if val:
            return val
        time.sleep(step)
    return predicate()


def latest_landmarks(win, name: str, pane: str | None = None) -> dict:
    """Latest landmark per (pane, index) when pane is None, or per index for one pane."""
    latest = {}
    for line in win.records():
        if line.get("record") != "landmark" or line.get("name") != name:
            continue
        if pane is not None and line.get("pane") is not None and line.get("pane") != pane:
            continue
        key = line.get("index", 0)
        latest[key] = line
    return latest


def landmark(win, name: str, index: int = 0, pane: str | None = None):
    line = latest_landmarks(win, name, pane=pane).get(index)
    return line if line and shown(line.get("box")) else None


def landmarks_shown(win, name: str, pane: str | None = None) -> dict:
    return {i: line for i, line in latest_landmarks(win, name, pane=pane).items() if shown(line.get("box"))}


def first_shown(win, name: str, pane: str | None = None):
    found = landmarks_shown(win, name, pane=pane)
    return next(iter(found.values())) if found else None


def find_control(
    win,
    *,
    group: str | None = None,
    kind: str | None = None,
    label: str | None = None,
    prefix: str | None = None,
):
    for ctrl in win.controls():
        if group is not None and ctrl.get("group") != group:
            continue
        if kind is not None and ctrl.get("kind") != kind:
            continue
        lbl = ctrl.get("label") or ""
        if label is not None and lbl != label:
            continue
        if prefix is not None and not lbl.startswith(prefix):
            continue
        if shown(ctrl.get("box")):
            return ctrl
    return None


def overlap(a, b) -> bool:
    ax, ay, aw, ah = a
    bx, by, bw, bh = b
    return ax < bx + bw and ax + aw > bx and ay < by + bh and ay + ah > by


def inside(inner, outer) -> bool:
    x, y, w, h = inner
    ox, oy, ow, oh = outer
    return x >= ox and y >= oy and x + w <= ox + ow and y + h <= oy + oh


class ProbeFiles:
    """Files shared with side_shell_probe_agent.py inside the window's HOME."""

    def __init__(self, win):
        self.home = win.work / "home"

    def ready(self):
        path = self.home / "probe-ready"
        return json.loads(path.read_text(encoding="utf-8")) if path.exists() else None

    def got_bytes(self) -> bytes:
        path = self.home / "probe-got"
        return path.read_bytes() if path.exists() else b""

    def clear_got(self) -> None:
        path = self.home / "probe-got"
        if path.exists():
            path.write_bytes(b"")

    def ask(self, ident: str, hook_argv: list[str], pane: str, timeout: int = 20) -> None:
        argv = [*hook_argv, "ask", "--pane", pane, "--text", QUESTION, "--options", "yes,no", "--timeout", str(timeout)]
        tmp = self.home / "probe-ask.json.tmp"
        tmp.write_text(json.dumps({"id": ident, "argv": argv, "limit": timeout + 5}), encoding="utf-8")
        tmp.rename(self.home / "probe-ask.json")

    def reply(self, ident: str):
        path = self.home / f"probe-reply-{ident}.json"
        return json.loads(path.read_text(encoding="utf-8")) if path.exists() else None

    def set_bp(self, enabled: bool) -> None:
        (self.home / "probe-bp").write_text("on" if enabled else "off", encoding="utf-8")

    def chdir(self, folder: Path) -> None:
        (self.home / "probe-cd").write_text(str(folder), encoding="utf-8")

    def quit(self) -> None:
        (self.home / "probe-quit").write_text("", encoding="utf-8")


def install_fixtures(home: Path) -> None:
    bin_dir = home / "bin"
    bin_dir.mkdir(parents=True, exist_ok=True)
    probe_dst = bin_dir / "probe-agent"
    shutil.copy2(PROBE_SCRIPT, probe_dst)
    probe_dst.chmod(0o755)
    sudo_dst = bin_dir / "fake-sudo"
    shutil.copy2(FAKE_SUDO_SCRIPT, sudo_dst)
    sudo_dst.chmod(0o755)
    target_dst = bin_dir / "paste-target"
    shutil.copy2(TARGET_SCRIPT, target_dst)
    target_dst.chmod(0o755)


def make_config(post_ai: bool = False):
    def write(work: Path) -> Path:
        work.mkdir(parents=True, exist_ok=True)
        home = work / "home"
        install_fixtures(home)
        cmd = escape(f"/usr/bin/python3 {home / 'bin' / 'probe-agent'}")
        path = work / "config.xml"
        path.write_text(
            '<?xml version="1.0"?>\n<boltty version="1">\n'
            "  <new_window_panes>1</new_window_panes>\n"
            "  <restore_layout>false</restore_layout>\n"
            "  <tools_panel>off</tools_panel>\n"
            "  <command_input>editor</command_input>\n"
            "  <cursor_blink>off</cursor_blink>\n"
            "  <animations>false</animations>\n"
            f"  <post_ai>{'true' if post_ai else 'false'}</post_ai>\n"
            "  <agents>\n"
            f"    <agent><name>{TOOL_NAME}</name><command>{cmd}</command></agent>\n"
            "  </agents>\n"
            "</boltty>\n",
            encoding="utf-8",
        )
        return path

    return write


def open_window(
    work: Path,
    app: Path,
    fault: str | None,
    keep: bool,
    post_ai: bool = False,
    extra_env: dict | None = None,
):
    env = {
        "SHELL": "/bin/bash",
        "PATH": f"{work / 'home' / 'bin'}:/usr/bin:/bin",
        **(extra_env or {}),
    }
    win = SideWindow(
        work,
        app,
        {},
        fault=fault,
        extra_env=env,
        keep=keep,
        config_file=make_config(post_ai=post_ai),
    )
    until(lambda: win.screen("main-window"), "the window draws", 20)
    time.sleep(0.8)
    return win


def start_probe_agent(win) -> tuple[str, ProbeFiles]:
    before = list(win.panes())
    win.key("ctrl+shift+g")
    if not wait_for(lambda: (win.screen("agent-picker") or {}).get("controls"), 4):
        raise Fail("Ctrl+Shift+G did not open agent-picker")
    win.key("Return")
    if not wait_for(lambda: len(win.panes()) == len(before) + 1, 10):
        raise Fail(f"Enter in picker opened no pane (panes {win.panes()})")
    new_pane = next(p for p in win.panes() if p not in before)
    probe = ProbeFiles(win)
    if not wait_for(probe.ready, 10):
        raise Fail("probe agent did not become ready within 10 s")
    return new_pane, probe


def agent_pane_landmark(win) -> tuple[int, dict] | None:
    """Returns (index, line) for the `pane` landmark whose box holds the shown `agent-strip`."""
    strip = first_shown(win, "agent-strip")
    if not strip:
        return None
    for idx, line in landmarks_shown(win, "pane").items():
        if inside(strip["box"], line["box"]):
            return idx, line
    return None


def focus_pane(win, pane_id: str) -> None:
    bar = landmark(win, "side-shell-bar", pane=pane_id)
    if bar and bar.get("focused") is True:
        return
    found = wait_for(lambda: agent_pane_landmark(win), 2.0)
    if not found:
        raise Fail("agent pane landmark (containing agent-strip) not found")
    idx, line = found
    if line.get("focused") is True:
        return
    strip = first_shown(win, "agent-strip")
    px, py, pw, ph = line["box"]
    top = strip["box"][1] + strip["box"][3] if strip else py
    body_h = max(10, (py + ph) - top)
    win.click_box([px, top, pw, body_h])
    ok = wait_for(
        lambda: (p := landmark(win, "pane", idx)) is not None and p.get("focused") is True,
        2.0,
    )
    if not ok:
        latest = landmark(win, "pane", idx)
        if latest is None or "focused" not in latest:
            raise Fail("pane landmark has no 'focused' field")
        raise Fail(f"clicking agent pane {idx} did not set focused=True (got {latest.get('focused')!r})")


def ensure_side_shell_open(win, pane_id: str) -> None:
    focus_pane(win, pane_id)
    bar = landmark(win, "side-shell-bar", pane=pane_id)
    if bar and bar.get("focused") is True:
        return
    win.key("ctrl+shift+s")
    if not wait_for(
        lambda: (b := landmark(win, "side-shell-bar", pane=pane_id)) and b.get("focused") is True,
        SHORT_WAIT,
    ):
        raise Fail("Ctrl+Shift+S did not open and focus side-shell-bar on agent pane")


def run_side_cmd(win, pane_id: str, command: str) -> None:
    ensure_side_shell_open(win, pane_id)
    win.type(command)
    win.key("Return")


def check_ss1(win) -> tuple[bool, str, str | None]:
    win.key("ctrl+shift+s")
    time.sleep(0.4)
    if landmark(win, "side-shell-bar"):
        return False, "side-shell-bar opened on a plain shell pane", None
    agent_pane, _ = start_probe_agent(win)
    win.key("ctrl+shift+s")
    bar = wait_for(lambda: landmark(win, "side-shell-bar", pane=agent_pane), SHORT_WAIT)
    if not bar:
        return False, "Ctrl+Shift+S did not open side-shell-bar in agent pane", agent_pane
    if bar.get("focused") is not True:
        return False, f"expected side-shell-bar focused=True, got {bar.get('focused')!r}", agent_pane
    win.key("Escape")
    if not wait_for(
        lambda: (b := landmark(win, "side-shell-bar", pane=agent_pane)) and b.get("focused") is False,
        SHORT_WAIT,
    ):
        return False, "Esc did not return focus to agent while keeping side-shell-bar open", agent_pane
    win.key("ctrl+shift+s")
    if not wait_for(
        lambda: (b := landmark(win, "side-shell-bar", pane=agent_pane)) and b.get("focused") is True,
        SHORT_WAIT,
    ):
        return False, "Ctrl+Shift+S did not refocus side-shell-bar", agent_pane
    panes_before = len(win.panes())
    win.key("ctrl+shift+d")
    if not wait_for(lambda: len(win.panes()) == panes_before + 1, 4):
        return False, "Ctrl+Shift+D did not split right (must not be taken by side shell)", agent_pane
    if landmark(win, "side-shell-folded", pane=agent_pane):
        return False, "Ctrl+Shift+D folded the side-shell drawer instead of splitting", agent_pane
    # Close the extra split created by Ctrl+Shift+D and wait for the window record to settle before refocusing.
    win.key("ctrl+shift+w")
    wait_for(lambda: len(win.panes()) == panes_before, 4)
    wait_for(lambda: len(landmarks_shown(win, "pane")) == panes_before, 3)
    focus_pane(win, agent_pane)
    return True, "", agent_pane


def check_ss2(win, agent_pane: str, probe: ProbeFiles) -> tuple[bool, str]:
    probe.clear_got()
    run_side_cmd(win, agent_pane, "pwd && echo SS-OK-1")
    if not wait_for(lambda: (b := landmark(win, "side-shell-block", 0, pane=agent_pane)) and not b.get("running"), 5):
        return False, "first side-shell block did not finish"
    run_side_cmd(win, agent_pane, "sh -c 'echo SS-FAIL-2; exit 7'")
    if not wait_for(lambda: (b := landmark(win, "side-shell-block", 1, pane=agent_pane)) and not b.get("running"), 5):
        return False, "second side-shell block did not finish"
    b0 = landmark(win, "side-shell-block", 0, pane=agent_pane)
    b1 = landmark(win, "side-shell-block", 1, pane=agent_pane)
    if not b0 or "SS-OK-1" not in (b0.get("text") or "") or b0.get("failed"):
        return False, f"block 0 unexpected: {b0}"
    if not b1 or "SS-FAIL-2" not in (b1.get("text") or "") or b1.get("exit_code") != 7 or not b1.get("failed"):
        return False, f"block 1 unexpected: {b1}"
    got = probe.got_bytes()
    if got:
        return False, f"agent terminal received {len(got)} bytes ({got[:40]!r}), want 0"
    return True, ""


def check_ss3(win, agent_pane: str) -> tuple[bool, str]:
    ensure_side_shell_open(win, agent_pane)
    strip = first_shown(win, "agent-strip")
    drawer = landmark(win, "side-shell-drawer", pane=agent_pane)
    if not drawer:
        return False, "side-shell-drawer is not open"
    if strip and overlap(strip["box"], drawer["box"]):
        return False, f"drawer {drawer['box']} overlaps agent-strip {strip['box']}"
    fold_btn = find_control(win, group="side-shell", kind="button", label="Fold")
    if not fold_btn:
        return False, "Fold button not found in side-shell group"
    win.click_box(fold_btn["box"])
    folded = wait_for(lambda: landmark(win, "side-shell-folded", pane=agent_pane), SHORT_WAIT)
    if not folded:
        return False, "clicking Fold did not show side-shell-folded"
    if landmark(win, "side-shell-drawer", pane=agent_pane):
        return False, "side-shell-drawer stayed visible after Fold"
    if folded["box"][3] != FOLDED_HEIGHT:
        return False, f"folded height is {folded['box'][3]}, want {FOLDED_HEIGHT}"
    txt = folded.get("text") or ""
    if "2 blocks" not in txt or "exit 7" not in txt:
        return False, f"folded text {txt!r} missing '2 blocks' or 'exit 7'"
    win.click_box(folded["box"])
    if not wait_for(lambda: landmark(win, "side-shell-drawer", pane=agent_pane), SHORT_WAIT):
        return False, "clicking folded bar did not reopen side-shell-drawer"
    return True, ""


def check_ss4(win, agent_pane: str, probe: ProbeFiles) -> tuple[bool, str]:
    info = probe.ready()
    agent_pid = info["pid"]
    probe.clear_got()
    run_side_cmd(win, agent_pane, "sleep 30")
    if not wait_for(lambda: find_control(win, group="side-shell-block", kind="button", label="Stop"), 4):
        return False, "Stop button did not appear for running side-shell command"
    win.key("ctrl+c")
    if not wait_for(lambda: not find_control(win, group="side-shell-block", kind="button", label="Stop"), 4):
        return False, "Ctrl+C did not stop running side-shell command"
    try:
        os.kill(agent_pid, 0)
    except OSError:
        return False, f"agent PID {agent_pid} died after Ctrl+C in side shell"
    if probe.got_bytes():
        return False, f"agent terminal received bytes after Ctrl+C: {probe.got_bytes()!r}"
    return True, ""


def check_ss5(win, agent_pane: str) -> tuple[bool, str]:
    run_side_cmd(win, agent_pane, "sleep 30")
    if not wait_for(lambda: find_control(win, group="side-shell-block", kind="button", label="Stop"), 4):
        return False, "sleep 30 did not start in side shell"
    win.key("ctrl+shift+s")
    if not wait_for(lambda: not landmark(win, "side-shell-bar", pane=agent_pane), SHORT_WAIT):
        return False, "Ctrl+Shift+S did not hide side-shell-bar while command ran"
    shell_btn = find_control(win, group="agent-strip", kind="button", prefix="Shell")
    if not shell_btn or ("running" not in (shell_btn.get("label") or "").lower() and not shell_btn.get("running")):
        return False, f"strip Shell button missing running state: {shell_btn}"
    win.key("ctrl+shift+w")
    if not wait_for(
        lambda: landmark(win, "close-question")
        or find_control(win, group="close-question", kind="button", label="Keep it"),
        3,
    ):
        return False, "Ctrl+Shift+W did not open close-question for running side-shell command"
    win.key("Return")
    if not wait_for(lambda: not landmark(win, "close-question"), 3):
        return False, "Enter did not dismiss close-question"
    win.key("ctrl+shift+s")
    if not wait_for(lambda: find_control(win, group="side-shell-block", kind="button", label="Stop"), SHORT_WAIT):
        return False, "running side-shell command did not survive hide and cancel-close"
    win.key("ctrl+c")
    wait_for(lambda: not find_control(win, group="side-shell-block", kind="button", label="Stop"), 3)
    return True, ""


def scan_dir_for_secret(root: Path, secret: str) -> list[str]:
    hits = []
    if not root.exists():
        return hits
    for path in root.rglob("*"):
        if not path.is_file():
            continue
        try:
            data = path.read_bytes()
        except OSError:
            continue
        if secret.encode() in data:
            hits.append(str(path))
    return hits


def check_ss6(win, agent_pane: str, probe: ProbeFiles, sudo_out: Path) -> tuple[bool, str]:
    ensure_side_shell_open(win, agent_pane)
    log_sw = find_control(win, group="side-shell", kind="switch", prefix="Log")
    if log_sw and not log_sw.get("checked"):
        win.click_box(log_sw["box"])
        time.sleep(0.2)
    probe.clear_got()
    sudo_out.unlink(missing_ok=True)
    run_side_cmd(win, agent_pane, "fake-sudo")
    sec = wait_for(lambda: landmark(win, "side-shell-secret", pane=agent_pane), 4)
    if not sec:
        return False, "side-shell-secret landmark did not appear on echo-off prompt"
    if "Hidden" not in (sec.get("text") or "") or "not logged" not in (sec.get("text") or ""):
        return False, f"secret badge text unexpected: {sec.get('text')!r}"
    win.type(SECRET_PW)
    time.sleep(0.25)
    field = landmark(win, "side-shell-secret-input", pane=agent_pane)
    if field is not None and (field.get("text") or "") != "":
        return False, f"secret input field leaked text/dots while typing: {field.get('text')!r}"
    send_btn = find_control(win, group="side-shell-block", kind="button", label="Send to agent")
    if send_btn and not send_btn.get("disabled"):
        return False, "Send to agent was enabled during password prompt"
    win.key("Return")
    if not wait_for(sudo_out.exists, 4):
        return False, "fake-sudo did not receive password after Enter"
    if sudo_out.read_text(encoding="utf-8") != SECRET_PW:
        return False, "fake-sudo received wrong password"
    if SECRET_PW in win.record_path.read_text(encoding="utf-8", errors="ignore"):
        return False, "password appeared in BOLTTY_CONTROL_RECORD"
    if SECRET_PW.encode() in probe.got_bytes():
        return False, "password appeared in agent terminal"
    state_dir = win.work / "state" / "boltty"
    leaks = scan_dir_for_secret(state_dir, SECRET_PW)
    if leaks:
        return False, f"password leaked into state/log files: {leaks}"
    for db in state_dir.rglob("*.sqlite*"):
        try:
            con = sqlite3.connect(f"file:{db}?mode=ro", uri=True)
            rows = [
                r
                for (t,) in con.execute("SELECT name FROM sqlite_master WHERE type='table'")
                for r in con.execute(f'SELECT * FROM "{t}"')
            ]
            con.close()
            if SECRET_PW in repr(rows):
                return False, f"password leaked into SQLite DB {db}"
        except sqlite3.Error:
            continue
    return True, ""


def check_ss7(work: Path, app: Path, fault: str | None, keep: bool) -> tuple[bool, str]:
    win = open_window(work / "ss7", app, fault, keep)
    probe = None
    try:
        agent_pane, probe = start_probe_agent(win)
        ensure_side_shell_open(win, agent_pane)
        log_sw = find_control(win, group="side-shell", kind="switch", prefix="Log")
        if not log_sw:
            return False, "per-pane Log switch not found"
        if log_sw.get("checked") is not False:
            return False, f"per-pane Log switch must start off, got checked={log_sw.get('checked')!r}"
        log_dir = win.work / "state" / "boltty" / "side-shell"
        run_side_cmd(win, agent_pane, f"echo TOKEN={RAW_TOKEN}")
        time.sleep(0.6)
        if log_dir.exists() and list(log_dir.glob("*.log")):
            return False, "log file created while per-pane logging was off"
        win.click_box(log_sw["box"])
        if not wait_for(
            lambda: (c := find_control(win, group="side-shell", kind="switch", prefix="Log")) and c.get("checked"),
            SHORT_WAIT,
        ):
            return False, "clicking Log switch did not turn logging on"
        run_side_cmd(win, agent_pane, f"echo SECRET={RAW_TOKEN}")
        log_files = wait_for(lambda: list(log_dir.glob("*.log")) if log_dir.exists() else [], 4)
        if not log_files:
            return False, "no side-shell log file written after toggling logging on"
        if stat.S_IMODE(log_dir.stat().st_mode) != 0o700:
            return False, f"log dir mode is {oct(stat.S_IMODE(log_dir.stat().st_mode))}, want 0o700"
        lf = log_files[0]
        if stat.S_IMODE(lf.stat().st_mode) != 0o600:
            return False, f"log file mode is {oct(stat.S_IMODE(lf.stat().st_mode))}, want 0o600"
        text = lf.read_text(encoding="utf-8", errors="ignore")
        if RAW_TOKEN in text:
            return False, "raw secret token appeared unmasked in side-shell log"
        if "*" * 8 not in text:
            return False, "expected masked stars (8+ '*') in side-shell log"
        log_sw = find_control(win, group="side-shell", kind="switch", prefix="Log")
        win.click_box(log_sw["box"])
        time.sleep(0.2)
        run_side_cmd(win, agent_pane, "echo AFTER-OFF-99")
        time.sleep(0.5)
        if "AFTER-OFF-99" in lf.read_text(encoding="utf-8", errors="ignore"):
            return False, "command written to log after toggling logging off"
        return True, ""
    finally:
        if probe is not None:
            try:
                probe.quit()
            except OSError:
                pass
        win.close()


def check_ss8(win, agent_pane: str) -> tuple[bool, str]:
    ensure_side_shell_open(win, agent_pane)
    win.owner.call(3, "permission_set", tab_id=agent_pane, allow_agent=True)
    canary = "ISOLATION-CANARY-441"
    run_side_cmd(win, agent_pane, f"echo {canary}")
    time.sleep(0.6)
    conn = Conn(win.work / "window.sock")
    try:
        tabs_reply = conn.call(1, "list_tabs")
        screen_reply = conn.call(4, "screen", tab_id=agent_pane)
    finally:
        conn.reader.close()
        conn.stream.close()
    blob = json.dumps({"tabs": tabs_reply, "screen": screen_reply})
    if canary in blob:
        return False, "side-shell output leaked into agent API screen/tabs reply"
    return True, ""


def check_ss9(win, agent_pane: str, probe: ProbeFiles) -> tuple[bool, str]:
    ensure_side_shell_open(win, agent_pane)
    probe.clear_got()
    run_side_cmd(win, agent_pane, f"sh -c 'echo ERR-OUT-55; echo Bearer {RAW_TOKEN}; exit 7'")
    if not wait_for(
        lambda: any(
            "ERR-OUT-55" in (b.get("text") or "") and not b.get("running")
            for b in landmarks_shown(win, "side-shell-block", pane=agent_pane).values()
        ),
        5,
    ):
        return False, "failed command block did not appear in drawer"
    btns = [
        c
        for c in win.controls()
        if c.get("group") == "side-shell-block" and c.get("label") == "Send to agent" and shown(c.get("box"))
    ]
    if not btns:
        return False, "Send to agent button not found"
    win.click_box(btns[-1]["box"])
    raw = wait_for(lambda: probe.got_bytes() if probe.got_bytes() else b"", 3)
    if not raw:
        return False, "Send to agent delivered 0 bytes to agent terminal"
    if not raw.startswith(b"\x1b[200~") or not raw.endswith(b"\x1b[201~"):
        return False, f"expected one bracketed paste with no trailing Enter, got {raw!r}"
    payload = raw[len(b"\x1b[200~") : -len(b"\x1b[201~")].decode("utf-8", errors="replace")
    if "ERR-OUT-55" not in payload or "exit 7" not in payload:
        return False, f"pasted payload missing command/exit/output: {payload!r}"
    if RAW_TOKEN in payload:
        return False, "Send to agent leaked unmasked token"
    if "*" * 8 not in payload:
        return False, f"Send to agent did not mask token with stars: {payload!r}"
    return True, ""


def check_ss10(win, probe: ProbeFiles, agent_pane: str, hook_argv: list[str]) -> tuple[bool, str]:
    ensure_side_shell_open(win, agent_pane)
    probe.clear_got()
    probe.ask("q1", hook_argv, agent_pane, timeout=15)
    if not wait_for(lambda: landmark(win, "agent-question"), 4):
        return False, "agent-question bar did not appear"
    btns = [
        c
        for c in win.controls()
        if c.get("group") == "side-shell-block" and c.get("label") == "Send to agent" and shown(c.get("box"))
    ]
    if not btns or not btns[-1].get("disabled"):
        return False, "Send to agent was not disabled during agent question"
    win.click_box(btns[-1]["box"])
    time.sleep(0.3)
    if probe.got_bytes() or probe.reply("q1") is not None:
        return False, "Send to agent sent bytes or answered question while held"
    yes_btn = find_control(win, group="agent-question", kind="button", label="Yes")
    if yes_btn:
        win.click_box(yes_btn["box"])
        wait_for(lambda: probe.reply("q1") is not None, 3)
    probe.set_bp(False)
    time.sleep(0.3)
    btns = [
        c
        for c in win.controls()
        if c.get("group") == "side-shell-block" and c.get("label") == "Send to agent" and shown(c.get("box"))
    ]
    if not btns or not btns[-1].get("disabled"):
        return False, "Send to agent was not disabled when bracketed paste is off"
    probe.set_bp(True)
    return True, ""


def newest_block_text(win, agent_pane: str) -> str:
    blocks = landmarks_shown(win, "side-shell-block", pane=agent_pane)
    if not blocks:
        return ""
    last = blocks[max(blocks)]
    return last.get("text") or ""


def check_ss11(win, agent_pane: str, probe: ProbeFiles) -> tuple[bool, str]:
    ensure_side_shell_open(win, agent_pane)
    orig_cwd = probe.ready()["cwd"]
    beta = win.work / "home" / "beta"
    probe.chdir(beta)
    chip = wait_for(lambda: find_control(win, group="side-shell", kind="button", label="Sync folder"), 4)
    if not chip:
        return False, "Sync folder chip did not appear after agent changed directory"
    run_side_cmd(win, agent_pane, "echo PWD-BEFORE:$(pwd)")
    # The typed line has "PWD-BEFORE:$(pwd)" in it; only the answer has a path there.
    if not wait_for(lambda: "PWD-BEFORE:/" in newest_block_text(win, agent_pane), 5):
        return False, "pwd before sync did not finish in side shell"
    before_txt = newest_block_text(win, agent_pane)
    if f"PWD-BEFORE:{orig_cwd}" not in before_txt or f"PWD-BEFORE:{beta}" in before_txt:
        return False, f"side shell did not stay in {orig_cwd} before Sync folder: {before_txt!r}"
    chip = find_control(win, group="side-shell", kind="button", label="Sync folder")
    if not chip:
        return False, "Sync folder chip disappeared before click"
    win.click_box(chip["box"])
    if not wait_for(lambda: not find_control(win, group="side-shell", kind="button", label="Sync folder"), SHORT_WAIT):
        return False, "Sync folder chip did not disappear after syncing"
    run_side_cmd(win, agent_pane, "echo PWD-AFTER:$(pwd)")
    if not wait_for(lambda: "PWD-AFTER:/" in newest_block_text(win, agent_pane), 5):
        return False, "pwd after sync did not finish in side shell"
    after_txt = newest_block_text(win, agent_pane)
    if f"PWD-AFTER:{beta}" not in after_txt:
        return False, f"side shell did not move to {beta} after Sync folder: {after_txt!r}"
    return True, ""


def check_ss17(win, agent_pane: str, probe: ProbeFiles) -> tuple[bool, str]:
    ensure_side_shell_open(win, agent_pane)
    home = (win.work / "home").resolve()
    cwd = Path(probe.ready()["cwd"]).resolve()
    if home != cwd and home not in cwd.parents:
        return False, f"setup: the agent's folder {cwd} is not under HOME {home}"
    want = "~" + str(cwd)[len(str(home)) :]

    def text() -> str:
        return str((landmark(win, "side-shell-bar", pane=agent_pane) or {}).get("text") or "")

    wait_for(lambda: text() == want, SHORT_WAIT)
    got = text()
    if got != want:
        return False, f"side-shell-bar text {got!r}, want {want!r}"
    if str(home) in got:
        return False, f"side-shell-bar text {got!r} holds the home path {home}"
    return True, ""


def check_ss12(win, agent_pane: str, probe: ProbeFiles) -> tuple[bool, str]:
    ensure_side_shell_open(win, agent_pane)
    probe.quit()
    if not wait_for(lambda: not first_shown(win, "agent-strip"), 5):
        return False, "agent-strip did not disappear after agent exited"
    folded = wait_for(lambda: landmark(win, "side-shell-folded", pane=agent_pane), SHORT_WAIT)
    if not folded:
        return False, "side-shell-folded did not remain after agent exit (D19 A)"
    dismiss = find_control(win, group="side-shell", kind="button", label="Dismiss")
    if not dismiss:
        return False, "Dismiss button not found on retained side-shell-folded strip"
    win.click_box(dismiss["box"])
    if not wait_for(lambda: not landmark(win, "side-shell-folded", pane=agent_pane), SHORT_WAIT):
        return False, "clicking Dismiss did not close retained side-shell-folded strip"
    return True, ""


def check_ss13(app: Path, fault: str | None, keep: bool) -> tuple[bool, str]:
    fake_acp = HERE.parent / "agent-view" / "fake_acp_agent.py"
    with AgentWindow(app, scenario="turn", fault=fault, keep=keep) as win:
        pane = next(iter(win.panes()))
        win.owner.call(3, "agent_tool_set", tab_id=pane, name="Fake ACP")
        argv = ["/usr/bin/python3", str(fake_acp), "--scenario", "turn", "--log", str(win.fake_log)]
        win.owner.call(4, "agent_start", tab_id=pane, argv=argv, cwd=str(win.work / "home"))
        if not wait_for(lambda: first_shown(win, "agent-strip"), 6):
            return False, "Fake ACP did not start in Blocks view"
        win.key("ctrl+shift+s")
        if not wait_for(lambda: landmark(win, "side-shell-bar", pane=pane), SHORT_WAIT):
            return False, "Ctrl+Shift+S did not open side-shell-bar in ACP Blocks view"
        win.type("echo ACP-SIDE-OK")
        win.key("Return")
        if not wait_for(
            lambda: any(
                "ACP-SIDE-OK" in (b.get("text") or "") and not b.get("running")
                for b in landmarks_shown(win, "side-shell-block", pane=pane).values()
            ),
            5,
        ):
            return False, "ACP side-shell block did not finish"
        before_prompts = len(fake_log(win).prompts())
        btns = [
            c
            for c in win.controls()
            if c.get("group") == "side-shell-block" and c.get("label") == "Send to agent" and shown(c.get("box"))
        ]
        if not btns:
            return False, "Send to agent button not found in ACP Blocks view"
        win.click_box(btns[-1]["box"])
        time.sleep(0.5)
        if len(fake_log(win).prompts()) != before_prompts:
            return False, "Send to agent submitted session/prompt to ACP agent instead of pasting only"
    return True, ""


def pane_text(win, pane: str) -> list[str]:
    lines = win.owner.call(4, "screen", tab_id=pane, history_offset=0, history_limit=1)["lines"]
    return [line if isinstance(line, str) else line.get("text", "") for line in lines]


def start_paste_target(win, pane: str) -> Path:
    """Starts paste_target.py in `pane` through its shell; returns the file it logs its input to."""
    home = win.work / "home"
    (home / "target-ready").unlink(missing_ok=True)
    win.owner.call(3, "input", tab_id=pane, data=base64.b64encode(b"paste-target\r").decode())
    if not wait_for(lambda: (home / "target-ready").exists(), 8):
        raise Fail("paste-target did not start within 8 s")
    time.sleep(0.6)
    return home / "target-got"


def labelled(win, label: str) -> list:
    return [c for c in win.controls() if c.get("label") == label and shown(c.get("box"))]


def check_ss14(work: Path, app: Path, fault: str | None, keep: bool) -> tuple[bool, str]:
    win = open_window(work / "postai", app, fault, keep, post_ai=True)
    try:
        pane = next(iter(win.panes()))
        win.key("ctrl+shift+s")
        time.sleep(0.5)
        if landmark(win, "side-shell-bar"):
            return False, "side-shell-bar opened at a bare shell prompt with post_ai true"
        start_paste_target(win, pane)
        win.key("ctrl+shift+s")
        if not wait_for(lambda: (b := landmark(win, "side-shell-bar", pane=pane)) and b.get("focused") is True,
                        SHORT_WAIT):
            return False, "Ctrl+Shift+S over a running program did not open and focus side-shell-bar with post_ai true"
        win.type("echo POSTAI-77")
        win.key("Return")
        if not wait_for(lambda: any("POSTAI-77" in (b.get("text") or "") and not b.get("running")
                                    for b in landmarks_shown(win, "side-shell-block", pane=pane).values()), 5):
            return False, "side command did not finish as a block with post_ai true"
        if not [c for c in labelled(win, PASTE_LABEL) if c.get("group") == "side-shell-block"]:
            return False, f"no {PASTE_LABEL!r} button on the block with post_ai true"
        if labelled(win, AGENT_LABEL):
            return False, f"a control reads {AGENT_LABEL!r} with post_ai true"
        return True, ""
    finally:
        (win.work / "home" / "target-quit").write_text("", encoding="utf-8")
        win.close()


def check_ss15(work: Path, app: Path, fault: str | None, keep: bool) -> tuple[bool, str]:
    win = open_window(work / "ss15", app, fault, keep)
    try:
        pane = next(iter(win.panes()))
        got = start_paste_target(win, pane)
        win.key("ctrl+shift+s")
        if not wait_for(lambda: (b := landmark(win, "side-shell-bar", pane=pane)) and b.get("focused") is True,
                        SHORT_WAIT):
            return False, "Ctrl+Shift+S over a running program that is not an agent did not open and focus the bar"
        command = f"sh -c 'echo PANE-OUT-66; echo Bearer {RAW_TOKEN}; exit 4'"
        win.type(command)
        win.key("Return")
        done = wait_for(
            lambda: next((b for b in landmarks_shown(win, "side-shell-block", pane=pane).values()
                          if "PANE-OUT-66" in (b.get("text") or "") and not b.get("running")), None),
            5,
        )
        if not done:
            return False, "the side command did not finish as a block"
        if done.get("exit_code") != 4 or not done.get("failed"):
            return False, (f"block not marked failed with exit 4: exit_code {done.get('exit_code')!r}, "
                           f"failed {done.get('failed')!r}")
        if got.read_bytes():
            return False, f"the program received {len(got.read_bytes())} bytes before the paste, want 0"
        if labelled(win, AGENT_LABEL):
            return False, f"a control reads {AGENT_LABEL!r} over a program that is not an agent"
        buttons = [c for c in labelled(win, PASTE_LABEL) if c.get("group") == "side-shell-block"]
        if not buttons:
            return False, f"no {PASTE_LABEL!r} button on the block"
        if buttons[-1].get("disabled"):
            return False, f"{PASTE_LABEL!r} is disabled although the program takes bracketed paste"
        before = pane_text(win, pane)
        win.click_box(buttons[-1]["box"])
        if not wait_for(lambda: got.read_bytes(), 3):
            return False, f"{PASTE_LABEL} delivered 0 bytes to the program"
        time.sleep(0.6)
        raw = got.read_bytes()
        start, end = b"\x1b[200~", b"\x1b[201~"
        if not raw.startswith(start) or not raw.endswith(end) or raw.count(start) != 1 or raw.count(end) != 1:
            return False, f"want exactly one bracketed paste and nothing after it, got {raw[:60]!r}...{raw[-20:]!r}"
        payload = raw[len(start) : -len(end)].decode("utf-8", errors="replace")
        missing = [part for part in ("sh -c", "exit 4", "PANE-OUT-66") if part not in payload]
        if missing:
            return False, f"pasted payload lacks {missing}: {payload!r}"
        if RAW_TOKEN in payload or "*" * 8 not in payload:
            return False, f"pasted payload not masked: {payload!r}"
        after = pane_text(win, pane)
        if after != before:
            return False, "the program's screen changed with the paste"
        return True, ""
    finally:
        (win.work / "home" / "target-quit").write_text("", encoding="utf-8")
        win.close()


def check_ss16(work: Path, app: Path, fault: str | None, keep: bool) -> tuple[bool, str]:
    win = open_window(work / "ss16", app, fault, keep)
    try:
        pane = next(iter(win.panes()))
        win.key("ctrl+shift+s")
        time.sleep(0.5)
        if landmarks_shown(win, "side-shell-bar"):
            return False, "Ctrl+Shift+S opened side-shell-bar at a bare shell prompt"
        win.type("echo ss16-$((2*8))")
        win.key("Return")
        if not wait_for(lambda: any("ss16-16" in line for line in pane_text(win, pane)), 3):
            return False, "keys typed after Ctrl+Shift+S did not reach the shell (no ss16-16 in the pane)"
        return True, ""
    finally:
        win.close()


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="Gate for Boltty side shell behind a coding agent.")
    parser.add_argument("--app", default=os.environ.get("BOLTTY_BIN", str(REPO / "target/release/boltty")))
    parser.add_argument("--only", default="", help="Comma-separated check IDs (e.g. SS1,SS6)")
    parser.add_argument("--fault", default=None, help="BOLTTY_CONTROL_FAULT name to plant")
    parser.add_argument("--keep", action="store_true", help="Keep the work folder after exit")
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    app = Path(args.app).resolve()
    hook_argv = [str(app.with_name("boltty-cli")), "hook"]
    if args.only:
        wanted = [item.strip() for item in args.only.split(",") if item.strip()]
        unknown = [item for item in wanted if item not in NAMES]
        if unknown:
            print(f"gate_side_shell: unknown check IDs: {', '.join(unknown)}", file=sys.stderr)
            return 2
    else:
        wanted = list(NAMES.keys())

    work = work_folder("BOLTTY_SIDE_SHELL_WORK", "side-shell")
    results: list[tuple[str, bool, str]] = []

    def record(cid: str, ok: bool, reason: str = "") -> None:
        results.append((cid, ok, reason))
        if ok:
            print(f"PASS {cid} {NAMES[cid]}", flush=True)
        else:
            print(f"FAIL {cid} {NAMES[cid]}: {reason}", flush=True)

    def run_check(cid: str, fn):
        try:
            res = fn()
        except Exception as err:  # noqa: BLE001
            record(cid, False, f"{type(err).__name__}: {err}")
            return None
        if len(res) == 3:
            ok, why, extra = res
            record(cid, ok, why)
            return extra
        ok, why = res
        record(cid, ok, why)
        return None

    try:
        main_ids = [c for c in wanted if c not in ("SS7", "SS13", "SS14", "SS15", "SS16")]
        if main_ids:
            sudo_out = work / "fake-sudo-out.txt"
            win = open_window(work / "main", app, args.fault, args.keep, extra_env={"FAKE_SUDO_OUT": str(sudo_out)})
            probe = None
            agent_pane = None
            try:
                if "SS1" in main_ids:
                    agent_pane = run_check("SS1", lambda: check_ss1(win))
                    probe = ProbeFiles(win)
                    if not agent_pane:
                        panes = list(win.panes())
                        agent_pane = panes[1] if len(panes) > 1 else panes[0]
                else:
                    agent_pane, probe = start_probe_agent(win)

                dispatch = {
                    "SS2": lambda: check_ss2(win, agent_pane, probe),
                    "SS3": lambda: check_ss3(win, agent_pane),
                    "SS4": lambda: check_ss4(win, agent_pane, probe),
                    "SS5": lambda: check_ss5(win, agent_pane),
                    "SS6": lambda: check_ss6(win, agent_pane, probe, sudo_out),
                    "SS8": lambda: check_ss8(win, agent_pane),
                    "SS9": lambda: check_ss9(win, agent_pane, probe),
                    "SS10": lambda: check_ss10(win, probe, agent_pane, hook_argv),
                    "SS11": lambda: check_ss11(win, agent_pane, probe),
                    "SS12": lambda: check_ss12(win, agent_pane, probe),
                    "SS17": lambda: check_ss17(win, agent_pane, probe),
                }
                # SS17 looks at the agent's folder, which SS11 leaves; SS12 ends the agent the others need.
                order = {"SS17": 0, "SS12": 2}
                for cid in sorted(main_ids, key=lambda cid: order.get(cid, 1)):
                    if cid == "SS1":
                        continue
                    run_check(cid, dispatch[cid])
            finally:
                if probe is not None:
                    try:
                        probe.quit()
                    except OSError:
                        pass
                win.close()

        if "SS7" in wanted:
            run_check("SS7", lambda: check_ss7(work, app, args.fault, args.keep))

        if "SS13" in wanted:
            run_check("SS13", lambda: check_ss13(app, args.fault, args.keep))

        if "SS14" in wanted:
            run_check("SS14", lambda: check_ss14(work, app, args.fault, args.keep))

        if "SS15" in wanted:
            run_check("SS15", lambda: check_ss15(work, app, args.fault, args.keep))

        if "SS16" in wanted:
            run_check("SS16", lambda: check_ss16(work, app, args.fault, args.keep))
    finally:
        if not args.keep:
            shutil.rmtree(work, ignore_errors=True)

    failed = [cid for cid, ok, _ in results if not ok]
    if args.fault:
        print(f"fault run: failed checks {failed}", flush=True)
    if failed:
        print(f"gate_side_shell: FAIL ({len(results) - len(failed)} passed, {len(failed)} failed: {', '.join(failed)})")
        return 1
    print(f"gate_side_shell: PASS ({len(results)} passed)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
