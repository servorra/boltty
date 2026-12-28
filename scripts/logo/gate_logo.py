#!/usr/bin/env python3
"""Gate for Boltty's ASCII logo: `boltty-cli +logo`, the logo at a new install's first start, and its Settings row
(Marc, 2026-12-05: Y181 A as drawn, Y182 A the theme's yellows, Y183 A once at the very first run, Y178 B a row to turn
it off).

Usage: gate_logo.py [--app PATH] [--old-server PATH] [--only P1,F1,...] [--fault NAME] [--keep]

The expected values are read at run time, never typed in here: the art from assets/brand/ascii-logo-40.txt and
assets/brand/ascii-logo-20.txt, and the cell roles, the sparks, the timing and the colours from
scripts/logo/logo_spec.json (the approved mockup's tables, taken from it once). The gate prints their sha256 first. The
names it uses: `+logo [--config PATH] [--then PROGRAM ARGS...]`,
SGR 93 for the bolt's upper arm, 33 for the rest, 90 for the tile, 39 for the cursor; the setting first_start_logo
(default true) on Settings > General as "Logo at first start"; BOLTTY_APPEARANCE=dark|light in panes; the marker
$XDG_STATE_HOME/boltty/first-start-logo; the owner hello's "logo_first": true when the server takes run's logo_first.

How `+logo` is read (P checks): it runs on a pseudo-terminal of a set size in a private HOME and XDG folders. Every
byte it writes is kept with its time, and a small terminal model turns them into a screen of cells, each with its
character and foreground (a palette index from SGR 30-37, 90-97 or 38;5;n, or the default). An escape sequence the
model does not know, a direct colour, bold or a background makes the check fail and name it. The tile's top left is
found on the screen by its corner; rows and columns below count from there, as in the mockup. A cell's role is the
mockup's role(): a tile character, the cursor (at or after the cursor row and column), the upper arm (above its last
row) or the lower bolt. Expected colours: upper 11, lower 3, tile 8, cursor the default.

Expected results, fixed before the build:
  P1 size-40       pty 80x24, NO_COLOR=1: the output, CR LF read as LF, is exactly an empty line, the 18 lines of the
                   40 column art and an empty line; no ESC byte; exit 0 within 0.3 s.
  P2 size-20       pty 39x30 and pty 80x19, NO_COLOR=1: the same with the 9 lines of the 20 column art.
  P3 too-narrow    pty 19x30: no output, exit 0.
  P4 pipe          stdout a pipe, no NO_COLOR: exactly P1's text, no ESC byte, exit 0 within 0.3 s (no terminal, so
                   no size: the 40 column art).
  P5 animations-off pty 80x24, `--config` a settings file with animations false: exit within 0.3 s, at most 3 writes,
                   the final screen the still picture (P8's rule).
  P6 sequence      pty 80x24, nothing typed, no BOLTTY_APPEARANCE: exit between 2.5 and 3.0 s; between 20 and 80
                   writes (writes under 5 ms apart count as one). Screens: at 0.06 s every inked bolt cell (the art's
                   bolt rows) colour 8; at 0.55 s the bolt rows above row 8 lit (upper 11, lower 3), rows from 11 on
                   colour 8, and one row between 8 and 10 a gap (each of its inked cells blank); at 1.07 s the first
                   spread of sparks (the mockup's SPARKS[40][0]) drawn in colour 11; from 2.0 s none of the spark
                   cells of either spread inked.
  P7 appearance    as P6 with BOLTTY_APPEARANCE=dark: at 0.55 s one row between 8 and 10 has every inked cell drawn
                   with the art's character in the default colour (the charge's front in the text colour).
  P8 still         P6's final screen: every cell's character as the 40 column art, colours by role, no bold, no
                   background; CSI ?25l before the first cell drawn and CSI ?25h after the last.
  P9 key           pty 80x24, `bash -c '+logo; IFS= read -r line; printf "got[%s]\\n" "$line"'`, "abc" and Enter typed
                   0.5 s in: CSI ?25h within 0.3 s of the key, the art still as P8 above it, then "got[abc]".
  P10 ctrl-c       pty 80x24, Ctrl+C 0.5 s in: CSI ?25h within 0.3 s, the still picture, the process gone within 0.5 s.
  P11 resize       pty 80x24 resized to 100x30 0.5 s in: CSI ?25h within 0.3 s, the 40 column still picture.
  P12 then         pty 80x24, `+logo --then printf then-ran-5`: after the CSI ?25h, "then-ran-5" is printed, exit 0.
  F1 first-run     a new install (fresh home, no marker), default window: within 5 s the first tab's text holds the
                   40 column art's 18 lines (trailing blanks aside), top to bottom, each from column 0; 4 s later
                   `echo f1-ready-3` gives a block with output "f1-ready-3" within 5 s; the marker exists.
  F2 once          a new window and server with F1's state folder (the marker there): no row of the first tab's text
                   is the art's first line, 5 s after the window shows.
  F3 second-tab    F1's window, Ctrl+Shift+T: the second tab's text holds no row of the art.
  F4 row-off       a new install with first_start_logo false: no art in the first tab after 5 s; the shell runs
                   `echo f4-ready-4`.
  F5 key           a new install, twice. Editor input (the default), `echo logo-key-7` and Return typed 0.5 s after the
                   window shows: what is typed waits for the first prompt and runs there (the logo need not end
                   early), so within 5 s a block `echo logo-key-7` with output `logo-key-7`. Classic
                   input: the line goes to the pane (owner API input, as the classic input passes keys) the moment the
                   40 column art's first row is on the first tab, from a watcher that starts with the window, so it
                   reaches the logo while it plays (the window's first frame can come after the 2.6 s); its first key
                   ends the logo and is not lost: the same block within 5 s. When the art was not seen, or the line went
                   in more than 0.5 s after it, the check cannot judge and fails as such.
  F6 not-command   after F1: no block's command holds "logo"; after `clear`, no row of the shown screen is the art's.
  F7 colours       F1 in the dark theme and a new install in the light theme: the middle of an upper cell's ink is the
                   theme file's ansi 11, a lower cell's ansi 3, a tile cell's (on the line of "─") ansi 8, each within
                   8 per channel.
  F8 old-server    with --old-server (a build from before logo_first, such as v2.0.0-dev.52): a new install's window
                   on that server shows no art and its first tab runs `echo f8-ready-8`; the window sent no logo_first.
  S1 row           Settings > General: the settings-row of first_start_logo, label "Logo at first start", description
                   "Shows Boltty's logo above the prompt in the first tab." (the switch control's label and the
                   settings-row-description's text of the row whose key is first_start_logo), the switch checked with
                   no key in the file.
  S2 row-writes    S1's switch clicked: the file holds first_start_logo false; clicked again: true.
  S3 row-reset     after S2, the switch clicked off again (false: the row differs from its default, so it offers
                   "Reset to default"), then its "Reset to default": no first_start_logo in the file, the switch
                   checked.

Planted faults (a boltty built with control-faults, BOLTTY_CONTROL_FAULT), each with the checks it must fail:
  logo-every-start                the marker is ignored                                         F2
  logo-setting-ignored            first_start_logo off still shows it                           F4
  logo-reads-key                  the key that ends the logo is read and lost                   P9 F5
  logo-no-then                    the program after --then is not started                       P12 F1
  logo-always-colour              colour even with NO_COLOR or a pipe                           P1 P4
  logo-ignores-animations         it plays with animations off                                  P5
  logo-appearance-ignored         the front is always a gap                                     P7
  logo-first-sent-to-old-server   logo_first sent without the capability                        F8
  logo-wrong-art                  one cell of the art changed                                   P1 P8 F1
  logo-picks-40                   the 40 column art whatever the size                           P2 P3
  logo-colours-swapped            the upper arm 33 and the rest 93                              P8 F7
  logo-never-stops                the sequence starts again after 2.6 s                         P6
  logo-cursor-left-hidden         no CSI ?25h at the end                                        P8 P9 P10 P11
  logo-every-tab                  every new tab shows it                                        F3
  logo-reset-writes-default       Reset to default writes the default instead of removing it    S3

Prints one "PASS Xn name" or "FAIL Xn name: why" line per check, then PASS (exit 0) or FAIL (exit 1).
"""

