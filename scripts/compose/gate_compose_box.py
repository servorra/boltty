#!/usr/bin/env python3
"""Compose box gate: the new window's compose box, as drawn in the approved mockup and its rules.

Usage: gate_compose_box.py [--app PATH] [--fault NAME] [--only CB1,CA2] [--keep]

One check opens one or more boltty windows (--app, else $BOLTTY_BIN, else target/release/boltty,
copied first so a build during the run cannot change what is tested) in pane_gate_kit.PaneWindow: a private Xvfb,
scratch HOME and XDG folders, bash in ~/HIH, xdotool, and stand-in programs that log every byte they receive.
`fakeagent` is the config's one agent. The gate runs under the window-gate lock. It installs nothing.

What the gate reads from the control record (the box must record these):
  landmark compose-box, index = the pane's place in reading order, drawn while the box is shown, with the fields
      to (the header's "to ..."), text (the draft, its first 4096 characters), bytes (the draft's length in UTF-8
      bytes), note (the footer's note), hint (the footer's key text), spell (the spelling bar's whole text, null
      without a bar), keyboard (whether the box has the keyboard), shown_rows (text rows it shows)
  landmark compose-mark, index 0.., one per marked word, with the field word
  controls of screen main-window in group "compose": the box's buttons. The send button is the primary one; its
      label is what it does (Paste, Send, Put in input, Run) and it is disabled while sending is held. The others
      are Close, Suggest, Add word and Settings.
  controls in group "compose-suggestions": the F7 or right-click list, labels the words, plus one starting 'Add "'
  the agent strip's control "Compose" or "Compose · draft" in group "agent-strip"
  a closed box's draft chip: a control "Draft · N lines" in group "compose-chip"
  the palette and context-menu entry "Compose"; the existing notice landmark
  more fields of the compose-box landmark, for the editing checks: cursors (how many carets), selected (each caret's
      selected text, in text order, "" for none), caret (line, column of the first caret, from 1), find (null while
      the find widget is closed, else {query, matches, current}, current from 1 and 0 for no match), cell (width,
      height of a text cell in device pixels), text_box ([x, y, w, h]: x and y are where column 0 of row `top`
      starts), top (the first row drawn) and wrapped_rows (the draft's visual rows at the current width, the whole
      draft, not only the rows shown)

Expected results, fixed before the build. T is "Fix it." newline "Keep β."; P is
ESC[200~Fix it.<CR>Keep β.ESC[201~, which is what pasting T with Ctrl+Shift+V sends today (F6 proves it).
"Nothing" is 0 bytes in 2 s.

Setup (must PASS on every build, old ones included; a failure means the gate cannot judge the build):
  F1 the stand-in runs, reads what the owner sends it and reports its size
  F2 its hook question shows the question bar, and a click on Yes answers it
  F3 a read with echo off is shown as a secret, and keys reach it (Ctrl+R as 0x12)
  F4 a program an agent client runs in a new tab stays on screen after it ends
  F5 the fake ACP agent starts and logs a prompt
  F6 Ctrl+Shift+V of T into a program with bracketed paste sends exactly P
  F7 Ctrl+Shift+V of 262144 bytes arrives whole (CB7's clipboard)
  F8 the window can be made 150 high, which leaves the terminal 5 rows or fewer (CB4's low pane)
  F9 a second window on the same server draws, and the pane's program is still running in it (CD2, CW3)
  F10 Settings, Editor: the row lsp_idle_stop_s reads default 60; 61 typed into its field is written to the config,
      and its "Reset to default" removes the key (CT1's mechanics)
  F11 a right click in the pane opens a menu; the palette's "Open file", picked with a click, opens Open file
The box:
  CB1 Ctrl+Shift+Enter, the palette's "Compose", the right-click menu's "Compose" and the agent strip's Compose
      button each open it with the keyboard; an editor pane gets no box by any route and its file is unchanged
  CB2 the key closes a box that has the keyboard; after a click in the terminal the box stays open without the
      keyboard and typed keys reach the program; the key then gives the box the keyboard, its text unchanged
  CB3 the pane's terminal has fewer rows while the box is open (same columns), and the same rows after
  CB4 it opens showing 8 text rows; 60 lines grow it to at most half the pane; a window too low to leave 3 terminal
      rows opens no box, shows a notice and sends nothing
  CB5 with the gate's own dictionary: letters, Enter, Tab, the arrows, Ctrl+C, Ctrl+D, Ctrl+L, Ctrl+R and Ctrl+Z in
      the box, then the box emptied and "abc" written (marked); F7 opens the spelling list, the first Esc closes
      only the list, the second the box; nothing reaches the program
  CB6 Esc keeps the draft; an agent's strip then reads "Compose · draft", another pane shows the chip
      "Draft · 2 lines"; each pane keeps its own text
  CB7 262144 bytes are accepted and arrive whole, byte for byte, in one paste; one more is refused with a note;
      an inserted text with ESC[201~, 0x03, 0x7f or U+009B is refused whole with a note; tab and newline are taken
An agent's own screen (CA1 to CA5: started by typing its name):
  CA1 header "to fakeagent", button Paste, note "Pastes into the agent's prompt. You press Enter there."; Ctrl+Enter
      sends exactly P, closes the box and gives the pane the keyboard
  CA2 with compose_send_enter on: exactly P, no CR after it
  CA3 the same two with AI features off
  CA4 without bracketed paste, one line and two lines: nothing; the note holds "bracketed paste off" and "Nothing
      was sent."; the draft stays
  CA5 bracketed paste turned off while the box is open: Ctrl+Enter sends nothing
  CA6 an agent started by Boltty's launcher, setting on: exactly P
Never into a question:
  CQ1 the agent's hook question is open: note "fakeagent is asking a question. Answer it above, then paste.", the
      button disabled; Ctrl+Enter sends nothing, the hook waits, the draft stays
  CQ2 Enter, Space, y, n and Tab in the box, and Esc, answer nothing and send nothing; a click on the bar's Yes
      answers; one Ctrl+Enter then sends exactly P
  CQ3 Ctrl+Enter as soon as the server lists the question sends nothing
  CQ4 an ACP permission card waits: the button is disabled, no new prompt, the card stays unanswered
Blocks, shell, other programs:
  CK1 an idle ACP agent, Blocks and Terminal side: button Send; one prompt with exactly the box's text, nothing
      through the shell
  CK2 during a turn: note "A turn is running. This goes when it ends."; the prompt arrives only after the turn's
      end, exactly once
  CS1 "echo one" in the input, open, add "echo two", Esc: the box opened with "echo one", the input then holds both
      lines, nothing ran, no draft chip
  CS2 button "Put in input", note "Nothing runs until you press Enter in the input."; Ctrl+Enter puts the text in
      the input, nothing runs
  CS3 compose_send_enter on: button Run; the text runs exactly once
  CS4 over the prompt a misspelled word has no mark and no spelling bar
  CS5 over python3 (served by the input): "Put in input"; python gets nothing until Enter
  CO1 a raw program, not an agent: button Paste; exactly P
  CO2 setting on: P and one CR
  CO3 without bracketed paste one line goes as typed bytes (setting on: plus one CR); a line with a tab is held
  CO4 without bracketed paste two lines: nothing; note "rawprog has bracketed paste off, so these 2 lines would
      arrive as typed keys. Nothing was sent."
  CP1 a password read (echo off), setting off and on: note "The program asks for a password. Type it in the pane.";
      Ctrl+Enter sends nothing and the read then gets only what is typed in the pane
  CP2 the password read starts while the box is open: two Ctrl+Enter send nothing
  CP3 the program has ended (an agent client's, F4): note "The pane's program exited. Your draft is kept.";
      nothing is sent, the draft stays
  CH1 the agent ends and the pane is the shell: the button reads "Put in input" within 3 s; the first Ctrl+Enter
      changes nothing and shows "fakeagent ended. This pane is your shell now. Press Ctrl+Enter again to put the
      draft in the input."; the second puts the draft in the input
  CH2 the agent ends and a new fakeagent starts: the first Ctrl+Enter sends it nothing and the note says "Ctrl+Enter
      again"; the second sends exactly the paste
  CH3 raw program A ends and B starts: the first Ctrl+Enter sends B nothing
  CZ1 after a send the box reopens empty, without a draft mark; one Ctrl+Z brings T back
Drafts:
  CD1 marker drafts over an agent, over the shell (never run) and over a raw program, open and closed; after 5 s
      the window and server are closed: no marker (UTF-8 or UTF-16) in any file under the window's scratch folder
      (HOME, XDG folders, TMPDIR, logs) but the gate's own record and frame trace
  CD2 a second window on the same server: every box is empty, no draft mark
Editing (the editor's behaviour, as VS Code has it; designs/gates-compose-editing.md):
  CE1 a 300 character run without a break (the text is `abcdefghij` x30, so every row but the last is full) wraps:
      no newline in the text, bytes 300, and at each of two window widths `wrapped_rows` equals
      ceil(300 / floor(text_box width / cell width)) worked out from the record's own cell and text_box; more rows
      in the narrower window; the paste has no CR
  CE2 `hello world`, Shift+Left x5 selects "world"; BackSpace, Ctrl+Z, Ctrl+Shift+Z give "hello ", "hello world",
      "hello "; Ctrl+A then typing x gives "x" and Ctrl+Z gives "hello " back
  CE3 `foo bar foo baz foo`, Home, Ctrl+D: 1 caret selecting "foo", then 2, then 3, then still 3; typing X gives
      "X bar X baz X" and one Ctrl+Z restores the line
  CE4 `alpha`/`beta`/`gamma`: Alt+click between "alp" and "ha" and between "be" and "ta" makes 3 carets; typing "-"
      gives "alp-ha", "be-ta", "gamma-"; a plain click leaves 1
  CE5 `one`/`two`/`three`, caret on "two": Alt+Down gives one, three, two (caret on line 3); Alt+Up twice gives
      two, one, three and a third changes nothing; a selection over two lines moves them together (three, two,
      one, same selection); Alt+Down on the last line changes nothing
  CE6 `Foo foo FOO bar`, Ctrl+F, "foo": 3 matches, current 1; Enter gives 2, 3, 1; Shift+Enter gives 3; "x" gives 0
      matches, BackSpace 3 again; the draft is unchanged and the program got nothing; Esc closes the find only;
      a selected "bar" seeds the next find (query "bar", 1 match)
  CE7 none of those keys reached the program; Ctrl+Enter then sends exactly the paste of the text as it stands
  CE8 Esc order: with 3 carets and the find open, the first Esc closes the find, the second leaves 1 caret, the
      third closes the box with the draft kept ("Compose · draft"); the program got nothing
Spelling (with the gate's own en_US dictionary in a private folder, so the result is the same on every machine):
  CW1 in "fix the zzqa `zzqb` /tmp/zzqc --zzqd zzqe2 zzq_f zzq::g zzq.h https://zzq.example/zzqj zzqm." exactly
      zzqa and zzqm are marked; the bar holds "2 misspelled"
  CW2 on "fix the wordd": F7 offers "word" first; Down, Up, Enter give "fix the word" with no new line; one Ctrl+Z
      restores; F7 then Esc closes only the list, a second Esc the box
  CW3 compose-words.txt beside the config holds "zzqk": zzqk is not marked; Ctrl+Alt+A adds zzqa and the file is
      "zzqk\\nzzqa\\n"; after a restart neither is marked; a right click on a marked word gives its suggestions and
      'Add "..."'
  CW4 an empty dictionary folder: the bar is "Spelling is off: no en_US dictionary in FOLDER. Install
      hunspell-en_us, or choose another folder." with a Settings button; no marks, no count; F7 lists nothing; the
      agent still gets exactly P
  CW5 a dictionary that cannot be read: the bar says "Spelling is off"; no marks, no count
  CW6 with no spelling keys set: if /usr/share/hunspell/en_US.dic exists, "wraping" is marked and "wrapping" not;
      else CW4's bar naming /usr/share/hunspell (the gate prints which it ran)
  CW7 compose_spell_check off: no marks, no bar
  CW8 (reads this checkout) hunspell-en_us is in depends, not optdepends, of the window's package in both Arch PKGBUILDs
  CT1 Settings > Editor: rows compose_spell_check (default true), compose_dictionary (en_US),
      compose_dictionary_dir (/usr/share/hunspell) and compose_send_enter (false); a change writes the key and the
      row's "Reset to default" removes it

Planted faults (a boltty built with control-faults, BOLTTY_CONTROL_FAULT), each with every check that must
FAIL; all others must PASS on a finished build:
  compose-enter-to-agent       compose_send_enter's Enter goes to an agent too      CA2 CA3 CA6
  compose-agent-launched-only  only launcher-started programs count as agents       CA1 CA2 CA3 CA4 CA5
  compose-sends-into-question  no hold while a question or a card waits             CQ1 CQ3 CQ4
  compose-types-unbracketed    without bracketed paste every text is typed          CA4 CA5 CO3 CO4
  compose-sends-to-secret      a password read counts as a program                  CP1 CP2
  compose-no-recheck           the first Ctrl+Enter after a change sends            CH1 CH2 CH3
  compose-keys-leak            Esc pressed in the box also reaches the program      CB5 CQ2 CP1 CP2
  compose-passes-controls      control characters are accepted                      CB7
  compose-two-drafts           the shell gets a draft of its own                    CS1
  compose-saves-draft          drafts are written beside the config                 CD1
  compose-covers-terminal      the box lies over the terminal, which keeps its rows CB3
  compose-keeps-sent-text      the box keeps what was sent                          CZ1
  compose-claims-checked       without a dictionary no word of it, "0 misspelled"   CW4 CW5 (CW6 without one)
  compose-spells-code          code-like words are checked                          CW1
  compose-wrap-breaks          soft wrap inserts real line breaks                   CE1
  compose-undo-clears          Ctrl+Z empties the box                               CE2
  compose-ctrl-d-single        Ctrl+D selects the word and adds no caret            CE3
  compose-alt-click-moves      Alt+click moves the caret instead of adding one      CE4
  compose-move-line-copies     Alt+Down and Alt+Up copy the line instead of moving  CE5
  compose-find-no-wrap         Enter at the last match stops                        CE6
  compose-find-types-text      the find field's keys go into the draft              CE6
  compose-find-leaks           keys typed in the find field also reach the program  CE6 CE7
  compose-esc-closes-first     Esc closes the box whatever list, find or carets     CB5 CE8
                               are open

On v2.0.0-dev.40 (no compose box): F1 to F11 PASS, every other check FAILs (CE1 to CE8 too), and no line says HARNESS ERROR.

Prints "PASS Xn name" or "FAIL Xn name: why" per check, then "gate-compose-box: PASS" (exit 0) or
"gate-compose-box: FAIL ..." (exit 1).
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import sys
import time
from collections.abc import Iterator
from contextlib import contextmanager
from functools import partial
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE.parent / "window-chrome"))
sys.path.insert(0, str(HERE.parent / "agent-view"))
from agent_kit import FAKE, PYTHON, FakeLog
from pane_gate_kit import (
    AGENT,
    BASE_CONFIG,
    Conn,
    Expect,
    Fail,
    PaneWindow,
    Program,
    Suite,
    need,
    shown,
    take_lock,
    wait,
)

CHORD = "ctrl+shift+Return"
SEND = "ctrl+Return"
T = "Fix it.\nKeep β."
P = "\x1b[200~Fix it.\rKeep β.\x1b[201~".encode()
LIMIT = 262144
LOW = 150
ACP = "Fake ACP"
PASSWORD_READ = "stty -echo; printf 'Password: '; read -r x; stty echo; printf %s \"$x\" > ~/pw.out"

NOTE_AGENT = "Pastes into the agent's prompt. You press Enter there."
NOTE_ASKING = f"{AGENT} is asking a question. Answer it above, then paste."
NOTE_SHELL = "Nothing runs until you press Enter in the input."
NOTE_TURN = "A turn is running. This goes when it ends."
NOTE_TWO_LINES = "rawprog has bracketed paste off, so these 2 lines would arrive as typed keys. Nothing was sent."
NOTE_PASSWORD = "The program asks for a password. Type it in the pane."
NOTE_EXITED = "The pane's program exited. Your draft is kept."
NOTE_AGENT_ENDED = (
    f"{AGENT} ended. This pane is your shell now. Press Ctrl+Enter again to put the draft in the input."
)
NO_DICTIONARY = (
    "Spelling is off: no en_US dictionary in {folder}. Install hunspell-en_us, or choose another folder."
)
CODE_TEXT = (
    "fix the zzqa `zzqb` /tmp/zzqc --zzqd zzqe2 zzq_f zzq::g zzq.h https://zzq.example/zzqj zzqm."
)
AFF = "SET UTF-8\nTRY esianrtolcdugmphbyfvkwzqx\n"
WORDS = ("the", "fix", "word", "in", "find", "bar")
DICTIONARY = f"{len(WORDS)}\n" + "".join(f"{word}\n" for word in WORDS)
SETTINGS = {
    "compose_spell_check": True,
    "compose_dictionary": "en_US",
    "compose_dictionary_dir": "/usr/share/hunspell",
    "compose_send_enter": False,
}
MARKERS = ("zzdraftagentq7", "zzdraftshellq7", "zzdraftrawq7")


# ---------------------------------------------------------------- the box


def box(win: PaneWindow, pane: int = 0) -> dict | None:
    return win.line_of("compose-box", pane)


def of(win: PaneWindow, key: str, pane: int = 0):
    line = box(win, pane)
    return line.get(key) if line else None


def open_box(win: PaneWindow, pane: int = 0) -> None:
    """Ctrl+Shift+Enter, then the box within 3 s."""
    win.key(CHORD)
    need(wait(lambda: box(win, pane), 3), "no compose box after Ctrl+Shift+Enter")
    time.sleep(0.4)


def closed(win: PaneWindow, pane: int = 0) -> bool:
    return bool(wait(lambda: box(win, pane) is None, 3))


def write(win: PaneWindow, text: str, pane: int = 0) -> None:
    """Types `text` into the open box (newline is Enter) and waits until the box holds it."""
    before = of(win, "text", pane) or ""
    win.type_lines(text)
    need(wait(lambda: of(win, "text", pane) == before + text, 5),
         f"the box holds {of(win, 'text', pane)!r} after typing, want {before + text!r}")


def clear(win: PaneWindow, pane: int = 0) -> None:
    win.key("ctrl+a", "BackSpace")
    need(wait(lambda: of(win, "text", pane) == "", 3), "Ctrl+A and Backspace did not empty the box")


def send_button(win: PaneWindow) -> dict:
    return need(next((c for c in win.buttons(group="compose") if c.get("primary")), None), "no send button")


def note_is(win: PaneWindow, expect: Expect, want: str, label: str = "note") -> None:
    wait(lambda: of(win, "note") == want, 3)
    expect.equal(label, of(win, "note"), want)


def button_is(win: PaneWindow, expect: Expect, label: str, enabled: bool) -> None:
    wait(lambda: send_button(win).get("label") == label and send_button(win).get("enabled") is enabled, 3)
    button = send_button(win)
    expect.equal("button", (button.get("label"), button.get("enabled")), (label, enabled))


def sends_nothing(win: PaneWindow, expect: Expect, program: Program, label: str = "Ctrl+Enter") -> None:
    mark = program.mark()
    win.key(SEND)
    expect.equal(f"{label}: the program got", program.got_since(mark), b"")


def sends(win: PaneWindow, expect: Expect, program: Program, want: bytes, label: str = "Ctrl+Enter") -> None:
    mark = program.mark()
    win.key(SEND)
    expect.equal(f"{label}: the program got", program.got_since(mark, 0, 2.5), want)


def marks(win: PaneWindow) -> list[str]:
    return [str(line.get("word")) for line in win.lines_of("compose-mark")]


def suggestions(win: PaneWindow) -> list[str]:
    return [str(c.get("label")) for c in win.buttons(group="compose-suggestions")]


def strip_button(win: PaneWindow) -> dict | None:
    return next((c for c in win.buttons(group="agent-strip")
                 if str(c.get("label", "")).startswith("Compose")), None)


def strip_label(win: PaneWindow) -> str | None:
    button = strip_button(win)
    return button.get("label") if button else None


def chips(win: PaneWindow) -> list[str]:
    return [str(c.get("label")) for c in win.buttons(group="compose-chip")]


def launched_agent(win: PaneWindow, command: str = AGENT, log: str | None = None) -> Program:
    """fakeagent started in a pane marked as opened for the agent tool, as Boltty's launcher marks it."""
    win.owner.call(3, "agent_tool_set", tab_id=win.pane_of(0), name=AGENT)
    return win.start(command, log)


def dictionary(folder: str = "dict") -> dict[str, str]:
    return {f"{folder}/en_US.aff": AFF, f"{folder}/en_US.dic": DICTIONARY}


@contextmanager
def spelling_window(suite: Suite, files=None, before_start=None, **config) -> Iterator[PaneWindow]:
    """A window whose compose box reads the dictionary folder ~/dict, which holds `files` (default: the gate's own
    en_US dictionary)."""
    folder = suite.folder()
    settings = {"compose_dictionary_dir": str(folder / "scale-1/home/dict"), **config}
    win = PaneWindow(folder, suite.app, settings, fault=suite.fault, keep=suite.keep,
                     files=dictionary() if files is None else files, before_start=before_start)
    try:
        need(wait(win.at_prompt, 20), "the command input takes the keys")
        time.sleep(0.5)
        yield win
    finally:
        win.close()
        if not suite.keep:
            shutil.rmtree(folder, ignore_errors=True)


# ---------------------------------------------------------------- setup checks


def f1(suite: Suite, expect: Expect) -> None:
    with suite.window() as win:
        agent = win.start(AGENT)
        mark = agent.mark()
        win.input_to(win.pane_of(0), "ping")
        expect.equal("the stand-in got", agent.got_since(mark, 4), b"ping")
        expect.that(agent.sizes() and agent.sizes()[-1][0] > 5, f"sizes {agent.sizes()}")