import codecs
import fcntl
import hashlib
import json
import os
import select
import shutil
import signal
import struct
import subprocess
import sys
import tempfile
import termios
import threading
import time
import xml.etree.ElementTree as ET
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
for folder in ("side-tabs", "window-chrome", "terminal-pane", "ai-help"):
    sys.path.insert(0, str(HERE.parent / folder))

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(arg("--app", REPO / "target/release/boltty")).resolve()
# +logo is a command: it runs from the commands' program beside the window.
CLI = APP.with_name("boltty-cli")
OLD_SERVER = arg("--old-server")
FAULT = arg("--fault")
KEEP = "--keep" in ARGS
ART_DIR = REPO / "assets/brand"
SPEC_FILE = HERE / "logo_spec.json"
ORDER = [
    "P1",
    "P2",
    "P3",
    "P4",
    "P5",
    "P6",
    "P7",
    "P8",
    "P9",
    "P10",
    "P11",
    "P12",
    "F1",
    "F2",
    "F3",
    "F4",
    "F5",
    "F6",
    "F7",
    "F8",
    "S1",
    "S2",
    "S3",
]
ONLY = [n.strip() for n in arg("--only", ",".join(ORDER)).split(",") if n.strip()]
NAMES = {
    "P1": "size-40",
    "P2": "size-20",
    "P3": "too-narrow",
    "P4": "pipe",
    "P5": "animations-off",
    "P6": "sequence",
    "P7": "appearance",
    "P8": "still",
    "P9": "key",
    "P10": "ctrl-c",
    "P11": "resize",
    "P12": "then",
    "F1": "first-run",
    "F2": "once",
    "F3": "second-tab",
    "F4": "row-off",
    "F5": "key",
    "F6": "not-command",
    "F7": "colours",
    "F8": "old-server",
    "S1": "row",
    "S2": "row-writes",
    "S3": "row-reset",
}
KEY = "first_start_logo"
ROW_LABEL = "Logo at first start"
ROW_TEXT = "Shows Boltty's logo above the prompt in the first tab."
QUICK = 0.3
COLOUR_TOLERANCE = 8
TILE = "╭╮╰╯─│"

results = {}


def check(number, passed, why=""):
    if number in results:
        return
    results[number] = passed
    print(
        f"PASS {number} {NAMES[number]}"
        if passed
        else f"FAIL {number} {NAMES[number]}: {why}",
        flush=True,
    )


# ---------------------------------------------------------------- the spec


def spec():
    art = {
        size: (ART_DIR / f"ascii-logo-{size}.txt")
        .read_text(encoding="utf-8")
        .rstrip("\n")
        .split("\n")
        for size in (40, 20)
    }
    tables = json.loads(SPEC_FILE.read_text(encoding="utf-8"))
    return (
        art,
        tables["parts"],
        tables["sparks"],
        tables["time"],
        tables["bolt_rows"],
        tables["colours"],
    )


ART, PARTS, SPARKS, TIMING, BOLT, COLOURS = spec()


def role(size, row, col, char):
    part = PARTS[str(size)]
    if char in TILE:
        return "tile"
    if row >= part["cursorRow"] and col >= part["cursorCol"]:
        return "cursor"
    return "upper" if row < part["upper"] else "lower"


WANT = COLOURS


def as_text(size):
    return "\n" + "".join(line + "\n" for line in ART[size]) + "\n"


# ---------------------------------------------------------------- a small terminal


class Screen:
    """Enough of a terminal to read what +logo draws: cells with a character and a foreground."""

    def __init__(self, rows, cols):
        self.rows, self.cols = rows, cols
        self.cells = [[(" ", None) for _ in range(cols)] for _ in range(rows)]
        self.r = self.c = 0
        self.fg, self.saved, self.unknown = None, (0, 0), []
        self.cursor_events = []  # ("l"|"h", write index)

    def feed(self, text, index=0):
        i = 0
        while i < len(text):
            ch = text[i]
            if ch == "\x1b":
                i = self.escape(text, i + 1, index)
                continue
            if ch == "\r":
                self.c = 0
            elif ch == "\n":
                self.down()
            elif ch == "\b":
                self.c = max(0, self.c - 1)
            elif ch >= " ":
                if self.c >= self.cols:
                    self.c = 0
                    self.down()
                self.cells[self.r][self.c] = (ch, self.fg)
                self.c += 1
            i += 1

    def down(self):
        if self.r == self.rows - 1:
            self.cells.pop(0)
            self.cells.append([(" ", None) for _ in range(self.cols)])
        else:
            self.r += 1

    def escape(self, text, i, index):
        if i >= len(text):
            return i
        if text[i] == "7":
            self.saved = (self.r, self.c)
            return i + 1
        if text[i] == "8":
            self.r, self.c = self.saved
            return i + 1
        if text[i] != "[":
            self.unknown.append("ESC " + text[i])
            return i + 1
        j = i + 1
        while j < len(text) and not ("@" <= text[j] <= "~"):
            j += 1
        if j >= len(text):
            return j
        params, final = text[i + 1 : j], text[j]
        self.csi(params, final, index)
        return j + 1

    def csi(self, params, final, index):
        private = params.startswith("?")
        numbers = (
            [int(p) if p.isdigit() else None for p in params.lstrip("?").split(";")]
            if params
            else []
        )
        n = numbers[0] if numbers and numbers[0] else 1
        if private and final in "hl" and numbers == [25]:
            self.cursor_events.append((final, index))
        elif private:
            self.unknown.append(f"CSI {params}{final}")
        elif final == "A":
            self.r = max(0, self.r - n)
        elif final == "B":
            self.r = min(self.rows - 1, self.r + n)
        elif final == "C":
            self.c = min(self.cols - 1, self.c + n)
        elif final == "D":
            self.c = max(0, self.c - n)
        elif final == "G":
            self.c = min(self.cols - 1, n - 1)
        elif final == "d":
            self.r = min(self.rows - 1, n - 1)
        elif final in "Hf":
            row = numbers[0] if numbers and numbers[0] else 1
            col = numbers[1] if len(numbers) > 1 and numbers[1] else 1
            self.r, self.c = min(self.rows - 1, row - 1), min(self.cols - 1, col - 1)
        elif final == "K":
            mode = numbers[0] if numbers and numbers[0] is not None else 0
            span = {
                0: range(self.c, self.cols),
                1: range(self.c + 1),
                2: range(self.cols),
            }.get(mode, ())
            for col in span:
                self.cells[self.r][col] = (" ", None)
        elif final == "J":
            mode = numbers[0] if numbers and numbers[0] is not None else 0
            rows = {
                0: range(self.r + 1, self.rows),
                1: range(self.r),
                2: range(self.rows),
            }.get(mode, ())
            for row in rows:
                self.cells[row] = [(" ", None) for _ in range(self.cols)]
            if mode == 0:
                for col in range(self.c, self.cols):
                    self.cells[self.r][col] = (" ", None)
        elif final == "s":
            self.saved = (self.r, self.c)
        elif final == "u":
            self.r, self.c = self.saved
        elif final == "m":
            self.sgr(numbers or [0])
        else:
            self.unknown.append(f"CSI {params}{final}")

    def sgr(self, numbers):
        k = 0
        while k < len(numbers):
            p = numbers[k] or 0
            if p == 0:
                self.fg = None
            elif 30 <= p <= 37:
                self.fg = p - 30
            elif 90 <= p <= 97:
                self.fg = p - 90 + 8
            elif p == 39:
                self.fg = None
            elif p == 22:
                pass
            elif p == 38 and k + 2 < len(numbers) and numbers[k + 1] == 5:
                self.fg = numbers[k + 2]
                k += 2
            else:
                self.unknown.append(f"SGR {p}")
                if p == 38:
                    break
            k += 1

    def tile_origin(self):
        for r, row in enumerate(self.cells):
            for c, (ch, _) in enumerate(row):
                if ch == "╭":
                    return r, c
        return None

    def grid(self, size):
        """The art's cells from the tile's top left: [[(char, fg)]], or None when there is no tile."""
        origin = self.tile_origin()
        if origin is None:
            return None
        r0, c0 = origin
        height = len(ART[size])
        if r0 + height > self.rows or c0 + size > self.cols:
            return None
        return [row[c0 : c0 + size] for row in self.cells[r0 : r0 + height]]