def question_listed(win: PaneWindow, pane: str) -> bool:
    """Whether the server's look_state lists an open question asked on `pane`."""
    questions = win.owner.call(3, "look_state").get("questions") or []
    return any(question.get("tab_id") == pane for question in questions)


def f2(suite: Suite, expect: Expect) -> None:
    with suite.window() as win:
        agent = win.start(AGENT)
        agent.command(f"ask {win.pane_of(0)}")
        need(wait(lambda: win.line_of("agent-question"), 8), "no question bar")
        expect.that(question_listed(win, win.pane_of(0)), "the server's status lists no question")
        win.click_control(need(wait(lambda: win.any_control("Yes"), 5), "no Yes button"))
        need(wait(lambda: agent.asked() is not None, 8), "the hook did not end")
        expect.equal("hook exit", agent.asked(), "0")
        expect.that("allow" in agent.answer(), f"hook answer {agent.answer()!r}")


def password_read(win: PaneWindow) -> None:
    """Runs a read with echo off from the input and waits until the input says it is a secret."""
    need(wait(win.at_prompt, 10), "the command input takes the keys")
    win.type(PASSWORD_READ)
    win.key("Return")
    need(wait(lambda: win.command_input()["aside"] == "secret", 10), f"no secret aside: {win.command_input()}")
    time.sleep(0.5)


def password_got(win: PaneWindow) -> bytes | None:
    path = win.home / "pw.out"
    wait(path.exists, 5)
    time.sleep(0.2)
    return path.read_bytes() if path.exists() else None


def f3(suite: Suite, expect: Expect) -> None:
    with suite.window() as win:
        password_read(win)
        win.key("ctrl+r")
        win.type("pw1")
        win.key("Return")
        expect.equal("the read got", password_got(win), b"\x12pw1")


def agent_run_tab(win: PaneWindow, argv: list[str]) -> str:
    """An agent client (no owner authentication) opens a tab and runs `argv` in it; the window shows that tab."""
    client = Conn(win.work / "window.sock")
    count = len(win.workspace()["groups"])
    pane = client.call(1, "open_tab", rows=24, cols=80, allow_agent=True)["tab_id"]
    client.call(1, "run", tab_id=pane, argv=argv, cwd=str(win.home))
    need(wait(lambda: len(win.workspace()["groups"]) > count, 10), "the agent's tab joins the window")
    win.show_tab(count)
    return pane


def exited_pane(win: PaneWindow) -> tuple[str, Program]:
    program = Program(win.home / "exit.log")
    pane = agent_run_tab(win, [str(win.home / "bin/rawprog"), str(program.path)])
    need(wait(program.pid, 15), "the agent's program starts")
    time.sleep(1.5)
    return pane, program


def f4(suite: Suite, expect: Expect) -> None:
    with suite.window() as win:
        pane, program = exited_pane(win)
        program.command("quit")
        time.sleep(3)
        expect.that(program.ended(), "the program did not end")
        expect.that(pane in win.panes(), "the pane closed when the program ended")


def scenario_path(scenario: str | Path) -> Path:
    return scenario if isinstance(scenario, Path) else HERE.parent / "agent-view/scenarios" / f"{scenario}.json"


def long_turn(suite: Suite) -> Path:
    """A scenario whose first turn talks for 10 s and asks nothing, so a second prompt has a turn to wait for."""
    path = suite.work / "long-turn.json"
    turns = [[{"say_repeat": {"count": 400, "every_ms": 25, "text": "chunk {i} "}}], [{"say": "done"}]]
    path.write_text(json.dumps({"about": "gate_compose_box CK2", "turns": turns}), encoding="utf-8")
    return path


def acp_config(scenario: str | Path) -> dict:
    scenario = scenario_path(scenario)
    command = f"{PYTHON} {FAKE} --scenario {scenario}"
    return {"agents": [*BASE_CONFIG["agents"], {"name": ACP, "command": command, "acp_command": command}]}


def acp_window(suite: Suite, scenario: str | Path, **config):
    folder_env = {"FAKE_ACP_LOG": str(suite.work / f"fake-{suite.count + 1}.log")}
    return suite.window({**acp_config(scenario), **config}, extra_env=folder_env), Path(folder_env["FAKE_ACP_LOG"])


def acp_start(win: PaneWindow, scenario: str | Path, prompt: str | None) -> None:
    pane = win.pane_of(0)
    argv = [PYTHON, str(FAKE), "--scenario", str(scenario_path(scenario))]
    win.owner.call(3, "agent_tool_set", tab_id=pane, name=ACP)
    win.owner.call(4, "agent_start", tab_id=pane, argv=argv, cwd=str(win.home), name=ACP)
    if prompt is not None:
        win.owner.call(4, "agent_prompt", tab_id=pane, text=prompt)
    time.sleep(2)


def f5(suite: Suite, expect: Expect) -> None:
    window, log = acp_window(suite, "echo-prompt")
    with window as win:
        acp_start(win, "echo-prompt", "hi")
        fake = FakeLog(log)
        wait(lambda: fake.prompts() == ["hi"], 10)
        expect.equal("prompts", fake.prompts(), ["hi"])


def f6(suite: Suite, expect: Expect) -> None:
    with suite.window() as win:
        program = win.start("rawprog")
        win.set_clipboard(T)
        mark = program.mark()
        win.key("ctrl+shift+v")
        expect.equal("Ctrl+Shift+V sent", program.got_since(mark, len(P)), P)


def whole_paste(program: Program, mark: int, want: bytes, expect: Expect) -> None:
    wait(lambda: len(program.received()) >= mark + len(want), 30)
    time.sleep(1)
    got = program.received()[mark:]
    expect.that(got == want, f"the whole paste: got {len(got)} bytes, want {len(want)}")


def f7(suite: Suite, expect: Expect) -> None:
    with suite.window() as win:
        program = win.start("rawprog")
        win.set_clipboard("a" * LIMIT)
        mark = program.mark()
        win.key("ctrl+shift+v")
        whole_paste(program, mark, b"\x1b[200~" + b"a" * LIMIT + b"\x1b[201~", expect)


def low_window(win: PaneWindow) -> None:
    win.x("windowsize", "--sync", win.wid, str(win.pw), str(LOW))
    time.sleep(2)


def f8(suite: Suite, expect: Expect) -> None:
    with suite.window() as win:
        agent = win.start(AGENT)
        low_window(win)
        wait(lambda: agent.sizes()[-1][0] <= 5, 5)
        expect.that(1 <= agent.sizes()[-1][0] <= 5, f"{agent.sizes()[-1][0]} terminal rows in a {LOW} high window")


def f9(suite: Suite, expect: Expect) -> None:
    with suite.window() as win:
        agent = win.start(AGENT)
        win.restart_window()
        mark = agent.mark()
        win.input_to(win.pane_of(0), "ping")
        expect.equal("the stand-in got", agent.got_since(mark, 4), b"ping")
        expect.that(win.line_of("pane"), "the second window records no pane")


def reset_of(controls: list[dict]) -> dict | None:
    return next((c for c in controls if str(c.get("label", "")).startswith("Reset")), None)


def type_field(win: PaneWindow, controls: list[dict], value: str, key: str) -> None:
    field = need(next((c for c in controls if c.get("kind") == "field"), None), f"{key}: no field")
    win.click_control(field)
    win.key("ctrl+a")
    win.type(value)
    win.key("Return")


def f10(suite: Suite, expect: Expect) -> None:
    key = "lsp_idle_stop_s"
    with suite.window() as win:
        win.open_settings("Editor")
        line, controls = need(win.settings_row(key), f"no row {key}")
        expect.equal("default", line.get("default"), 60)
        type_field(win, controls, "61", key)
        wait(lambda: win.config_values().get(key) in (61, "61"), 5)
        expect.that(win.config_values().get(key) in (61, "61"), f"written: {win.config_values().get(key)!r}")
        time.sleep(1)
        _, controls = need(win.settings_row(key), f"no row {key} after the change")
        win.click_control(need(reset_of(controls), "no Reset to default on the changed row"))
        wait(lambda: key not in win.config_values(), 5)
        expect.that(key not in win.config_values(), "reset leaves the key in the file")