class Run:
    """One +logo run on a pseudo-terminal: its writes with their times, and a way to replay them."""

    def __init__(self, argv, cols=80, rows=24, env=None, actions=(), limit=8.0):
        self.cols, self.rows = cols, rows
        master, slave = os.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))

        start = time.monotonic()
        # setsid -c makes the pseudo-terminal the child's controlling terminal, as a terminal's own shell has it,
        # so Ctrl+C and a resize reach it as signals.
        process = subprocess.Popen(
            ["setsid", "-c", *argv],
            stdin=slave,
            stdout=slave,
            stderr=slave,
            env=env,
            close_fds=True,
        )
        os.close(slave)
        self.writes, self.action_times = [], {}
        pending = sorted(actions, key=lambda a: a[0])
        while True:
            now = time.monotonic() - start
            while pending and pending[0][0] <= now:
                _at, name, action = pending.pop(0)
                self.action_times[name] = time.monotonic() - start
                action(master)
            if now > limit:
                process.kill()
                break
            ready, _, _ = select.select([master], [], [], 0.005)
            if ready:
                try:
                    data = os.read(master, 65536)
                except OSError:
                    data = b""
                if not data:
                    break
                self.writes.append((time.monotonic() - start, data))
            elif process.poll() is not None and not pending:
                # Drain what is left, then stop.
                ready, _, _ = select.select([master], [], [], 0.05)
                if not ready:
                    break
        process.wait(timeout=5)
        self.ended = time.monotonic() - start
        self.code = process.returncode
        os.close(master)

    def bytes(self):
        return b"".join(data for _, data in self.writes)

    def text(self):
        return self.bytes().decode("utf-8", errors="replace")

    def screen(self, until=None):
        """The screen as drawn by the writes made before `until` seconds (all of them by default)."""
        screen = Screen(self.rows, self.cols)
        decoder = codecs.getincrementaldecoder("utf-8")(errors="replace")
        for index, (at, data) in enumerate(self.writes):
            if until is not None and at > until:
                break
            screen.feed(decoder.decode(data), index)
        return screen

    def groups(self):
        """How many writes, those under 5 ms apart counted as one."""
        count, last = 0, None
        for at, _ in self.writes:
            if last is None or at - last >= 0.005:
                count += 1
            last = at
        return count

    def time_of(self, marker):
        """When the write holding `marker` (bytes) was made, or None."""
        for at, data in self.writes:
            if marker in data:
                return at
        return None


def home_env(work, extra=None):
    for name in ("home", "config", "state", "data", "cache", "runtime"):
        (work / name).mkdir(parents=True, exist_ok=True, mode=0o700)
    env = {
        k: v
        for k, v in os.environ.items()
        if not k.startswith(("XDG_", "BOLTTY", "NO_COLOR", "COLORTERM"))
    }
    env.update(
        HOME=str(work / "home"),
        XDG_CONFIG_HOME=str(work / "config"),
        XDG_STATE_HOME=str(work / "state"),
        XDG_DATA_HOME=str(work / "data"),
        XDG_CACHE_HOME=str(work / "cache"),
        XDG_RUNTIME_DIR=str(work / "runtime"),
        TERM="xterm-256color",
    )
    if FAULT:
        env["BOLTTY_CONTROL_FAULT"] = FAULT
    env.update(extra or {})
    return env


def still_problems(grid, size):
    """What differs from the still picture: characters and colours by role."""
    wrong = []
    if grid is None:
        return ["no tile on the screen"]
    for r, line in enumerate(ART[size]):
        for c, want in enumerate(line):
            got, fg = grid[r][c]
            if got != want:
                wrong.append(f"row {r} column {c} is {got!r}, want {want!r}")
            elif want != " " and fg != WANT[role(size, r, c, want)]:
                wrong.append(
                    f"row {r} column {c} {want!r} has colour {fg}, want {WANT[role(size, r, c, want)]}"
                )
    return wrong[:6]


def bolt_cells(size, row):
    return [
        (c, ch)
        for c, ch in enumerate(ART[size][row])
        if ch != " " and ch not in TILE and role(size, row, c, ch) in ("upper", "lower")
    ]


# ---------------------------------------------------------------- the P checks


def p_runs(work):
    logo = [str(CLI), "+logo"]
    plain = lambda w: home_env(w, {"NO_COLOR": "1"})

    if want("P1") or want("P4"):
        run = Run(logo, 80, 24, plain(work / "p1"))
        text = run.text().replace("\r\n", "\n")
        ok = text == as_text(40) and "\x1b" not in text and run.code == 0
        check(
            "P1",
            ok,
            f"exit {run.code}, output {text[:120]!r}... (want the 40 column art between empty lines)",
        )
    if want("P2"):
        wrong = []
        for cols, rows in ((39, 30), (80, 19)):
            run = Run(logo, cols, rows, plain(work / f"p2-{cols}"))
            text = run.text().replace("\r\n", "\n")
            if text != as_text(20) or "\x1b" in text:
                wrong.append(f"{cols}x{rows}: {text[:80]!r}")
        check("P2", not wrong, "; ".join(wrong))
    if want("P3"):
        run = Run(logo, 19, 30, home_env(work / "p3"))
        check(
            "P3",
            run.bytes() == b"" and run.code == 0,
            f"exit {run.code}, output {run.bytes()[:80]!r}",
        )
    if want("P4"):
        start = time.monotonic()
        done = subprocess.run(
            logo,
            env=home_env(work / "p4"),
            capture_output=True,
            stdin=subprocess.DEVNULL,
            timeout=10,
            check=False,
        )
        took = time.monotonic() - start
        text = done.stdout.decode("utf-8", errors="replace")
        check(
            "P4",
            text == as_text(40) and done.returncode == 0 and took <= QUICK,
            f"exit {done.returncode} after {took:.2f} s, output {text[:80]!r}",
        )
    if want("P5"):
        config = work / "p5.xml"
        config.write_text(
            '<?xml version="1.0"?>\n<boltty version="1">\n  <animations>false</animations>\n</boltty>\n'
        )
        run = Run(logo + ["--config", str(config)], 80, 24, home_env(work / "p5"))
        screen = run.screen()
        wrong = still_problems(screen.grid(40), 40) + screen.unknown
        check(
            "P5",
            run.ended <= QUICK + 0.2 and run.groups() <= 3 and not wrong,
            f"ended after {run.ended:.2f} s in {run.groups()} writes; {wrong}",
        )
    if any(want(n) for n in ("P6", "P8")):
        run = Run(logo, 80, 24, home_env(work / "p6"))
        sequence_checks(run)
    if want("P7"):
        run = Run(logo, 80, 24, home_env(work / "p7", {"BOLTTY_APPEARANCE": "dark"}))
        check(
            "P7",
            front_row(run.screen(0.55), dark=True),
            "no row between 8 and 10 drawn as the text colour front",
        )
    if want("P9"):
        script = f'"{CLI}" +logo; IFS= read -r line; printf "got[%s]\\n" "$line"'
        run = Run(
            ["bash", "--norc", "-c", script],
            80,
            24,
            home_env(work / "p9"),
            actions=[(0.5, "key", lambda m: os.write(m, b"abc\r"))],
        )
        ended(
            run, "P9", "key", extra=("got[abc]" in run.text(), "no got[abc] after it")
        )
    if want("P10"):
        run = Run(
            logo,
            80,
            24,
            home_env(work / "p10"),
            actions=[(0.5, "key", lambda m: os.write(m, b"\x03"))],
        )
        ended(
            run,
            "P10",
            "key",
            extra=(
                run.ended - run.action_times.get("key", 0) <= 0.5,
                "still running 0.5 s on",
            ),
        )
    if want("P11"):

        def resize(master):
            fcntl.ioctl(master, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 100, 0, 0))

        run = Run(logo, 80, 24, home_env(work / "p11"), actions=[(0.5, "key", resize)])
        run.cols, run.rows = 100, 30
        ended(run, "P11", "key")
    if want("P12"):
        run = Run(
            logo + ["--then", "printf", "then-ran-5"], 80, 24, home_env(work / "p12")
        )
        shown_at = run.time_of(b"\x1b[?25h")
        after = run.text().split("\x1b[?25h")[-1] if shown_at is not None else ""
        check(
            "P12",
            "then-ran-5" in after and run.code == 0,
            f"exit {run.code}, after the logo {after[-80:]!r}",
        )


def want(number):
    return number in ONLY


def front_row(screen, dark):
    """Whether a bolt row between 8 and 10 is the charge's front: drawn in the default colour (dark) or blank (gap)."""
    grid = screen.grid(40)
    if grid is None:
        return False
    for row in (8, 9, 10):
        cells = bolt_cells(40, row)
        if not cells:
            continue
        if dark and all(grid[row][c] == (ch, None) for c, ch in cells):
            return True
        if not dark and all(grid[row][c][0] == " " for c, _ in cells):
            return True
    return False


def sequence_checks(run):
    wrong = []
    if not 2.5 <= run.ended <= 3.0:
        wrong.append(f"ended after {run.ended:.2f} s (want 2.5 to 3.0)")
    if not 20 <= run.groups() <= 80:
        wrong.append(f"{run.groups()} writes (want 20 to 80)")
    top, tip = BOLT[str(40)]
    first = run.screen(0.06).grid(40)
    if first is None:
        wrong.append("no tile drawn by 0.06 s")
    else:
        off = [
            (r, c)
            for r in range(top, tip + 1)
            for c, _ in bolt_cells(40, r)
            if first[r][c][1] != 8
        ]
        if off:
            wrong.append(f"at 0.06 s bolt cells not colour 8: {off[:4]}")
    mid = run.screen(0.55).grid(40)
    if mid is None:
        wrong.append("no tile at 0.55 s")
    else:
        for r in range(top, 8):
            for c, ch in bolt_cells(40, r):
                if mid[r][c] != (ch, WANT[role(40, r, c, ch)]):
                    wrong.append(
                        f"at 0.55 s row {r} column {c} is {mid[r][c]}, want lit"
                    )
                    break
        for r in range(11, tip + 1):
            for c, ch in bolt_cells(40, r):
                if mid[r][c][1] != 8:
                    wrong.append(
                        f"at 0.55 s row {r} column {c} has colour {mid[r][c][1]}, want 8 (not reached)"
                    )
                    break
        if not front_row(run.screen(0.55), dark=False):
            wrong.append("at 0.55 s no row between 8 and 10 is the gap front")
    sparked = run.screen(1.07).grid(40)
    if sparked is not None:
        for r, c, ch in SPARKS["40"][0]:
            if sparked[r][c] != (ch, 11):
                wrong.append(
                    f"at 1.07 s spark row {r} column {c} is {sparked[r][c]}, want ({ch!r}, 11)"
                )
    for at in (2.0, run.ended):
        late = run.screen(at).grid(40)
        if late is not None:
            for spread in SPARKS["40"]:
                for r, c, _ in spread:
                    if late[r][c][0] != " ":
                        wrong.append(f"at {at:.2f} s a spark at row {r} column {c}")
    if run.writes and run.writes[-1][0] > run.ended:
        wrong.append("written after it ended")
    check("P6", not wrong, "; ".join(wrong[:6]))
    if want("P8"):
        screen = run.screen()
        problems = still_problems(screen.grid(40), 40) + screen.unknown
        events = [kind for kind, _ in screen.cursor_events]
        if not events or events[0] != "l" or events[-1] != "h":
            problems.append(
                f"cursor hidden and shown as {events} (want ?25l first and ?25h last)"
            )
        check("P8", not problems, "; ".join(problems[:6]))