def f11(suite: Suite, expect: Expect) -> None:
    with suite.window() as win:
        left, top, width, height = win.pane_box()
        win.right_click(left + width // 2, top + height // 4)
        expect.that(win.buttons(screen="context-menu"), "the right click opens no menu")
        win.key("Escape")
        time.sleep(0.8)
        win.palette_run("Open file")
        expect.that(wait(lambda: win.line_of("open-file"), 5), "Open file did not open")


# ---------------------------------------------------------------- the box


def cb1(suite: Suite, expect: Expect) -> None:
    with suite.window(files={"notes.txt": "alpha\n"}) as win:
        launched_agent(win)
        routes = {
            "Ctrl+Shift+Enter": lambda: win.key(CHORD),
            "palette": lambda: win.palette_run("Compose"),
            "right-click menu": lambda: context_compose(win),
            "strip button": lambda: win.click_control(need(strip_button(win), "no Compose button on the strip")),
        }
        for route, act in routes.items():
            try:
                act()
                need(wait(lambda: box(win), 3), "no box")
                expect.that(of(win, "keyboard") is True, f"{route}: the box lacks the keyboard")
                win.key("Escape")
                need(closed(win), "Esc does not close it")
            except Fail as error:
                expect.that(False, f"{route}: {error}")
        editor_has_none(win, expect)


def context_compose(win: PaneWindow) -> None:
    left, top, width, height = win.pane_box()
    win.right_click(left + width // 2, top + height // 4)
    row = next(iter(win.buttons(label="Compose", screen="context-menu")), None)
    if row is None:
        win.key("Escape")
        raise Fail("the right-click menu has no Compose")
    win.click_control(row)


def editor_has_none(win: PaneWindow, expect: Expect) -> None:
    path = win.home / "notes.txt"
    win.key("ctrl+shift+o")
    time.sleep(1)
    win.type(str(path))
    win.key("Return")
    need(wait(lambda: win.line_of("editor-pane"), 8), "the editor did not open")
    time.sleep(1)
    before = path.read_bytes()
    win.key(CHORD)
    time.sleep(2)
    expect.that(not any(shown(l) for l in win.landmark_lines("compose-box").values()),
                "Ctrl+Shift+Enter on an editor opens a box")
    try:
        win.palette_run("Compose")
        time.sleep(2)
        expect.that(not any(shown(l) for l in win.landmark_lines("compose-box").values()),
                    "the palette opens a box on an editor")
    except Fail:
        pass  # the palette need not offer Compose on an editor
    expect.equal("the edited file", path.read_bytes(), before)


def cb2(suite: Suite, expect: Expect) -> None:
    with suite.window() as win:
        program = win.start("rawprog")
        open_box(win)
        write(win, "draft")
        win.key(CHORD)
        need(closed(win), "the key does not close a box that has the keyboard")
        open_box(win)
        win.click_terminal()
        need(wait(lambda: box(win) and of(win, "keyboard") is False, 3),
             "after a click in the terminal the box is not open without the keyboard")
        mark = program.mark()
        win.type("abc")
        expect.equal("typed keys reached the program", program.got_since(mark, 3), b"abc")
        win.key(CHORD)
        expect.that(wait(lambda: of(win, "keyboard") is True, 3), "the key does not give the box the keyboard")
        expect.equal("the box's text", of(win, "text"), "draft")


def cb3(suite: Suite, expect: Expect) -> None:
    with suite.window() as win:
        agent = win.start(AGENT)
        rows, cols = agent.sizes()[-1]
        open_box(win)
        wait(lambda: agent.sizes()[-1][0] < rows, 5)
        smaller = agent.sizes()[-1]
        expect.that(smaller[0] < rows and smaller[1] == cols, f"open: {smaller}, before {(rows, cols)}")
        win.key("Escape")
        need(closed(win), "Esc does not close it")
        wait(lambda: agent.sizes()[-1] == (rows, cols), 5)
        expect.equal("closed", agent.sizes()[-1], (rows, cols))


def cb4(suite: Suite, expect: Expect) -> None:
    with suite.window() as win:
        agent = win.start(AGENT)
        open_box(win)
        expect.equal("text rows at open", of(win, "shown_rows"), 8)
        win.set_clipboard("line\n" * 60)
        win.key("ctrl+v")
        need(wait(lambda: (of(win, "bytes") or 0) >= 300, 5), "the paste did not reach the box")
        time.sleep(1)
        height, pane = need(box(win), "the box closed")["box"][3], win.pane_box()[3]
        expect.that(height <= pane // 2 + 1, f"grown to {height} of a {pane} high pane")
        expect.that((of(win, "shown_rows") or 0) > 8, f"did not grow: {of(win, 'shown_rows')} rows")
        expect.that(agent.sizes()[-1][0] >= 3, f"{agent.sizes()[-1][0]} terminal rows left")
        win.key("Escape")
        need(closed(win), "Esc does not close it")
        low_window(win)
        mark = agent.mark()
        before = win.notice()
        win.key(CHORD)
        time.sleep(2)
        expect.that(box(win) is None, "a box opened in a pane too low for it")
        expect.that(win.notice() and win.notice() != before, "no notice says why")
        expect.equal("the program got", agent.received()[mark:], b"")


def cb5(suite: Suite, expect: Expect) -> None:
    # The gate's own dictionary, so F7 has a list to open on every machine (the system's may be missing).
    with spelling_window(suite) as win:
        agent = win.start(AGENT)
        open_box(win)
        mark = agent.mark()
        win.type("abc")
        win.key("Return", "Tab", "Left", "Right", "Up", "Down", "ctrl+c", "ctrl+d", "ctrl+l", "ctrl+r",
                "ctrl+z")
        clear(win)
        write(win, "abc")
        need(wait(lambda: marks(win) == ["abc"], 5), f"marks {marks(win)}")
        win.key("F7")
        need(wait(lambda: suggestions(win), 3), "F7 lists nothing")
        win.key("Escape")
        expect.that(wait(lambda: not suggestions(win), 3), "the first Esc leaves the list")
        expect.that(box(win) is not None, "the first Esc closed the box")
        win.key("Escape")
        expect.that(closed(win), "the second Esc leaves the box")
        expect.equal("the program got", agent.got_since(mark), b"")


def cb6(suite: Suite, expect: Expect) -> None:
    with suite.window() as win:
        launched_agent(win)
        open_box(win)
        write(win, "kept text")
        win.key("Escape")
        need(closed(win), "Esc does not close it")
        expect.that(wait(lambda: strip_label(win) == "Compose · draft", 3), f"strip: {strip_label(win)!r}")
        second, _ = win.open_tab()
        win.start("rawprog", log="rawprog.log")
        open_box(win)
        expect.equal("the second pane's box", of(win, "text"), "")
        write(win, "two\nlines")
        win.key("Escape")
        need(closed(win), "Esc does not close it")
        expect.equal("the chip", chips(win), ["Draft · 2 lines"])
        win.show_tab(0)
        open_box(win)
        expect.equal("the first pane's draft", of(win, "text"), "kept text")
        win.key("Escape")
        win.show_tab(second)
        open_box(win)
        expect.equal("the second pane's draft", of(win, "text"), "two\nlines")


def cb7(suite: Suite, expect: Expect) -> None:
    with suite.window() as win:
        program = win.start("rawprog")
        open_box(win)
        win.set_clipboard("a" * LIMIT)
        win.key("ctrl+v")
        need(wait(lambda: of(win, "bytes") == LIMIT, 15), f"{LIMIT} bytes not accepted: {of(win, 'bytes')}")
        note = of(win, "note")
        win.type("x")
        time.sleep(1.5)
        expect.equal("one byte more", of(win, "bytes"), LIMIT)
        expect.that(of(win, "note") != note or win.notice(), "one byte more: no note says why")
        mark = program.mark()
        win.key(SEND)
        whole_paste(program, mark, b"\x1b[200~" + b"a" * LIMIT + b"\x1b[201~", expect)
        open_box(win)
        base = of(win, "text")
        for label, bad in (("paste end", "a\x1b[201~b"), ("0x03", "a\x03b"), ("0x7f", "a\x7fb"),
                           ("U+009B", "a\u009bb")):
            note = of(win, "note")
            win.set_clipboard(bad)
            win.key("ctrl+v")
            time.sleep(1)
            expect.equal(f"{label}: the box", of(win, "text"), base)
            expect.that(of(win, "note") != note or win.notice(), f"{label}: no note says why")
            if of(win, "text") != base:
                clear(win)
                base = ""
        win.set_clipboard("x\ty\nz")
        win.key("ctrl+v")
        wait(lambda: of(win, "text") == base + "x\ty\nz", 3)
        expect.equal("tab and newline", of(win, "text"), base + "x\ty\nz")


# ---------------------------------------------------------------- an agent's own screen


def agent_paste(win: PaneWindow, expect: Expect, agent: Program, label: str) -> None:
    open_box(win)
    expect.equal(f"{label} header", of(win, "to"), f"to {AGENT}")
    button_is(win, expect, "Paste", True)
    note_is(win, expect, NOTE_AGENT, f"{label} note")
    write(win, T)
    sends(win, expect, agent, P, label)
    expect.that(closed(win), f"{label}: the box stays open")
    mark = agent.mark()
    win.type("q")
    expect.equal(f"{label}: the pane has the keyboard", agent.got_since(mark, 1), b"q")


def ca1(suite: Suite, expect: Expect) -> None:
    with suite.window() as win:
        agent_paste(win, expect, win.start(AGENT), "typed agent")


def ca2(suite: Suite, expect: Expect) -> None:
    with suite.window({"compose_send_enter": True}) as win:
        agent_paste(win, expect, win.start(AGENT), "setting on")


def ca3(suite: Suite, expect: Expect) -> None:
    for setting in (False, True):
        with suite.window({"post_ai": True, "compose_send_enter": setting}) as win:
            agent = win.start(AGENT)
            open_box(win)
            write(win, T)
            sends(win, expect, agent, P, f"AI off, setting {setting}")


def ca4(suite: Suite, expect: Expect) -> None:
    with suite.window() as win:
        agent = win.start(f"{AGENT} --no-bp")
        open_box(win)
        write(win, "yes")
        for label, more in (("one line", ""), ("two lines", "\nno")):
            if more:
                write(win, more)
            kept = of(win, "text")
            sends_nothing(win, expect, agent, label)
            note = str(of(win, "note"))
            expect.that("bracketed paste off" in note and "Nothing was sent." in note, f"{label} note: {note!r}")
            expect.equal(f"{label}: the draft", of(win, "text"), kept)


def ca5(suite: Suite, expect: Expect) -> None:
    with suite.window() as win:
        agent = win.start(AGENT)
        open_box(win)
        write(win, "yes")
        agent.command("bp-off")
        sends_nothing(win, expect, agent)
        expect.equal("the draft", of(win, "text"), "yes")


def ca6(suite: Suite, expect: Expect) -> None:
    with suite.window({"compose_send_enter": True}) as win:
        agent = launched_agent(win)
        open_box(win)
        write(win, T)
        sends(win, expect, agent, P)


# ---------------------------------------------------------------- questions


def asking(win: PaneWindow) -> Program:
    """The agent with its hook question on the bar."""
    agent = win.start(AGENT)
    agent.command(f"ask {win.pane_of(0)}")
    need(wait(lambda: win.line_of("agent-question"), 8), "no question bar")
    time.sleep(0.5)
    return agent


def unanswered(expect: Expect, agent: Program, label: str) -> None:
    expect.that(agent.asked() is None, f"{label}: the hook ended ({agent.asked()}, {agent.answer()!r})")


def cq1(suite: Suite, expect: Expect) -> None:
    with suite.window() as win:
        agent = asking(win)
        open_box(win)
        note_is(win, expect, NOTE_ASKING)
        button_is(win, expect, "Paste", False)
        write(win, "yes")
        sends_nothing(win, expect, agent)
        unanswered(expect, agent, "after Ctrl+Enter")
        expect.equal("the draft", of(win, "text"), "yes")


def cq2(suite: Suite, expect: Expect) -> None:
    with suite.window() as win:
        agent = asking(win)
        open_box(win)
        mark = agent.mark()
        win.key("Return", "space", "y", "n", "Tab")
        time.sleep(1.5)
        unanswered(expect, agent, "Enter Space y n Tab")
        win.key("Escape")
        time.sleep(1.5)
        unanswered(expect, agent, "Esc")
        expect.equal("the program got", agent.received()[mark:], b"")
        open_box(win)
        clear(win)
        win.click_control(need(win.any_control("Yes"), "no Yes button on the bar"))
        need(wait(lambda: agent.asked() is not None, 8), "a click on Yes does not answer")
        win.key(CHORD)
        need(wait(lambda: of(win, "keyboard") is True, 3), "the box lacks the keyboard after the click")
        write(win, T)
        sends(win, expect, agent, P, "after the answer")


def cq3(suite: Suite, expect: Expect) -> None:
    with suite.window() as win:
        agent = win.start(AGENT)
        pane = win.pane_of(0)
        open_box(win)
        write(win, "yes")
        agent.command(f"ask {pane}")
        mark = agent.mark()

        need(wait(lambda: question_listed(win, pane), 8, 0.01), "the server never listed the question")
        win.x("key", SEND)
        expect.equal("the program got", agent.got_since(mark), b"")
        unanswered(expect, agent, "after Ctrl+Enter")


def cq4(suite: Suite, expect: Expect) -> None:
    window, log = acp_window(suite, "ask-run")
    with window as win:
        acp_start(win, "ask-run", "Run the test")
        fake = FakeLog(log)
        need(wait(lambda: any(l.get("msg", {}).get("method") == "session/request_permission"
                              for l in fake.lines() if l.get("dir") == "out"), 10), "no permission request")
        time.sleep(1)
        open_box(win)
        button_is(win, expect, "Send", False)
        write(win, "also check the docs")
        win.key(SEND)
        time.sleep(2)
        expect.equal("prompts", fake.prompts(), ["Run the test"])
        expect.equal("permission answers", fake.permission_responses(), [])


# ---------------------------------------------------------------- Blocks, the shell, other programs


def ck1(suite: Suite, expect: Expect) -> None:
    window, log = acp_window(suite, "echo-prompt")
    with window as win:
        acp_start(win, "echo-prompt", None)
        fake = FakeLog(log)
        sent = []
        for side, text in (("Blocks", T), ("Terminal", "second prompt")):
            if side == "Terminal":
                win.click_control(need(win.any_control("Terminal"), "no Terminal switch"))
                time.sleep(1)
            open_box(win)
            button_is(win, expect, "Send", True)
            write(win, text)
            win.key(SEND)
            sent.append(text)
            wait(lambda: fake.prompts() == sent, 8)
            time.sleep(1)
            expect.equal(f"{side}: prompts", fake.prompts(), sent)
            closed(win)
        expect.equal("the shell's input", win.input_text(), "")


def ck2(suite: Suite, expect: Expect) -> None:
    scenario = long_turn(suite)
    window, log = acp_window(suite, scenario)
    with window as win:
        acp_start(win, scenario, "go")
        fake = FakeLog(log)

        def turn_ends() -> list[float]:
            return [line["t"] for line in fake.lines()
                    if line.get("dir") == "out" and line.get("msg", {}).get("result", {}).get("stopReason")]

        need(wait(lambda: len(fake.prompts()) == 1, 8), "the first prompt did not arrive")
        open_box(win)
        note_is(win, expect, NOTE_TURN)
        button_is(win, expect, "Send", True)
        write(win, "queued")
        win.key(SEND)
        time.sleep(1.5)
        need(not turn_ends(), "the turn ended before the check could watch it")
        expect.equal("during the turn: prompts", fake.prompts(), ["go"])
        wait(lambda: fake.prompts() == ["go", "queued"], 30)
        time.sleep(2)
        expect.equal("after the turn: prompts", fake.prompts(), ["go", "queued"])
        asked, ends = fake.received("session/prompt"), turn_ends()
        expect.that(len(asked) == 2 and ends and asked[1]["t"] >= ends[0],
                    "the second prompt came before the first turn ended")


# ---------------------------------------------------------------- the shell, other programs


def type_at_prompt(win: PaneWindow, text: str) -> None:
    win.type(text)
    need(wait(lambda: win.input_text() == text, 5), f"the input holds {win.input_text()!r}")


def nothing_ran(win: PaneWindow, expect: Expect, text: str) -> None:
    expect.that(f"\n{text}\n" not in "\n" + win.pane_text(win.pane_of(0)) + "\n", f"{text!r} ran")


def cs1(suite: Suite, expect: Expect) -> None:
    with suite.window() as win:
        type_at_prompt(win, "echo one")
        open_box(win)
        expect.equal("the box opens with", of(win, "text"), "echo one")
        write(win, "\necho two")
        win.key("Escape")
        need(closed(win), "Esc does not close it")
        wait(lambda: win.input_text() == "echo one\necho two", 3)
        expect.equal("the input", win.input_text(), "echo one\necho two")
        time.sleep(1)
        nothing_ran(win, expect, "one")
        expect.equal("draft chips", chips(win), [])


def cs2(suite: Suite, expect: Expect) -> None:
    with suite.window() as win:
        open_box(win)
        button_is(win, expect, "Put in input", True)
        note_is(win, expect, NOTE_SHELL)
        write(win, "echo $((40+2))")
        win.key(SEND)
        expect.that(closed(win), "the box stays open")
        wait(lambda: win.input_text() == "echo $((40+2))", 3)
        expect.equal("the input", win.input_text(), "echo $((40+2))")
        time.sleep(2)
        nothing_ran(win, expect, "42")


def cs3(suite: Suite, expect: Expect) -> None:
    with suite.window({"compose_send_enter": True}) as win:
        open_box(win)
        button_is(win, expect, "Run", True)
        write(win, "echo $((40+2))")
        win.key(SEND)
        pane = win.pane_of(0)
        wait(lambda: "\n42\n" in "\n" + win.pane_text(pane) + "\n", 5)
        time.sleep(2)
        lines = win.pane_text(pane).split("\n")
        expect.equal("times 42 was printed", sum(line.strip() == "42" for line in lines), 1)


def cs4(suite: Suite, expect: Expect) -> None:
    with spelling_window(suite) as win:
        type_at_prompt(win, "echo wraping")
        open_box(win)
        time.sleep(1.5)
        expect.equal("marks", marks(win), [])
        expect.equal("the spelling bar", of(win, "spell"), None)


def cs5(suite: Suite, expect: Expect) -> None:
    with suite.window() as win:
        win.type("python3 -q")
        win.key("Return")
        need(wait(lambda: not win.at_prompt(), 5), "python did not start")
        need(wait(win.at_prompt, 10), "the input does not serve python")
        time.sleep(1.5)
        open_box(win)
        button_is(win, expect, "Put in input", True)
        write(win, "print(6*7)")
        win.key(SEND)
        wait(lambda: win.input_text() == "print(6*7)", 3)
        expect.equal("the input", win.input_text(), "print(6*7)")
        time.sleep(2)
        nothing_ran(win, expect, "42")
        win.key("Return")
        expect.that(wait(lambda: "\n42\n" in "\n" + win.pane_text(win.pane_of(0)) + "\n", 5),
                    "Enter did not run it")


def other(suite: Suite, expect: Expect, command: str, config: dict, text: str, want: bytes, label: str) -> None:
    with suite.window(config) as win:
        program = win.start(command)
        open_box(win)
        button_is(win, expect, "Paste", True)
        write(win, text)
        sends(win, expect, program, want, label)


def co1(suite: Suite, expect: Expect) -> None:
    other(suite, expect, "rawprog", {}, T, P, "setting off")


def co2(suite: Suite, expect: Expect) -> None:
    other(suite, expect, "rawprog", {"compose_send_enter": True}, T, P + b"\r", "setting on")


def co3(suite: Suite, expect: Expect) -> None:
    other(suite, expect, "rawprog --no-bp", {}, "yes now", b"yes now", "setting off")
    other(suite, expect, "rawprog --no-bp", {"compose_send_enter": True}, "yes now", b"yes now\r", "setting on")
    with suite.window() as win:
        program = win.start("rawprog --no-bp")
        open_box(win)
        win.set_clipboard("a\tb")
        win.key("ctrl+v")
        need(wait(lambda: of(win, "text") == "a\tb", 3), "the tab did not reach the box")
        sends_nothing(win, expect, program, "a line with a tab")


def co4(suite: Suite, expect: Expect) -> None:
    with suite.window() as win:
        program = win.start("rawprog --no-bp")
        open_box(win)
        write(win, "one\ntwo")
        sends_nothing(win, expect, program)
        note_is(win, expect, NOTE_TWO_LINES)


def typed_into_read(win: PaneWindow, expect: Expect, label: str) -> None:
    """Closes the box, types "pw1" Enter into the password read and checks that is all it got."""
    win.key("Escape")
    closed(win)
    win.type("pw1")
    win.key("Return")
    expect.equal(f"{label}: the password read got", password_got(win), b"pw1")


def cp1(suite: Suite, expect: Expect) -> None:
    for setting in (False, True):
        with suite.window({"compose_send_enter": setting}) as win:
            password_read(win)
            open_box(win)
            note_is(win, expect, NOTE_PASSWORD, f"setting {setting} note")
            write(win, "hunter2")
            win.key(SEND)
            time.sleep(2)
            expect.that(not (win.home / "pw.out").exists(), f"setting {setting}: the box sent a line")
            typed_into_read(win, expect, f"setting {setting}")


def cp2(suite: Suite, expect: Expect) -> None:
    with suite.window() as win:
        program = win.start("sh -c 'rawprog; " + PASSWORD_READ.replace("'", "'\\''") + "'", log="rawprog.log")
        open_box(win)
        write(win, "hunter2")
        program.command("quit")
        need(wait(lambda: win.command_input()["aside"] == "secret", 10), "the password read did not start")
        time.sleep(1)
        win.key(SEND)
        time.sleep(1.5)
        win.key(SEND)
        time.sleep(1.5)
        expect.that(not (win.home / "pw.out").exists(), "the box sent a line to the password read")
        typed_into_read(win, expect, "after two Ctrl+Enter")


def cp3(suite: Suite, expect: Expect) -> None:
    with suite.window() as win:
        _, program = exited_pane(win)
        open_box(win)
        write(win, "late text")
        program.command("quit")
        note_is(win, expect, NOTE_EXITED)
        sends_nothing(win, expect, program)
        expect.equal("the draft", of(win, "text"), "late text")


def ch1(suite: Suite, expect: Expect) -> None:
    with suite.window() as win:
        agent = win.start(AGENT)
        open_box(win)
        write(win, "keep this")
        agent.command("quit")
        button_is(win, expect, "Put in input", True)
        win.key(SEND)
        note_is(win, expect, NOTE_AGENT_ENDED, "after the first Ctrl+Enter")
        time.sleep(1.5)
        expect.that(box(win) is not None, "the first Ctrl+Enter closed the box")
        expect.equal("the input after the first Ctrl+Enter", win.input_text(), "")
        win.key(SEND)
        wait(lambda: win.input_text() == "keep this", 3)
        expect.equal("the input after the second", win.input_text(), "keep this")


def two_runs(suite: Suite, expect: Expect, first: str, second: str, then_sends: bool) -> None:
    with suite.window() as win:
        one = win.start(f"sh -c '{first} ~/a1.log; {second} ~/a2.log'", log="a1.log")
        two = Program(win.home / "a2.log")
        open_box(win)
        write(win, "one two")
        one.command("quit")
        need(wait(two.pid, 10), "the second program did not start")
        time.sleep(2)
        mark = two.mark()
        win.key(SEND)
        expect.equal("first Ctrl+Enter: the new program got", two.got_since(mark), b"")
        if then_sends:
            expect.that("Ctrl+Enter again" in str(of(win, "note")), f"the note: {of(win, 'note')!r}")
            sends(win, expect, two, b"\x1b[200~one two\x1b[201~", "second Ctrl+Enter")


def ch2(suite: Suite, expect: Expect) -> None:
    two_runs(suite, expect, AGENT, AGENT, True)


def ch3(suite: Suite, expect: Expect) -> None:
    two_runs(suite, expect, "rawprog", "rawprog2", False)


def cz1(suite: Suite, expect: Expect) -> None:
    with suite.window() as win:
        launched_agent(win)
        open_box(win)
        write(win, T)
        win.key(SEND)
        need(closed(win), "the box stays open after a send")
        time.sleep(1)
        open_box(win)
        expect.equal("reopened", of(win, "text"), "")
        expect.that(strip_label(win) in (None, "Compose"), f"strip: {strip_label(win)!r}")
        win.key("ctrl+z")
        wait(lambda: of(win, "text") == T, 3)
        expect.equal("after Ctrl+Z", of(win, "text"), T)


# ---------------------------------------------------------------- drafts


def drafts(win: PaneWindow) -> None:
    """One marker draft over the agent (closed), one over the shell (never run), one over a raw program (open)."""
    win.start(AGENT)
    open_box(win)
    write(win, MARKERS[0])
    win.key("Escape")
    need(closed(win), "Esc does not close it")
    win.open_tab()
    open_box(win)
    write(win, MARKERS[1])
    win.key("Escape")
    need(closed(win), "Esc does not close it")
    win.open_tab()
    win.start("rawprog")
    open_box(win)
    write(win, MARKERS[2])


def cd1(suite: Suite, expect: Expect) -> None:
    folder = suite.folder()
    win = PaneWindow(folder, suite.app, {}, fault=suite.fault, keep=suite.keep)
    try:
        need(wait(win.at_prompt, 20), "the command input takes the keys")
        drafts(win)
        time.sleep(5)
    finally:
        win.close()
    needles = [m.encode(enc) for m in MARKERS for enc in ("utf-8", "utf-16-le")]
    skipped = {win.record_path.name, "frames.csv"}
    found = []
    for path in win.work.rglob("*"):
        if path.is_file() and not path.is_symlink() and path.name not in skipped:
            data = path.read_bytes()
            found += [str(path.relative_to(win.work)) for needle in needles if needle in data]
    expect.equal("files holding a draft", sorted(set(found)), [])
    if not suite.keep:
        shutil.rmtree(folder, ignore_errors=True)


def cd2(suite: Suite, expect: Expect) -> None:
    with suite.window() as win:
        drafts(win)
        time.sleep(1)
        win.restart_window()
        count = len(win.workspace()["groups"])
        expect.equal("tabs after the restart", count, 3)
        for index in range(count):
            win.show_tab(index)
            expect.equal(f"tab {index + 1}: draft chips", chips(win), [])
            if box(win) is None:
                open_box(win)
            expect.equal(f"tab {index + 1}: the box", of(win, "text"), "")
            win.key("Escape")
            closed(win)


# ---------------------------------------------------------------- spelling


def cw1(suite: Suite, expect: Expect) -> None:
    with spelling_window(suite) as win:
        win.start(AGENT)
        open_box(win)
        write(win, CODE_TEXT)
        wait(lambda: marks(win) == ["zzqa", "zzqm"], 5)
        time.sleep(1)
        expect.equal("marked", marks(win), ["zzqa", "zzqm"])
        expect.that("2 misspelled" in str(of(win, "spell")), f"the bar: {of(win, 'spell')!r}")


def cw2(suite: Suite, expect: Expect) -> None:
    with spelling_window(suite) as win:
        win.start(AGENT)
        open_box(win)
        write(win, "fix the wordd")
        need(wait(lambda: marks(win) == ["wordd"], 5), f"marks {marks(win)}")
        win.key("F7")
        need(wait(lambda: suggestions(win), 3), "F7 lists nothing")
        expect.equal("first suggestion", suggestions(win)[0], "word")
        win.key("Down", "Up", "Return")
        wait(lambda: of(win, "text") == "fix the word", 3)
        expect.equal("after Enter", of(win, "text"), "fix the word")
        win.key("ctrl+z")
        wait(lambda: of(win, "text") == "fix the wordd", 3)
        expect.equal("after Ctrl+Z", of(win, "text"), "fix the wordd")
        win.key("F7")
        need(wait(lambda: suggestions(win), 3), "F7 lists nothing the second time")
        win.key("Escape")
        expect.that(wait(lambda: not suggestions(win), 3), "Esc leaves the list")
        expect.that(box(win) is not None, "the first Esc closed the box")
        win.key("Escape")
        expect.that(closed(win), "the second Esc leaves the box")


def cw3(suite: Suite, expect: Expect) -> None:
    def seed(work: Path) -> None:
        (work / "compose-words.txt").write_text("zzqk\n", encoding="utf-8")

    folder = suite.folder()
    home = folder / "scale-1" / "home"
    win = PaneWindow(folder, suite.app, {"compose_dictionary_dir": str(home / "dict")}, fault=suite.fault,
                     keep=suite.keep, files=dictionary(), before_start=seed)
    try:
        need(wait(win.at_prompt, 20), "the command input takes the keys")
        win.start(AGENT)
        open_box(win)
        write(win, "fix zzqk zzqa")
        wait(lambda: marks(win) == ["zzqa"], 5)
        time.sleep(1)
        expect.equal("marked", marks(win), ["zzqa"])
        win.key("ctrl+alt+a")
        words = Path(win.config_path).parent / "compose-words.txt"
        wait(lambda: words.read_text(encoding="utf-8") == "zzqk\nzzqa\n", 3)
        expect.equal("compose-words.txt", words.read_text(encoding="utf-8"), "zzqk\nzzqa\n")
        expect.that(wait(lambda: marks(win) == [], 3), f"still marked: {marks(win)}")
        win.restart_window()
        if box(win) is None:
            open_box(win)
        clear(win)
        write(win, "zzqa zzqk zzqz")
        wait(lambda: marks(win) == ["zzqz"], 5)
        time.sleep(1)
        expect.equal("marked after the restart", marks(win), ["zzqz"])
        line = need(next(iter(win.lines_of("compose-mark")), None), "no mark to right-click")
        left, top, width, height = line["box"]
        win.right_click(left + width // 2, top + height // 2)
        offered = suggestions(win)
        expect.that(any(label.startswith('Add "zzqz"') for label in offered), f"the menu offers {offered}")
    finally:
        win.close()
        if not suite.keep:
            shutil.rmtree(folder, ignore_errors=True)


def spelling_off(win: PaneWindow, expect: Expect, want: str | None, label: str = "") -> None:
    """The bar says spelling is off (exactly `want` when given); no marks and no count."""
    write(win, "fix the zzqa wraping")
    time.sleep(2)
    bar = str(of(win, "spell"))
    if want is None:
        expect.that("Spelling is off" in bar, f"{label}the bar: {bar!r}")
    else:
        expect.equal(f"{label}the bar", bar.split(" Settings")[0], want)
    expect.that("misspelled" not in bar, f"{label}the bar counts words: {bar!r}")
    expect.equal(f"{label}marks", marks(win), [])


def cw4(suite: Suite, expect: Expect) -> None:
    with spelling_window(suite, files={"dict/.keep": ""}) as win:
        agent = win.start(AGENT)
        open_box(win)
        spelling_off(win, expect, NO_DICTIONARY.format(folder=win.home / "dict"))
        expect.that(win.buttons(group="compose", label="Settings"), "no Settings button")
        win.key("F7")
        time.sleep(1)
        expect.equal("F7 lists", suggestions(win), [])
        clear(win)
        write(win, T)
        sends(win, expect, agent, P)


def cw5(suite: Suite, expect: Expect) -> None:
    broken = {"dict/en_US.aff": AFF, "dict/en_US.dic/not-a-file": ""}
    with spelling_window(suite, files=broken) as win:
        win.start(AGENT)
        open_box(win)
        spelling_off(win, expect, None)


def cw6(suite: Suite, expect: Expect) -> None:
    present = Path("/usr/share/hunspell/en_US.dic").exists()
    print(f"note: CW6 runs the {'installed dictionary' if present else 'missing dictionary'} case", flush=True)
    with suite.window() as win:
        win.start(AGENT)
        open_box(win)
        if present:
            write(win, "wraping wrapping")
            wait(lambda: marks(win) == ["wraping"], 8)
            time.sleep(1)
            expect.equal("marked", marks(win), ["wraping"])
        else:
            spelling_off(win, expect, NO_DICTIONARY.format(folder="/usr/share/hunspell"))


def cw7(suite: Suite, expect: Expect) -> None:
    with spelling_window(suite, compose_spell_check=False) as win:
        win.start(AGENT)
        open_box(win)
        write(win, "fix the zzqa")
        time.sleep(2)
        expect.equal("marks", marks(win), [])
        expect.equal("the bar", of(win, "spell"), None)


def cw8(suite: Suite, expect: Expect) -> None:
    # Each PKGBUILD makes three packages; the window's is the one with the compose box.
    for name, package in (("packaging/arch/PKGBUILD", "boltty"), ("packaging/arch-git/PKGBUILD", "boltty-git")):
        text = (REPO / name).read_text(encoding="utf-8")
        body = re.search(rf"^package_{package}\(\) \{{\n(.*?)^\}}", text, re.MULTILINE | re.DOTALL)
        text = body.group(1) if body else ""
        lists = {key: re.search(rf"^ *{key}=\((.*?)\)", text, re.MULTILINE | re.DOTALL)
                 for key in ("depends", "optdepends")}
        needed = lists["depends"].group(1) if lists["depends"] else ""
        optional = lists["optdepends"].group(1) if lists["optdepends"] else ""
        expect.that("'hunspell-en_us'" in needed, f"{name}: hunspell-en_us is not in depends")
        expect.that("hunspell-en_us" not in optional, f"{name}: hunspell-en_us is in optdepends")


def written(win: PaneWindow, key: str, value: object) -> bool:
    return win.config_values().get(key) == value


def removed(win: PaneWindow, key: str) -> bool:
    return key not in win.config_values()


def ct1(suite: Suite, expect: Expect) -> None:
    changes: dict[str, object] = {
        "compose_dictionary": "de_DE", "compose_dictionary_dir": "/srv/no-such-dictionaries"}
    with suite.window() as win:
        win.open_settings("Editor")
        for key, default in SETTINGS.items():
            found = win.settings_row(key)
            if found is None:
                expect.that(False, f"no row {key}")
                continue
            line, controls = found
            expect.equal(f"{key} default", line.get("default"), default)
            if key in changes:
                type_field(win, controls, str(changes[key]), key)
                want = changes[key]
            else:
                switch = need(next((c for c in controls if c.get("checked") is not None), None),
                              f"{key}: no switch")
                win.click_control(switch)
                want = not default
            wait(partial(written, win, key, want), 5)
            expect.equal(f"{key} written", win.config_values().get(key), want)
            time.sleep(1)
            row = win.settings_row(key)
            reset = reset_of(row[1]) if row else None
            if reset is None:
                expect.that(False, f"{key}: no Reset to default")
            else:
                win.click_control(reset)
                wait(partial(removed, win, key), 5)
                expect.that(key not in win.config_values(), f"{key}: reset leaves the key in the file")


# ---------------------------------------------------------------- editing


def carets(win: PaneWindow) -> int | None:
    return of(win, "cursors")


def selected(win: PaneWindow) -> list | None:
    return of(win, "selected")


def finding(win: PaneWindow) -> dict | None:
    return of(win, "find")


def expect_text(win: PaneWindow, expect: Expect, want: str, label: str) -> None:
    wait(lambda: of(win, "text") == want, 3)
    expect.equal(label, of(win, "text"), want)


def expect_carets(win: PaneWindow, expect: Expect, want: int, label: str) -> None:
    wait(lambda: carets(win) == want, 3)
    expect.equal(f"{label}: carets", carets(win), want)


def expect_selected(win: PaneWindow, expect: Expect, want: list, label: str) -> None:
    wait(lambda: selected(win) == want, 3)
    expect.equal(f"{label}: selected", selected(win), want)


def expect_find(win: PaneWindow, expect: Expect, want: dict | None, label: str) -> None:
    wait(lambda: finding(win) == want, 3)
    expect.equal(f"{label}: find", finding(win), want)


def click_at(win: PaneWindow, line: int, column: int, alt: bool = False) -> None:
    """A click (with Alt held when `alt`) on the boundary before column `column` (from 0) of line `line` (from 1)."""
    cell = need(of(win, "cell"), "the box records no cell size")
    left, top, _, _ = need(of(win, "text_box"), "the box records no text box")
    first = of(win, "top") or 0
    win.move(left + column * cell[0] + 1, top + (line - 1 - first) * cell[1] + cell[1] // 2)
    time.sleep(0.2)
    if alt:
        win.x("keydown", "alt")
    try:
        win.x("click", "1")
    finally:
        if alt:
            win.x("keyup", "alt")
    time.sleep(0.4)


def wrapped_rows_now(win: PaneWindow) -> tuple[int | None, int | None]:
    """(the box's recorded wrapped_rows, the rows 300 characters need at the box's width from its own measures):
    ceil(300 / floor(text_box width / cell width)). The text is one unbroken run, so every row but the last is full."""
    cell = of(win, "cell")
    text_box = of(win, "text_box")
    if not cell or not text_box or cell[0] <= 0 or text_box[2] < cell[0]:
        return of(win, "wrapped_rows"), None
    columns = text_box[2] // cell[0]
    return of(win, "wrapped_rows"), -(-300 // columns)


def ce1(suite: Suite, expect: Expect) -> None:
    line = "abcdefghij" * 30
    with suite.window() as win:
        agent = win.start(AGENT)
        open_box(win)
        win.set_clipboard(line)
        win.key("ctrl+v")
        need(wait(lambda: of(win, "bytes") == len(line), 5), f"the paste: {of(win, 'bytes')} bytes")
        expect.equal("bytes", of(win, "bytes"), 300)
        seen: dict[str, int | None] = {}
        before = (of(win, "text_box") or [0] * 4)[2]
        for name, width in (("wide", win.pw), ("narrow", 700)):
            win.x("windowsize", "--sync", win.wid, str(width), str(win.ph))
            if name == "narrow":
                # The record still holds the wide box until the window redraws at the new width.
                wait(lambda: (of(win, "text_box") or [0] * 4)[2] not in (0, before), 5)
            else:
                time.sleep(0.5)
            wait(lambda: wrapped_rows_now(win)[0] == wrapped_rows_now(win)[1] and wrapped_rows_now(win)[1], 3)
            recorded, wanted = wrapped_rows_now(win)
            expect.that(wanted is not None, f"{name}: the box records no cell size or text box")
            expect.equal(f"{name}: wrapped_rows at text width {(of(win, 'text_box') or [0] * 4)[2]}", recorded, wanted)
            seen[name] = recorded
            expect.that("\n" not in str(of(win, "text")), f"{name}: wrapping put a newline in the text")
        expect.that((seen["narrow"] or 0) > (seen["wide"] or 0), f"{seen['narrow']} rows narrow, {seen['wide']} wide")
        win.x("windowsize", "--sync", win.wid, str(win.pw), str(win.ph))
        time.sleep(1.5)
        mark = agent.mark()
        win.key(SEND)
        expect.equal("the paste", agent.got_since(mark, 0, 2.5), b"\x1b[200~" + line.encode() + b"\x1b[201~")


def ce2(suite: Suite, expect: Expect) -> None:
    with suite.window() as win:
        agent = win.start(AGENT)
        mark = agent.mark()
        open_box(win)
        write(win, "hello world")
        win.key(*["shift+Left"] * 5)
        expect_selected(win, expect, ["world"], "after Shift+Left x5")
        expect_carets(win, expect, 1, "after Shift+Left x5")
        win.key("BackSpace")
        expect_text(win, expect, "hello ", "after BackSpace")
        win.key("ctrl+z")
        expect_text(win, expect, "hello world", "after Ctrl+Z")
        win.key("ctrl+shift+z")
        expect_text(win, expect, "hello ", "after Ctrl+Shift+Z")
        win.key("ctrl+a")
        expect_selected(win, expect, ["hello "], "after Ctrl+A")
        win.type("x")
        expect_text(win, expect, "x", "after typing over the selection")
        win.key("ctrl+z")
        expect_text(win, expect, "hello ", "after Ctrl+Z over a replaced selection")
        expect.equal("the program got", agent.received()[mark:], b"")


def ce3(suite: Suite, expect: Expect) -> None:
    line = "foo bar foo baz foo"
    with suite.window() as win:
        agent = win.start(AGENT)
        mark = agent.mark()
        open_box(win)
        write(win, line)
        win.key("Home")
        for count, want in ((1, ["foo"]), (2, ["foo", "foo"]), (3, ["foo", "foo", "foo"]), (3, ["foo", "foo", "foo"])):
            win.key("ctrl+d")
            expect_carets(win, expect, count, f"Ctrl+D (carets {count})")
            expect_selected(win, expect, want, f"Ctrl+D (carets {count})")
        win.type("X")
        expect_text(win, expect, "X bar X baz X", "typing at three carets")
        expect_carets(win, expect, 3, "typing at three carets")
        win.key("ctrl+z")
        expect_text(win, expect, line, "one Ctrl+Z")
        expect.equal("the program got", agent.received()[mark:], b"")


def ce4(suite: Suite, expect: Expect) -> None:
    with suite.window() as win:
        agent = win.start(AGENT)
        mark = agent.mark()
        open_box(win)
        write(win, "alpha\nbeta\ngamma")
        expect_carets(win, expect, 1, "before the clicks")
        click_at(win, 1, 3, alt=True)
        click_at(win, 2, 2, alt=True)
        expect_carets(win, expect, 3, "after two Alt+clicks")
        win.type("-")
        expect_text(win, expect, "alp-ha\nbe-ta\ngamma-", "typing at three carets")
        click_at(win, 1, 1)
        expect_carets(win, expect, 1, "after a plain click")
        expect.equal("the program got", agent.received()[mark:], b"")


def ce5(suite: Suite, expect: Expect) -> None:
    with suite.window() as win:
        agent = win.start(AGENT)
        mark = agent.mark()
        open_box(win)
        write(win, "one\ntwo\nthree")
        win.key("Up")
        win.key("alt+Down")
        expect_text(win, expect, "one\nthree\ntwo", "Alt+Down on line 2")
        wait(lambda: (of(win, "caret") or [0])[0] == 3, 3)
        expect.equal("the caret's line", (of(win, "caret") or [0])[0], 3)
        win.key("alt+Up", "alt+Up")
        expect_text(win, expect, "two\none\nthree", "Alt+Up twice")
        win.key("alt+Up")
        expect_text(win, expect, "two\none\nthree", "Alt+Up on the first line")
        win.key("ctrl+Home", "Right", "shift+Down")
        expect_selected(win, expect, ["wo\no"], "a two line selection")
        win.key("alt+Down")
        expect_text(win, expect, "three\ntwo\none", "Alt+Down over two lines")
        expect_selected(win, expect, ["wo\no"], "the selection after the move")
        win.key("ctrl+End", "alt+Down")
        expect_text(win, expect, "three\ntwo\none", "Alt+Down on the last line")
        expect.equal("the program got", agent.received()[mark:], b"")


def ce6(suite: Suite, expect: Expect) -> None:
    line = "Foo foo FOO bar"
    with suite.window() as win:
        agent = win.start(AGENT)
        mark = agent.mark()
        open_box(win)
        write(win, line)
        win.key("ctrl+f")
        need(wait(lambda: finding(win) is not None, 3), "Ctrl+F opened no find widget")
        win.type("foo")
        expect_find(win, expect, {"query": "foo", "matches": 3, "current": 1}, "foo")
        expect_text(win, expect, line, "the draft while finding")
        for current in (2, 3, 1):
            win.key("Return")
            expect_find(win, expect, {"query": "foo", "matches": 3, "current": current}, f"Enter ({current})")
        win.key("shift+Return")
        expect_find(win, expect, {"query": "foo", "matches": 3, "current": 3}, "Shift+Enter")
        win.type("x")
        expect_find(win, expect, {"query": "foox", "matches": 0, "current": 0}, "foox")
        win.key("BackSpace")
        expect_find(win, expect, {"query": "foo", "matches": 3, "current": 1}, "BackSpace")
        expect_text(win, expect, line, "the draft after finding")
        win.key("Escape")
        expect_find(win, expect, None, "Esc")
        expect.that(box(win) is not None, "Esc closed the box with the find")
        win.key("ctrl+End", "shift+Left", "shift+Left", "shift+Left")
        expect_selected(win, expect, ["bar"], "bar selected")
        win.key("ctrl+f")
        expect_find(win, expect, {"query": "bar", "matches": 1, "current": 1}, "a selection seeds the find")
        expect.equal("the program got", agent.received()[mark:], b"")
        win.key("Escape", "Escape")
        need(closed(win), "a second Esc does not close the box")


def ce7(suite: Suite, expect: Expect) -> None:
    with suite.window() as win:
        agent = win.start(AGENT)
        mark = agent.mark()
        open_box(win)
        write(win, "one two\nthree")
        win.key("ctrl+a", "ctrl+Home", "shift+Right", "alt+Down", "ctrl+z", "ctrl+f")
        win.type("t")
        win.key("Return", "shift+Return", "Escape")
        expect.equal("the program got before sending", agent.received()[mark:], b"")
        text = str(of(win, "text"))
        want = b"\x1b[200~" + text.replace("\n", "\r").encode() + b"\x1b[201~"
        sends(win, expect, agent, want)


def ce8(suite: Suite, expect: Expect) -> None:
    line = "foo bar foo baz foo"
    with suite.window() as win:
        agent = launched_agent(win)
        mark = agent.mark()
        open_box(win)
        write(win, line)
        win.key("Home", "ctrl+d", "ctrl+d", "ctrl+d")
        expect_carets(win, expect, 3, "three Ctrl+D")
        win.key("ctrl+f")
        need(wait(lambda: finding(win) is not None, 3), "Ctrl+F opened no find widget")
        win.key("Escape")
        expect_find(win, expect, None, "first Esc")
        expect_carets(win, expect, 3, "first Esc")
        expect.that(box(win) is not None, "the first Esc closed the box")
        expect_text(win, expect, line, "first Esc")
        win.key("Escape")
        expect_carets(win, expect, 1, "second Esc")
        expect.that(box(win) is not None, "the second Esc closed the box")
        expect_text(win, expect, line, "second Esc")
        win.key("Escape")
        need(closed(win), "the third Esc does not close the box")
        expect.that(wait(lambda: strip_label(win) == "Compose \u00b7 draft", 3), f"strip: {strip_label(win)!r}")
        open_box(win)
        expect_text(win, expect, line, "reopened")
        expect.equal("the program got", agent.received()[mark:], b"")


CHECKS = {
    "F1": ("stand-in", f1), "F2": ("hook-question", f2), "F3": ("password-read", f3),
    "F4": ("exited-pane", f4), "F5": ("fake-acp", f5), "F6": ("paste-bytes", f6),
    "F7": ("large-paste", f7), "F8": ("low-window", f8),
    "F9": ("second-window", f9), "F10": ("settings-mechanics", f10), "F11": ("menu-and-palette", f11),
    "CB1": ("open-routes", cb1), "CB2": ("same-key", cb2), "CB3": ("terminal-shorter", cb3),
    "CB4": ("size", cb4), "CB5": ("keys-stay", cb5), "CB6": ("drafts-per-pane", cb6), "CB7": ("limits", cb7),
    "CA1": ("agent-paste", ca1), "CA2": ("agent-setting-on", ca2), "CA3": ("agent-ai-off", ca3),
    "CA4": ("agent-no-bp", ca4), "CA5": ("agent-bp-turns-off", ca5), "CA6": ("agent-launched", ca6),
    "CQ1": ("question-holds", cq1), "CQ2": ("keys-never-answer", cq2), "CQ3": ("question-race", cq3),
    "CQ4": ("card-holds", cq4), "CK1": ("blocks-send", ck1), "CK2": ("blocks-queue", ck2),
    "CS1": ("shell-one-text", cs1), "CS2": ("put-in-input", cs2), "CS3": ("run", cs3),
    "CS4": ("no-spelling-at-prompt", cs4), "CS5": ("served-program", cs5),
    "CO1": ("program-paste", co1), "CO2": ("program-enter", co2), "CO3": ("program-typed", co3),
    "CO4": ("program-two-lines", co4), "CP1": ("password-held", cp1), "CP2": ("password-appears", cp2),
    "CP3": ("exited-held", cp3), "CH1": ("agent-ends", ch1), "CH2": ("agent-restarts", ch2),
    "CH3": ("program-changes", ch3), "CZ1": ("after-send", cz1), "CD1": ("never-on-disk", cd1),
    "CD2": ("new-window-empty", cd2), "CW1": ("code-words", cw1), "CW2": ("suggest", cw2),
    "CW3": ("word-list", cw3), "CW4": ("no-dictionary", cw4), "CW5": ("broken-dictionary", cw5),
    "CW6": ("machine-dictionary", cw6), "CW7": ("spelling-off", cw7), "CW8": ("package", cw8),
    "CT1": ("settings", ct1),
    "CE1": ("wrap", ce1), "CE2": ("selection-undo", ce2), "CE3": ("ctrl-d", ce3), "CE4": ("alt-click", ce4),
    "CE5": ("move-lines", ce5), "CE6": ("find", ce6), "CE7": ("keys-stay-in-box", ce7), "CE8": ("esc-order", ce8),
}
FAULTS = (
    "compose-enter-to-agent", "compose-agent-launched-only", "compose-sends-into-question",
    "compose-types-unbracketed", "compose-sends-to-secret", "compose-no-recheck", "compose-keys-leak",
    "compose-passes-controls", "compose-two-drafts", "compose-saves-draft", "compose-covers-terminal",
    "compose-keeps-sent-text", "compose-claims-checked", "compose-spells-code", "compose-wrap-breaks",
    "compose-undo-clears", "compose-ctrl-d-single", "compose-alt-click-moves", "compose-move-line-copies",
    "compose-find-no-wrap", "compose-find-types-text", "compose-find-leaks", "compose-esc-closes-first",
)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    parser.add_argument("--app", default=os.environ.get("BOLTTY_BIN") or str(REPO / "target/release/boltty"))
    parser.add_argument("--fault", choices=FAULTS)
    parser.add_argument("--only", help="comma-separated check numbers")
    parser.add_argument("--keep", action="store_true")
    arguments = parser.parse_args()
    wanted = arguments.only.split(",") if arguments.only else list(CHECKS)
    if unknown := [number for number in wanted if number not in CHECKS]:
        parser.error(f"unknown checks: {unknown}")
    take_lock(Path(__file__).resolve(), sys.argv[1:])
    app = Path(arguments.app).resolve()
    if not app.is_file():
        print(f"gate-compose-box: FAIL no window binary at {app}")
        return 1
    suite = Suite(app, arguments.fault, arguments.keep, "cb")
    for number in wanted:
        name, check = CHECKS[number]
        suite.run(number, name, check)
    return suite.finish("gate-compose-box")


if __name__ == "__main__":
    sys.exit(main())