def ended(run, number, action, extra=(True, "")):
    at = run.action_times.get(action)
    shown_at = run.time_of(b"\x1b[?25h")
    wrong = []
    if at is None:
        wrong.append(
            "the run had ended before the key was due (the logo did not last 0.5 s)"
        )
    elif shown_at is not None and shown_at < at:
        wrong.append(
            f"the logo had already ended ({shown_at:.2f} s) before the key at {at:.2f} s"
        )
    elif shown_at is None or shown_at - at > QUICK:
        wrong.append(
            f"?25h {'never' if shown_at is None else f'{shown_at - at:.2f} s after the key'}"
        )
    screen = run.screen()
    wrong += still_problems(screen.grid(40), 40) + screen.unknown
    if not extra[0]:
        wrong.append(extra[1])
    check(number, not wrong, "; ".join(wrong[:6]))


# ---------------------------------------------------------------- the window checks


def line_ran(win, pane, seconds=5.0):
    """Whether a block `echo logo-key-7` with output `logo-key-7` shows within `seconds`."""
    from pane_api import blocks

    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        if any(
            (b.get("command") or "").strip() == "echo logo-key-7"
            and (b.get("output") or "").strip() == "logo-key-7"
            for b in blocks(win, pane)
        ):
            return True
        time.sleep(0.2)
    return False


def block_list(win, pane):
    from pane_api import blocks

    return [(b.get("command"), b.get("output")) for b in blocks(win, pane)]


def type_during_logo(folder, record, limit=20.0):
    """Waits for the window's server socket in `folder`, then for the 40 column art's first row on the first tab, and
    sends `echo logo-key-7` and Enter to that pane through the owner API at once. Records the times (art_at,
    typed_at, from the same clock) or why it could not."""
    import base64

    from chrome_harness import Conn

    sock, deadline = folder / "window.sock", time.monotonic() + limit
    token = Path(str(sock) + ".owner")
    try:
        while not (sock.exists() and token.exists()):
            if time.monotonic() > deadline:
                record["why"] = "no server socket"
                return
            time.sleep(0.02)
        conn = Conn(sock)
        conn.call(3, "auth", token=token.read_text().strip())
        first = ART[40][0].rstrip()
        while time.monotonic() < deadline:
            tabs = conn.call(1, "list_tabs")["tabs"]
            if tabs:
                tab = tabs[0]
                pane = (
                    tab.get("tab_id", tab.get("id")) if isinstance(tab, dict) else tab
                )
                lines = conn.call(
                    4, "screen", tab_id=pane, history_offset=0, history_limit=64
                )["lines"]
                if any(
                    (r if isinstance(r, str) else r.get("text", "")).rstrip() == first
                    for r in lines
                ):
                    record["art_at"] = time.monotonic()
                    data = base64.b64encode(b"echo logo-key-7\r").decode()
                    conn.call(3, "input", tab_id=pane, data=data)
                    record["typed_at"] = time.monotonic()
                    return
            time.sleep(0.02)
        record["why"] = "the art never showed on the first tab"
    except Exception as error:  # noqa: BLE001 - the reason goes into the check's message
        record["why"] = f"watching failed: {error}"


def window_checks(work):
    from chrome_harness import Fail, until
    from pane_api import blocks, rows_of, to_shell, view
    from side_window import SideWindow

    base = {
        "tools_panel": "off",
        "animations": True,
        "cursor_blink": "off",
        "restore_layout": False,
    }

    def art_rows(text_rows):
        lines = [r.rstrip() for r in text_rows]
        want40 = [line.rstrip() for line in ART[40]]
        for i in range(len(lines) - len(want40) + 1):
            if lines[i : i + len(want40)] == want40:
                return i
        return None

    def first_tab(win):
        return win.pane_of(0)

    def has_art(win, pane, seconds=5.0):
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            if art_rows(rows_of(win, pane)) is not None:
                return True
            time.sleep(0.2)
        return False

    def any_art_row(win, pane):
        first = ART[40][0].rstrip()
        return any(r.rstrip() == first for r in rows_of(win, pane))

    def runs(win, pane, word):
        to_shell(win, pane, f"echo {word}\r".encode())
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline:
            if any((b.get("output") or "").strip() == word for b in blocks(win, pane)):
                return True
            time.sleep(0.2)
        return False

    def start(name, settings=None, extra_env=None, kind=SideWindow):
        """A window on a new install: the harness marks its own state folder as past the first start
        (boltty_config_xml.mark_logo_shown), so these windows get a state folder of their own without the marker,
        unless `extra_env` names one."""
        state = work / f"{name}-install-state"
        state.mkdir(parents=True, exist_ok=True, mode=0o700)
        env = {"XDG_STATE_HOME": str(state), **(extra_env or {})}
        win = kind(
            work / name,
            APP,
            dict(base, **(settings or {})),
            fault=FAULT,
            extra_env=env,
        )
        win.install_state = Path(env["XDG_STATE_HOME"])
        until(lambda: win.screen("main-window") is not None, "the window draws", 20)
        return win

    if any(want(n) for n in ("F1", "F2", "F3", "F6", "F7")):
        win = start("f1")
        state = win.install_state
        try:
            pane = first_tab(win)
            shown = has_art(win, pane)
            time.sleep(4)
            ready = runs(win, pane, "f1-ready-3")
            marker = (state / "boltty" / "first-start-logo").is_file()
            check(
                "F1",
                shown and ready and marker,
                f"art shown {shown}, shell ran {ready}, marker {marker}",
            )
            if want("F7"):
                colour_check(win, pane, "dark")
            if want("F3"):
                win.new_tab()
                second = win.pane_of(1)
                time.sleep(3)
                check(
                    "F3", not any_art_row(win, second), "the second tab shows the art"
                )
            if want("F6"):
                logo_blocks = [
                    b.get("command")
                    for b in blocks(win, pane)
                    if "logo" in (b.get("command") or "")
                ]
                to_shell(win, pane, b"clear\r")
                time.sleep(1.5)
                on_screen = art_rows(view(win, pane)) is not None or any(
                    r.rstrip() == ART[40][0].rstrip() for r in view(win, pane)
                )
                check(
                    "F6",
                    not logo_blocks and not on_screen,
                    f"blocks naming the logo {logo_blocks}; art on the screen after clear {on_screen}",
                )
        except Fail as error:
            for n in ("F1", "F3", "F6"):
                check(n, False, f"stopped: {error}")
        finally:
            win.close()
        if want("F2"):
            win = start("f2", extra_env={"XDG_STATE_HOME": str(state)})
            try:
                time.sleep(5)
                check(
                    "F2",
                    not any_art_row(win, first_tab(win)),
                    "the art shows again at the second start",
                )
            finally:
                win.close()
    if want("F7"):
        win = start("f7-light", {"theme": "light"})
        try:
            if has_art(win, first_tab(win)):
                colour_check(win, first_tab(win), "light")
            else:
                check("F7", False, "light theme: no art in the first tab")
        finally:
            win.close()
        check("F7", True)
    if want("F4"):
        win = start("f4", {KEY: False})
        try:
            pane = first_tab(win)
            time.sleep(5)
            check(
                "F4",
                not any_art_row(win, pane) and runs(win, pane, "f4-ready-4"),
                "art shown with the row off, or the shell did not run",
            )
        except Fail as error:
            check("F4", False, f"stopped: {error}")
        finally:
            win.close()
    if want("F5"):
        problems = []
        # The default input holds typed keys until the shell's prompt, so there the logo never sees one.
        win = start("f5-editor")
        try:
            win.focus_window()
            time.sleep(0.5)
            win.type("echo logo-key-7")
            win.key("Return")
            if not line_ran(win, first_tab(win)):
                problems.append(
                    f"editor input: blocks {block_list(win, first_tab(win))}"
                )
        except (Fail, subprocess.CalledProcessError) as error:
            problems.append(f"editor input: stopped: {error}")
        finally:
            win.close()
        # Keys that reach the pane while the logo plays: the first ends it and must not be lost. The window's first
        # frame can come after the 2.6 s sequence (software rendering), so the line goes in through the owner API the
        # moment the art is on the pane, from a thread that watches the server while the window starts.
        record = {}
        watcher = threading.Thread(
            target=type_during_logo,
            args=(work / "f5-pane" / "scale-1", record),
            daemon=True,
        )
        watcher.start()
        win = start("f5-pane", {"command_input": "classic"})
        try:
            watcher.join(20)
            if "typed_at" not in record:
                problems.append(
                    f"keys to the pane: cannot judge, {record.get('why', 'the art never showed')}"
                )
            elif record["typed_at"] - record["art_at"] > 0.5:
                problems.append(
                    f"keys to the pane: cannot judge, typed {record['typed_at'] - record['art_at']:.2f} s after the art"
                )
            elif not line_ran(win, first_tab(win)):
                problems.append(
                    f"keys to the pane: blocks {block_list(win, first_tab(win))}"
                )
        except (Fail, subprocess.CalledProcessError) as error:
            problems.append(f"keys to the pane: stopped: {error}")
        finally:
            win.close()
        check("F5", not problems, "; ".join(problems))
    if want("F8"):
        if not OLD_SERVER:
            check("F8", False, "needs --old-server")
        else:
            import gate_old_server

            gate_old_server.OLD = OLD_SERVER
            win = start("f8", kind=gate_old_server.OldServerWindow)
            try:
                pane = first_tab(win)
                time.sleep(5)
                check(
                    "F8",
                    not any_art_row(win, pane) and runs(win, pane, "f8-ready-8"),
                    "on an old server: art shown or the first tab's shell does not run",
                )
            except Fail as error:
                check("F8", False, f"stopped: {error}")
            finally:
                win.close()
    if any(want(n) for n in ("S1", "S2", "S3")):
        settings_checks(work)


def colour_check(win, pane, theme):
    """F7 in one theme; a failure to read the window counts as F7's, so the checks after it still run."""
    from chrome_harness import Fail

    try:
        colours_of(win, pane, theme)
    except Fail as error:
        check("F7", False, f"{theme}: stopped: {error}")


def colours_of(win, pane, theme):
    import numpy as np  # noqa: F401 - the harness's shot gives a numpy array
    from pane_api import cols as pane_cols
    from pane_api import rows_of, view

    palette = json.loads((REPO / f"assets/themes/graphite-{theme}.json").read_text())[
        "ansi"
    ]
    want_rgb = {
        name: tuple(int(palette[i][k : k + 2], 16) for k in (1, 3, 5))
        for name, i in (("upper", 11), ("lower", 3), ("tile", 8))
    }
    line = win.landmark_lines("pane-text").get(0) or {}
    box, tops = line.get("box"), line.get("row_tops") or []
    rows = rows_of(win, pane)
    first = next(
        (i for i, r in enumerate(rows) if r.rstrip() == ART[40][0].rstrip()), None
    )
    view_rows = view(win, pane)
    start_row = next(
        (
            i
            for i, r in enumerate(view_rows)
            if (r if isinstance(r, str) else r.get("text", "")).rstrip()
            == ART[40][0].rstrip()
        ),
        None,
    )
    if not box or start_row is None or first is None or len(tops) <= start_row + 10:
        check(
            "F7",
            False,
            f"{theme}: cannot place the art (pane-text {box}, art row {start_row})",
        )
        return
    cols = pane_cols(win, pane)
    cell_w = box[2] / cols
    height = (tops[1] - tops[0]) if len(tops) > 1 else box[3]
    image = win.shot(f"logo-{theme}")
    wrong = []
    for name, (r, ch) in (
        ("upper", (3, "█")),
        ("lower", (10, "█")),
        ("tile", (0, "─")),
    ):
        c = ART[40][r].index(ch, 1)
        x = int(box[0] + (c + 0.5) * cell_w)
        # row_tops count from the pane-text box's top (row 0), not from the window's.
        y = int(box[1] + tops[start_row + r] + height / 2)
        got = tuple(int(v) for v in image[y, x])
        if any(abs(a - b) > COLOUR_TOLERANCE for a, b in zip(got, want_rgb[name])):
            wrong.append(f"{name} at row {r} column {c}: {got}, want {want_rgb[name]}")
    if wrong:
        check("F7", False, f"{theme}: " + "; ".join(wrong))


def settings_checks(work):
    import gate_ai_settings as ui
    from chrome_harness import Fail, until
    from side_window import SideWindow

    def write(folder):
        folder.mkdir(parents=True, exist_ok=True)
        path = folder / "config.xml"
        path.write_text(
            '<?xml version="1.0"?>\n<boltty version="1">\n  <first_start_logo>false</first_start_logo>\n'
            "</boltty>\n"
        )
        return path

    def value(path):
        found = ET.parse(path).getroot().find(KEY)
        return None if found is None else (found.text or "").strip()

    win = SideWindow(work / "s", APP, {}, fault=FAULT, config_file=write)
    try:
        until(lambda: win.screen("main-window") is not None, "the window draws", 20)
        path = win.config_path
        # The gate's own file sets the row off so the window itself shows no logo; S1 starts from no key.
        root = ET.parse(path).getroot()
        root.remove(root.find(KEY))
        ET.ElementTree(root).write(path, encoding="unicode", xml_declaration=True)
        time.sleep(1.5)
        ui.open_ai_page(win, "General")
        switch = ui.control_of(win, KEY, kind="switch")
        index = next(
            (
                i
                for i, line in win.landmark_lines("settings-row").items()
                if line.get("key") == KEY
            ),
            None,
        )
        described = (
            win.landmark_lines("settings-row-description").get(index) or {}
        ).get("text")
        labelled = switch.get("label") == ROW_LABEL and described == ROW_TEXT
        check(
            "S1",
            labelled and switch.get("checked") is True and value(path) is None,
            f"switch {switch.get('label')!r}, description {described!r}, checked {switch.get('checked')}, "
            f"file {value(path)!r}",
        )
        win.click_box(switch["box"])
        off = ui.kit.wait_for(lambda: value(path) == "false", 3)
        win.click_box(ui.control_of(win, KEY, kind="switch")["box"])
        on = ui.kit.wait_for(lambda: value(path) == "true", 3)
        check("S2", bool(off and on), f"file after the clicks: {value(path)!r}")
        # Back at true the row equals its default and offers no reset: turn it off first.
        win.click_box(ui.control_of(win, KEY, kind="switch")["box"])
        if not ui.kit.wait_for(lambda: value(path) == "false", 3):
            raise Fail(
                f"S3 set-up: the switch did not write false (file {value(path)!r})"
            )
        reset = ui.control_of(win, KEY, label="Reset to default")
        win.click_box(reset["box"])
        gone = ui.kit.wait_for(lambda: value(path) is None, 3)
        checked = (ui.control_of(win, KEY, kind="switch") or {}).get("checked")
        check(
            "S3",
            bool(gone) and checked is True,
            f"file {value(path)!r}, switch checked {checked}",
        )
    except Fail as error:
        for n in ("S1", "S2", "S3"):
            check(n, False, f"stopped: {error}")
    finally:
        win.close()


def main():
    if unknown := [number for number in sorted(ONLY) if number not in NAMES]:
        print(f"no such check: {', '.join(unknown)}; the checks are {', '.join(NAMES)}", file=sys.stderr)
        return 2
    for path in (
        ART_DIR / "ascii-logo-40.txt",
        ART_DIR / "ascii-logo-20.txt",
        SPEC_FILE,
    ):
        print(
            f"spec {path.name} {hashlib.sha256(path.read_bytes()).hexdigest()[:8]}",
            flush=True,
        )
    if not APP.is_file():
        print(f"FAIL: no window binary at {APP}")
        return 2
    work = Path(tempfile.mkdtemp(prefix="boltty-logo-", dir=os.environ.get("TMPDIR")))
    try:
        if any(n.startswith("P") for n in ONLY):
            p_runs(work)
        if any(n[0] in "FS" for n in ONLY):
            from chrome_harness import Fail

            try:
                window_checks(work)
            except (Fail, subprocess.CalledProcessError) as error:
                # A window that does not start or draw (a planted fault can do that) fails the checks not yet
                # reported, with the reason, instead of ending the gate.
                for number in ORDER:
                    if number[0] in "FS" and number in ONLY and number not in results:
                        check(number, False, f"stopped: {error}")
    finally:
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)
    wanted = [n for n in ORDER if n in ONLY]
    for n in wanted:
        if n not in results:
            check(n, False, "not reached")
    passed = all(results[n] for n in wanted)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    signal.signal(signal.SIGPIPE, signal.SIG_DFL)
    sys.exit(main())
