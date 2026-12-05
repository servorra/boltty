#!/usr/bin/env python3
"""Gate for the Omarchy theme: the card in Settings > Appearance, the computed default, the colours made from Omarchy's
colors.toml, following `omarchy theme set` live, and files that are missing, faulty or hostile.

Usage: gate_omarchy_theme.py [--app PATH] [--fault NAME] [--keep] [--only O1,O2,...]

Runs boltty-gpui (--app, else $BOLTTY_GPUI_BIN, else target/release/boltty-gpui) under Xvfb in the side tabs harness
(scripts/side-tabs/side_window.py), side tabs, Classic input, one pane. Every window has a HOME of its own, and the
Omarchy folder in it (~/.local/state/omarchy/current) is written by the gate; the real one is never read or written and
`omarchy` is never run. The fixture themes and every expected colour are in omarchy_fixtures.py.

What the window must provide (the contract):

  theme line   in the control record, every time the window's colours are applied:
               {"record": "theme", "id": "omarchy" or the theme's id, "appearance": "dark" or "light",
                "tokens": {the window tokens as "#rrggbb" or "#rrggbbaa"},
                "terminal": {"background", "foreground", "cursor", "selection", "ansi": [16]}}
  the card     a theme card (gate_themes.py's contract: kind "theme-card", "check", "saved") in group
               "row:theme-omarchy", label "Omarchy", in a row of its own above Follow the system, "checked" true while
               the Omarchy theme is in use; its preview shows the theme's red, green and blue as dots
  notice       the landmark "notice" holds the sentence, which also goes to stderr once

The record alone proves nothing drawn, so checks also sample pixels (within 3 per channel): the pane's background, the
side tabs' background (the window frame colour, the card moved 3 %
toward the foreground), the cursor's block and the cells of the sixteen ANSI colours. While Settings is open its scrim,
black at 45 %, lies over the window behind it. "Within 2 s" is from a file or a click to both record and pixels.

A theme switch does what `omarchy theme set` does: write next-theme/colors.toml, remove current/theme, wait (the gap),
move next-theme to current/theme, write theme.generation.

  O1  card         no colors.toml: no card. fake-a: one card, 87 wide (a 79 x 40 preview, 4 round it), its strip
                   fake-a's dark_background, its ground fake-a's background, with solid dots of fake-a's red, green and
                   blue (3 px or more); above Follow the system. A file made while
                   Settings is open lists the card within 2 s; removed again, it goes within 2 s.
  O2  fresh        no settings file, fake-a: the window follows Omarchy, and no theme key is written. A settings file
                   with other keys only follows it too.
  O3  elsewhere    no settings file keys, no colors.toml: Graphite dark, no card, no Omarchy notice.
  O4  choice-stays with fake-a, each of these alone keeps what it shows today: theme dark + theme_dark ink; theme
                   system; terminal_colors; colors. A card, where listed, is unchecked.
  O5  colours      fake-a: all 18 tokens and the terminal colours as computed; pixels agree.
  O6  pick-leave   theme dark, theme_dark ink: the card gives fake-a and writes theme "omarchy" and no other theme
                   key; the Ink row then gives Ink, theme "dark", card unchecked.
  O7  live         a switch to fake-b: fake-a stays through the gap, fake-b within 2 s of the move; an in-place rewrite
                   with the same length and modification time is followed too.
  O8  light        a switch to fake-light: a light window; Follow the system shows Off; Off writes theme "light".
  O9  cascade      fake-legacy (colours by number only) as Omarchy itself resolves it, no notice; fake-light without
                   its mode line is still light.
  O10 bad-keys     fake-bad: Graphite's own value only where a bad key is used, the notice once, gone when fixed.
  O11 hostile      an empty file, random bytes, a file over 64 KiB and a FIFO: Graphite, the notice, and the window
                   still takes typing.
  O12 gone         the file removed while in use: colours stay. A window started without it: Graphite and a notice,
                   the setting kept.
  O13 settings     on Omarchy: a colour token overrides and resets; a terminal scheme sits on top and comes off; the
                   arrow preview comes back on Escape; Reset page to defaults leads back to Omarchy.
  O14 save-new     Save as new theme keeps the colours and stops following.
  O15 read-only    after every window, the Omarchy folder holds only what the gate put there.

  O16 following    fake-a, theme "omarchy": only the Omarchy card is checked and has the full check; "Graphite" of
                   the dark set and of the light set have "saved" true and a fainter check (its strongest pixel at most
                   0.75 of the full one's difference from the ground), no other card a check. Tab to the dark set and
                   Right: the previewed card is checked, the Omarchy card not. Escape: the Omarchy card checked again,
                   "theme" still "omarchy".

  O17 terminal-pick following by default (no theme key). A settings file with other keys: Terminal > Background
                   "#1b2a3a" changes only the terminal's background: the record keeps id "omarchy", fake-a's tokens and
                   every other terminal colour, the Omarchy card stays checked, and a switch to fake-b changes all of
                   those while the background stays. Then the Dracula scheme: the terminal shows Dracula's colours, the
                   window still fake-b's. A window started again on that file still follows, and a switch to fake-a
                   changes its window; "Follow the window theme" then gives fake-a's terminal colours. No settings
                   file (after the first-start card): the Dracula scheme alone keeps following the same way.

  O18 window-pick  following, chosen (theme "omarchy") and by default (no theme key): Appearance > Window colours >
                   background "#405060" changes only that token (the pane, which takes the window's background,
                   with it): id "omarchy", every other token and terminal colour fake-a's, the card checked; a
                   switch to fake-b changes the others and the picked one stays; a window started again on the file
                   still follows.
  O19 reset-follows Appearance > Reset page to defaults leads to following Omarchy whatever terminal_colors remain, and
                   they remain; the window colour overrides (`colors`) are removed. From theme "dark", theme_dark
                   "ink", a window background and a terminal background; and after the Dracula scheme and then a window
                   colour picked while following by default: afterwards a theme switch changes the window, also in a
                   window started again on the file. From a file holding only a window colour the reset removes it and
                   follows. (The reset also returns the command input to its default; the gate writes classic back into
                   the file, so that its pixel samples stay on terminal background.)

  O20 row-reset    On Omarchy, following it is the Follow the system row's default. While the window follows, the row
                   has no changed dot and no "Reset to default": from theme "omarchy" with a window background, and
                   from a file without a theme. While it does not follow, the row has both, and "Reset to default" on
                   it alone leaves the window following Omarchy, the row then without them, the colours and saved theme
                   cards kept in the file: from theme "dark" with a terminal background, and from theme "dark" with
                   theme_dark "ink" and theme_light "paper-light". Afterwards a theme switch changes the window, also
                   in a window started again on the file. From the saved cards, Follow the system "Off" then shows Ink
                   again, and the row has its dot and reset. Without a colors.toml the reset, from theme "dark", takes
                   `theme` out of the file and writes nothing in its place.

A theme that is not there within its time also gets a line saying whether it came in the 10 s after that, to tell a
slow window from one that never takes it. The check fails either way.

Prints one "PASS On name" or "FAIL On name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted faults
(a boltty-gpui built with the control-faults feature; the run ends with "fault run: failed checks [...]"):
  omarchy-card-always            O1     omarchy-default-off            O2
  omarchy-default-without-file   O3     omarchy-overrides-choice       O4
  omarchy-surface-is-background  O5     omarchy-ansi-swapped           O5   (green and yellow)
  omarchy-cursor-is-foreground   O5     omarchy-card-writes-theme-dark O6
  omarchy-ring-on-saved          O16    (the saved themes keep their ring while following)
  omarchy-not-live               O7     omarchy-gap-resets             O7, O12
  omarchy-watches-mtime          O7     omarchy-mode-ignored           O8
  omarchy-no-cascade             O9     omarchy-bad-silent             O10
  omarchy-bad-takes-all          O10    omarchy-no-size-limit          O11
  omarchy-opens-fifo             O11    omarchy-preview-sticks         O13
  omarchy-override-ignored       O13    omarchy-saved-theme-follows    O14
  omarchy-writes-state           O15
  omarchy-terminal-pick-leaves   O17    (a picked terminal colour or scheme ends following by default)
  omarchy-window-pick-leaves     O18    (a picked window colour ends following by default)
  omarchy-reset-leaves           O19    (after the Appearance page reset, remaining terminal_colors end following)
  page-reset-keeps-window-colors O19    (the Appearance page reset leaves the colour overrides in the file)
  omarchy-row-reset-leaves       O20    (on Omarchy, the Follow the system row's reset takes `theme` out alone)
  omarchy-row-reset-everywhere   O20    (without Omarchy too, that reset writes theme "omarchy")
  omarchy-row-reset-drops-cards  O20    (that reset takes theme_dark and theme_light out as well)
  omarchy-row-reset-shown-following O20 (while following, the row keeps its changed dot and Reset to default)
"""

import itertools
import json
import os
import random
import shutil
import stat
import sys
import tempfile
import time
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "side-tabs"))
sys.path.insert(0, str(HERE.parent / "window-chrome"))
import gate_themes as themes
import omarchy_fixtures as fixtures
from chrome_harness import Fail
from side_window import SideWindow

APP = themes.APP
FAULT = themes.FAULT
KEEP = themes.KEEP
ONLY = themes.ONLY

LIVE = themes.LIVE_SECONDS
TOLERANCE = themes.PIXEL_TOLERANCE
GAP_SECONDS = 1.2
LATE_WATCH = 10.0
NO_FILE_NOTICE = "Omarchy theme: no colors.toml, using Graphite"
NO_COLOURS_NOTICE = "Omarchy theme: colors.toml holds no colours, using Graphite"
NOTICE_PREFIX = "Omarchy theme:"
THEME_KEYS = ("theme", "theme_dark", "theme_light", "terminal_colors", "colors")
TERMINAL_NAMES = ("background", "foreground", "cursor", "selection", "ansi")
PICKED_BACKGROUND = "#1b2a3a"
CARD_GROUP = "row:theme-omarchy"
DOTS = ("red", "green", "blue")
TOKEN_OVERRIDE = "#405060"

NAMES = {
    "O1": "card",
    "O2": "fresh",
    "O3": "elsewhere",
    "O4": "choice-stays",
    "O5": "colours",
    "O6": "pick-leave",
    "O7": "live",
    "O8": "light",
    "O9": "cascade",
    "O10": "bad-keys",
    "O11": "hostile",
    "O12": "gone",
    "O13": "settings",
    "O14": "save-new",
    "O15": "read-only",
    "O16": "following",
    "O17": "terminal-pick",
    "O18": "window-pick",
    "O19": "reset-follows",
    "O20": "row-reset",
}

# What the gate found wrong in an Omarchy folder after a window closed, for O15.
writes: list[str] = []


def graphite(appearance="dark"):
    return themes.theme_json(f"graphite-{appearance}")


def column(colors):
    """What the side tabs' column is painted with: the window frame colour, the card moved 3 % toward the foreground."""
    pairs = zip(themes.rgb(colors["card"]), themes.rgb(colors["foreground"]), strict=True)
    return "#" + "".join(f"{int(card + (foreground - card) * 0.03 + 0.5):02x}" for card, foreground in pairs)


def expected(name):
    """The window tokens, terminal colours and appearance Boltty must make of fixture `name`."""
    if name == "fake-bad":
        window, terminal = fixtures.bad_expected()
        appearance = "dark"
    else:
        values = fixtures.legacy_resolved() if name == "fake-legacy" else fixtures.FIXTURES[name]
        window, terminal = fixtures.tokens(values), fixtures.terminal(values)
        appearance = values["mode"]
    background = terminal["ansi"][0]
    return {"appearance": appearance, "tokens": window, "terminal": terminal, "background": background}


def fixture_text(name):
    values = {"fake-legacy": fixtures.LEGACY, "fake-bad": fixtures.BAD}.get(name) or fixtures.FIXTURES[name]
    return fixtures.toml(values)


# ---------------------------------------------------------------- the fake Omarchy folder


class Omarchy:
    """The fake ~/.local/state/omarchy of one window, and what the gate expects to find in it."""

    def __init__(self, home):
        self.root = home / ".local/state/omarchy"
        self.current = self.root / "current"
        self.file = self.current / "theme/colors.toml"
        # What colors.toml and theme.generation hold as the gate left them; None where there is nothing to compare.
        self.written = self.stamp = None
        self.generation = 0

    def put(self, content):
        """Writes `content` (a fixture's name, bytes, or "fifo") as the current theme's colors.toml."""
        self.file.parent.mkdir(parents=True, exist_ok=True)
        if content == "fifo":
            os.mkfifo(self.file)
            self.written = None
        else:
            self.written = content if isinstance(content, bytes) else fixture_text(content).encode()
            self.file.write_bytes(self.written)

    def rewrite_in_place(self, name):
        """The same file with other bytes of the same length, its modification time put back."""
        new = fixture_text(name).encode()
        before = self.file.stat()
        if before.st_size != len(new):
            raise Fail("the gate's fixtures differ in length")
        with open(self.file, "r+b") as stream:
            stream.write(new)
        os.utime(self.file, ns=(before.st_atime_ns, before.st_mtime_ns))
        self.written = new

    def switch(self, content, during_gap=None):
        """What `omarchy theme set` does; `during_gap` runs while current/theme is gone."""
        staged = self.current / "next-theme"
        staged.mkdir(parents=True, exist_ok=True)
        self.written = fixture_text(content).encode()
        (staged / "colors.toml").write_bytes(self.written)
        shutil.rmtree(self.current / "theme", ignore_errors=True)
        started = time.monotonic()
        if during_gap:
            during_gap()
        time.sleep(max(0.0, GAP_SECONDS - (time.monotonic() - started)))
        staged.rename(self.current / "theme")
        self.generation += 1
        self.stamp = f"{os.getpid()}-{self.generation}\n".encode()
        (self.current / "theme.generation").write_bytes(self.stamp)

    def remove(self):
        shutil.rmtree(self.current / "theme", ignore_errors=True)

    def strays(self):
        """What the folder holds that the gate did not put there, as sentences."""
        found = {}
        for path in sorted(self.root.rglob("*")) if self.root.exists() else []:
            mode = path.lstat().st_mode
            found[str(path.relative_to(self.root))] = path.read_bytes() if stat.S_ISREG(mode) else None
        made = {"current", "current/theme", "current/theme/colors.toml", "current/theme.generation"}
        out = [f"{name} was made" for name in sorted(set(found) - made)]
        for name, want in (("current/theme/colors.toml", self.written), ("current/theme.generation", self.stamp)):
            if found.get(name) is not None and found[name] != want:
                out.append(f"{name} was changed")
        return out


# ---------------------------------------------------------------- the window


class Reader(themes.RecordReader):
    """The record reader, also keeping the latest theme line."""

    def __init__(self, path):
        super().__init__(path)
        self.theme = None

    def update(self):
        before = self.offset
        super().update()
        if self.offset == before:
            return
        with open(self.path, "rb") as stream:
            stream.seek(before)
            data = stream.read(self.offset - before)
        for raw in data.split(b"\n"):
            if raw.startswith(b"{") and b'"theme"' in raw:
                try:
                    line = json.loads(raw)
                except ValueError:
                    continue
                if line.get("record") == "theme":
                    self.theme = line


def settings_xml(extra):
    base = {
        "new_window_panes": "1",
        "restore_layout": "false",
        "animations": "false",
        "cursor_blink": "off",
        "command_input": "classic",
        "tab_style": "vertical",
    }
    parts = []
    for key, value in {**base, **extra}.items():
        if key == "colors":
            body = "".join(f"<{token}>{colour}</{token}>" for token, colour in value.items())
        elif key == "terminal_colors":
            body = "".join(
                f"<{name}>{''.join(f'<color>{c}</color>' for c in colour)}</{name}>"
                if name == "ansi"
                else f"<{name}>{colour}</{name}>"
                for name, colour in value.items()
            )
        else:
            body = str(value)
        parts.append(f"  <{key}>{body}</{key}>\n")
    return '<?xml version="1.0"?>\n<boltty version="1">\n' + "".join(parts) + "</boltty>\n"


class Scene:
    """One window with a fake Omarchy folder. `state` is what colors.toml holds (None: no folder at all); `settings`
    is the settings file's extra keys, its whole text, or None for no settings file."""

    def __init__(self, state, settings):
        self.state, self.settings = state, settings
        self.work = Path(tempfile.mkdtemp(prefix="boltty-omarchy-"))
        self.omarchy = None
        self.win = None
        self.before = None

    def config_file(self, folder):
        self.omarchy = Omarchy(folder / "home")
        if self.state is not None:
            self.omarchy.put(self.state)
        (folder / "config/boltty/themes").mkdir(parents=True, exist_ok=True)
        self.themes_dir = folder / "config/boltty/themes"
        if self.settings is None:
            self.path = folder / "config/boltty/config.xml"
            return None
        self.path = folder / "config.xml"
        text = self.settings if isinstance(self.settings, str) else settings_xml(self.settings)
        self.path.write_text(text, encoding="utf-8")
        return self.path

    def __enter__(self):
        try:
            self.win = SideWindow(self.work, APP, {}, fault=FAULT, keep=KEEP, config_file=self.config_file)
        except BaseException:
            shutil.rmtree(self.work, ignore_errors=True)
            raise
        self.reader = Reader(self.win.record_path)
        self.win.screen = self.reader.screen
        self.win.landmark_box = self.reader.landmark_box
        themes.until(lambda: self.win.screen("main-window"), "the window draws", 20)
        time.sleep(themes.SETTLE)
        return self

    def __exit__(self, *_):
        self.win.close()
        writes.extend(self.omarchy.strays())
        if not KEEP:
            shutil.rmtree(self.work, ignore_errors=True)

    # ---- what the window shows

    def theme_line(self):
        self.reader.update()
        return self.reader.theme or {}

    def notice(self):
        self.reader.update()
        line = self.reader.landmarks.get(("notice", 0))
        return line.get("text") if line and themes.shown(line.get("box")) else None

    def value(self, key):
        return themes.config_text(self.path, key)

    def theme_keys(self):
        root = themes.config_root(self.path)
        return [key for key in THEME_KEYS if root is not None and root.find(key) is not None]

    def dimmed(self, colour):
        want = themes.rgb(colour)
        if themes.shown(themes.landmark(self.win, "settings-scrim")):
            want = [round(channel * (1 - themes.SCRIM_DIM)) for channel in want]
        return want

    def sidebar_pixel(self):
        x, y, _, h = themes.landmark(self.win, "side-tabs")
        return self.win.shot("side")[y + h - 6, x + 4].tolist()

    def paints(self, background, sidebar=None):
        """Whether the pane's background and, if given, the side tabs' show these colours."""
        if not close(themes.pane_background(self.win), self.dimmed(background)):
            return False
        return sidebar is None or close(self.sidebar_pixel(), self.dimmed(sidebar))

    def painted(self):
        return f"pane {themes.pane_background(self.win)}, side tabs {self.sidebar_pixel()}"

    def differences(self, name, ident="omarchy", picked=None, tokens=None):
        """What differs between the theme line and fixture `name`'s expected colours, the terminal colours in
        `picked` and the window tokens in `tokens` laid over them."""
        want, line = expected(name), self.theme_line()
        if not line:
            return ["no theme line in the record"]
        out = []
        if line.get("id") != ident:
            out.append(f"id {line.get('id')!r}, want {ident!r}")
        if line.get("appearance") != want["appearance"]:
            out.append(f"appearance {line.get('appearance')!r}, want {want['appearance']!r}")
        got = line.get("tokens") or {}
        for token, colour in {**want["tokens"], **(tokens or {})}.items():
            if plain(got.get(token)) != colour:
                out.append(f"{token} {got.get(token)}, want {colour}")
        terminal = line.get("terminal") or {}
        colours = {
            "selection": want["terminal"]["selection"],
            "cursor": want["terminal"]["cursor"],
            "background": want["background"],
            "foreground": want["tokens"]["foreground"],
            **(picked or {}),
        }
        ansi_wanted = colours.pop("ansi", want["terminal"]["ansi"])
        for key, colour in colours.items():
            if plain(terminal.get(key)) != colour:
                out.append(f"terminal {key} {terminal.get(key)}, want {colour}")
        ansi = [plain(c) for c in terminal.get("ansi") or []]
        if ansi != ansi_wanted:
            out.append(f"ansi {ansi}, want {ansi_wanted}")
        return out

    def follows(self, name, seconds=LIVE, ident="omarchy", picked=None, tokens=None):
        """Waits until record and pixels show fixture `name`; returns what is wrong (empty when it shows). What is
        wrong is what showed when `seconds` ran out; a first line then says whether the fixture came later."""
        want = expected(name)
        background, sidebar = (picked or {}).get("background", want["background"]), column(want["tokens"])
        def there():
            return not self.differences(name, ident, picked, tokens) and self.paints(background, sidebar)

        themes.wait_for(there, seconds)
        wrong = self.differences(name, ident, picked, tokens)
        if not self.paints(background, sidebar):
            wrong.append(f"{self.painted()}, want {background} and {sidebar}")
        # First, so that a caller keeping only the first differences keeps it.
        return [watch_on(there, seconds), *wrong] if wrong else wrong

    def cursor_shows(self, colour):
        """Whether the pane holds a solid block of `colour`, as wide and high as a block cursor."""
        themes.close_settings(self.win)
        self.win.send(0, "clear\n")
        time.sleep(1.0)
        return solid_block(self.pane_pixels(), themes.rgb(colour), 5, 10)

    def pane_pixels(self):
        x, y, w, h = themes.landmark(self.win, "pane")
        return self.win.shot("pane")[y : y + h, x : x + w].astype(int)

    def ansi_cells(self):
        """The colours of the cells of ANSI 1 to 15, printed in a row, as they are drawn."""
        themes.close_settings(self.win)
        self.win.send(0, "clear; for n in $(seq 1 15); do printf '\\033[48;5;%sm   ' $n; done; printf '\\033[0m\\n'\n")
        time.sleep(1.0)
        region = self.pane_pixels()
        height, width, _ = region.shape
        background = region[height - 30, width - 30]
        columns = self.win.owner.call(4, "screen", tab_id=self.win.panes()[0], history_offset=0, history_limit=1)
        least = int(2 * themes.landmark(self.win, "pane-text")[2] / columns["cols"])
        for row in range(height - 1, -1, -1):
            line = region[row]
            starts = np.concatenate(([0], np.flatnonzero(np.abs(np.diff(line, axis=0)).max(axis=1) > 2) + 1, [width]))
            runs = [
                line[start].tolist()
                for start, end in itertools.pairwise(starts)
                if end - start >= least and np.abs(line[start] - background).max() > 4
            ]
            if len(runs) >= 15:
                return runs[:15]
        return []

    def ansi_differences(self, colours):
        cells = self.ansi_cells()
        if len(cells) != 15:
            return [f"the row of ANSI cells was not found ({len(cells)} runs)"]
        return [
            f"ANSI {n} cell {cell}, want {colour}"
            for n, (cell, colour) in enumerate(zip(cells, colours[1:], strict=True), 1)
            if not close(cell, themes.rgb(colour))
        ]

    def ansi1(self):
        themes.scheme_sample(self.win)
        return themes.ansi1_cell(self.win)

    # ---- Settings

    def appearance_page(self):
        themes.open_settings(self.win)
        if not themes.show_page(self.win, "Appearance"):
            raise Fail("Settings has no Appearance page")
        themes.to_top(self.win)

    def card(self):
        """The Omarchy card, scrolled into view, or None when the Appearance page has none."""
        self.appearance_page()
        return themes.scan(self.win, lambda c: c.get("group") == CARD_GROUP)

    def click_card(self):
        card = self.card()
        if card is None:
            raise Fail("no Omarchy card on the Appearance page")
        self.win.click_box(card["box"])

    def click_row(self, group, label):
        themes.click(self.win, themes.row(group, label), f"{group} {label!r}")


def watch_on(there, seconds):
    """Watches LATE_WATCH more seconds for a theme that missed its `seconds`, and says what happened."""
    began = time.monotonic()
    if themes.wait_for(there, LATE_WATCH):
        return f"late: it came {time.monotonic() - began:.1f} s after the {seconds:g} s limit"
    return f"missing: not there {LATE_WATCH:g} s after the {seconds:g} s limit either"


def close(pixel, want):
    return max(abs(a - b) for a, b in zip(pixel, want)) <= TOLERANCE


def plain(colour):
    """A colour from the record in lower case, an opaque alpha left out."""
    if not isinstance(colour, str):
        return colour
    colour = colour.lower()
    return colour[:7] if len(colour) == 9 and colour.endswith("ff") else colour


def solid_block(region, colour, width, height):
    """Whether `region` holds a rectangle of at least `width` by `height` pixels of `colour`."""
    same = (np.abs(region - np.array(colour)).max(axis=2) <= TOLERANCE).astype(int)
    if same.shape[0] < height or same.shape[1] < width:
        return False
    total = np.zeros((same.shape[0] + 1, same.shape[1] + 1), dtype=int)
    total[1:, 1:] = same.cumsum(axis=0).cumsum(axis=1)
    sums = total[height:, width:] - total[:-height, width:] - total[height:, :-width] + total[:-height, :-width]
    return bool((sums == width * height).any())


# ---------------------------------------------------------------- the checks


def check_strength(image, card):
    """The strongest difference in a card's check box from the ground beside the card's name."""
    x, y, w, h = card["check"]
    cx, cy = card["box"][:2]
    ground = image[cy + 60, cx + 1, :3].astype(int)
    return int(np.abs(image[y : y + h, x : x + w, :3].astype(int) - ground).max())


def o16():
    wrong = []
    with Scene("fake-a", {"theme": "omarchy"}) as s:
        s.appearance_page()
        strength = {}
        for group, own in ((CARD_GROUP, "Omarchy"), ("theme-dark", themes.theme_json("graphite-dark")["name"]),
                           ("theme-light", themes.theme_json("graphite-light")["name"])):
            found = themes.cards(s.win, group)
            card = themes.named(found, own)
            full = group == CARD_GROUP
            checked = [c.get("label") for c in found if c.get("checked")]
            marked = [c.get("label") for c in found if themes.shown(c.get("check"))]
            if checked != ([own] if full else []):
                wrong.append(f"{group}: checked {checked}")
            if marked != [own] or bool(card.get("saved")) == full:
                wrong.append(f"{group}: checks on {marked}, saved {card.get('saved')}")
                continue
            strength[group] = check_strength(s.win.shot("checks"), card)
        for group, found in strength.items():
            if group != CARD_GROUP and CARD_GROUP in strength and found > 0.75 * strength[CARD_GROUP]:
                wrong.append(f"{group}: the saved check is not fainter ({found} against {strength[CARD_GROUP]})")
        themes.focus_dark_set(s.win)
        s.win.key("Right")
        time.sleep(0.8)
        dark = [c.get("label") for c in themes.controls(s.win) if c.get("group") == "theme-dark" and c.get("checked")]
        omarchy = [c for c in themes.controls(s.win) if c.get("group") == CARD_GROUP and c.get("checked")]
        if dark != [themes.focused(s.win).get("label")] or omarchy:
            wrong.append(f"Right: dark ring {dark}, Omarchy ringed {bool(omarchy)}")
        s.win.key("Escape")
        time.sleep(0.8)
        card = s.card()
        if card is None or not card.get("checked") or s.value("theme") != "omarchy":
            wrong.append(f"after Escape: Omarchy card checked {bool(card and card.get('checked'))}, "
                         f"theme {s.value('theme')!r}")
    return wrong



def o1():
    wrong = []
    with Scene(None, {}) as s:
        if s.card() is not None:
            wrong.append("a card without colors.toml")
        themes.locate(s.win, lambda c: c.get("group") == "row:theme", "the Theme group")
        s.omarchy.put("fake-a")
        if not themes.wait_for(lambda: s.card() is not None, LIVE):
            wrong.append("no card within 2 s of colors.toml appearing while Settings is open")
        s.omarchy.remove()
        if not themes.wait_for(lambda: s.card() is None, LIVE):
            wrong.append("the card stays 2 s after colors.toml went")
    with Scene("fake-a", {"theme": "dark"}) as s:
        card = s.card()
        if card is None:
            wrong.append("no card with colors.toml present")
        else:
            cards = [c for c in themes.controls(s.win) if c.get("group") == CARD_GROUP]
            if len(cards) != 1 or card.get("label") != "Omarchy":
                wrong.append(f"cards {[c.get('label') for c in cards]}, want one labelled Omarchy")
            s.win.away()
            x, y, w, h = card["box"]
            if card.get("kind") != themes.CARD_KIND or abs(w - themes.CARD_WIDTH) > 1:
                wrong.append(f"the card is a {card.get('kind')} {w}x{h}, want a theme-card 87 wide")
            image = s.win.shot("card").astype(int)
            values = fixtures.FIXTURES["fake-a"]
            preview = image[y + 4 : y + 44, x + 4 : x + 83, :3]
            missing = [k for k in DOTS if not solid_block(preview, themes.rgb(values[k]), 3, 3)]
            if missing:
                wrong.append(f"no dot of fake-a's {', '.join(missing)} in the preview")
            for what, (px, py), key in (("strip", (3, 20), "dark_background"), ("ground", (73, 5), "background")):
                if not close(preview[py, px], themes.rgb(values[key])):
                    wrong.append(f"preview {what} {preview[py, px].tolist()}, want {values[key]}")
            follow = themes.locate(s.win, lambda c: c.get("group") == "row:theme", "the Theme group")
            card = s.card()
            if card is None or card["box"][1] + card["box"][3] > follow["box"][1] + 4:
                wrong.append("the card is not in a row above Follow the system")
    return wrong


def o2():
    wrong = []
    with Scene("fake-a", None) as s:
        wrong += [f"first start: {d}" for d in s.differences("fake-a")]
        keep = next(
            (c for c in s.win.controls() if c.get("group") == "ai-first-start" and c.get("label") == "Keep them on"),
            None,
        )
        if keep is None:
            raise Fail("the first-start card does not show without a settings file")
        s.win.click_box(keep["box"])
        s.win.away()
        wrong += s.follows("fake-a")
        card = s.card()
        if not card or card.get("checked") is not True:
            wrong.append(f"card checked {card and card.get('checked')}, want true")
        if s.theme_keys():
            wrong.append(f"theme keys written to the settings file: {s.theme_keys()}")
    with Scene("fake-a", {"font_size_pt": "12"}) as s:
        wrong += [f"other keys only: {d}" for d in s.follows("fake-a")]
        if s.theme_keys():
            wrong.append(f"theme keys written to the settings file: {s.theme_keys()}")
    return wrong


def o3():
    wrong = []
    with Scene(None, {}) as s:
        colours = graphite()["colors"]
        if not s.paints(colours["background"], column(colours)):
            wrong.append(f"{s.painted()}, want Graphite dark {colours['background']} and {column(colours)}")
        if s.card() is not None:
            wrong.append("a card without colors.toml")
        if NOTICE_PREFIX in s.win.errors() or (s.notice() or "").startswith(NOTICE_PREFIX):
            wrong.append("an Omarchy notice with no Omarchy folder")
        if s.omarchy.root.exists():
            wrong.append("an Omarchy folder was made")
    return wrong


def o4():
    wrong = []
    dracula = next(scheme for scheme in themes.SCHEMES if scheme["id"] == "dracula")
    terminal = {k: dracula[k] for k in ("background", "foreground", "cursor", "selection", "ansi")}
    dark, ink = graphite()["colors"], themes.theme_json("ink")["colors"]
    cases = [
        ("theme dark + theme_dark ink", {"theme": "dark", "theme_dark": "ink"}, ink["background"], column(ink)),
        ("theme system", {"theme": "system"}, dark["background"], column(dark)),
        ("terminal_colors alone", {"terminal_colors": terminal}, dracula["background"], column(dark)),
        ("colors alone", {"colors": {"background": TOKEN_OVERRIDE}}, TOKEN_OVERRIDE, column(dark)),
    ]
    for what, settings, background, sidebar in cases:
        with Scene("fake-a", settings) as s:
            if not s.paints(background, sidebar):
                wrong.append(f"{what}: {s.painted()}, want {background} and {sidebar}")
            card = s.card()
            if card and card.get("checked") is True:
                wrong.append(f"{what}: the card is checked")
    return wrong


def o5():
    with Scene("fake-a", {"theme": "omarchy"}) as s:
        want = expected("fake-a")
        wrong = s.follows("fake-a")
        if not s.cursor_shows(want["terminal"]["cursor"]):
            wrong.append(f"no cursor block of {want['terminal']['cursor']} in the pane")
        wrong += s.ansi_differences(want["terminal"]["ansi"])
    return wrong


def o6():
    wrong = []
    ink = themes.theme_json("ink")["colors"]
    with Scene("fake-a", {"theme": "dark", "theme_dark": "ink"}) as s:
        s.click_card()
        wrong += [f"after the card: {d}" for d in s.follows("fake-a")]
        if not themes.wait_for(lambda: s.value("theme") == "omarchy", LIVE):
            wrong.append(f"theme {s.value('theme')!r}, want 'omarchy'")
        if s.value("theme_dark") != "ink" or sorted(s.theme_keys()) != ["theme", "theme_dark"]:
            wrong.append(f"theme_dark {s.value('theme_dark')!r}, theme keys {s.theme_keys()}; want ink and two keys")
        s.click_row("theme-dark", "Ink")
        left = themes.wait_for(lambda: s.value("theme") == "dark" and s.paints(ink["background"], column(ink)), LIVE)
        if not left:
            wrong.append(f"after the Ink row: theme {s.value('theme')!r}, {s.painted()}")
        card = s.card()
        if not card or card.get("checked") is True:
            wrong.append(f"after the Ink row the card is {'checked' if card else 'missing'}")
    return wrong


def o7():
    wrong = []
    with Scene("fake-a", {"theme": "omarchy"}) as s:
        wrong += s.follows("fake-a")
        seen = []

        def during_gap():
            for wait in (0.4, 0.6):
                time.sleep(wait)
                want = expected("fake-a")
                seen.extend(s.differences("fake-a"))
                if not s.paints(want["background"], column(want["tokens"])):
                    seen.append(s.painted())

        s.omarchy.switch("fake-b", during_gap)
        if seen:
            wrong.append(f"during the gap the window left fake-a: {seen[:3]}")
        wrong += [f"after the switch: {d}" for d in s.follows("fake-b")]
        s.omarchy.rewrite_in_place("fake-a")
        wrong += [f"rewritten in place: {d}" for d in s.follows("fake-a")]
    return wrong


def o8():
    wrong = []
    with Scene("fake-a", {"theme": "omarchy"}) as s:
        s.omarchy.switch("fake-light")
        wrong += s.follows("fake-light")
        wrong += s.ansi_differences(expected("fake-light")["terminal"]["ansi"])
        off = lambda c: c.get("group") == "row:theme" and c.get("label") == "Off"
        control = themes.locate(s.win, off, "Follow the system 'Off'")
        if control.get("checked") is not True:
            wrong.append(f"Follow the system Off checked {control.get('checked')}, want true")
        s.win.click_box(control["box"])
        light = graphite("light")["colors"]
        if not themes.wait_for(
            lambda: s.value("theme") == "light" and s.paints(light["background"], column(light)), LIVE
        ):
            wrong.append(f"after Off: theme {s.value('theme')!r}, {s.painted()}; want light and Graphite light")
    return wrong


def o9():
    wrong = []
    with Scene("fake-legacy", {"theme": "omarchy"}) as s:
        wrong += s.follows("fake-legacy")
        if NOTICE_PREFIX in s.win.errors():
            wrong.append("a notice for a theme that gives its colours by number")
    lines = fixture_text("fake-light").splitlines(True)
    no_mode = "".join(line for line in lines if not line.startswith("mode "))
    with Scene(no_mode.encode(), {"theme": "omarchy"}) as s:
        wrong += [f"no mode line: {d}" for d in s.follows("fake-light")]
    return wrong


def o10():
    wrong = []
    with Scene("fake-bad", {"theme": "omarchy"}) as s:
        wrong += s.follows("fake-bad")
        time.sleep(3.0)
        if s.notice() != fixtures.BAD_NOTICE:
            wrong.append(f"notice {s.notice()!r}, want {fixtures.BAD_NOTICE!r}")
        count = s.win.errors().count(fixtures.BAD_NOTICE)
        if count != 1:
            wrong.append(f"the notice {count} times on stderr, want 1")
        if "using the default settings" in s.win.errors():
            wrong.append(f"a config error: {s.win.errors()[-200:]}")
        s.omarchy.switch("fake-a")
        wrong += [f"fixed file: {d}" for d in s.follows("fake-a")]
        if not themes.wait_for(lambda: not (s.notice() or "").startswith(NOTICE_PREFIX), LIVE):
            wrong.append(f"the notice stays once the file is fixed: {s.notice()!r}")
    return wrong


def o11():
    wrong = []
    padding = "# padding\n" * 7000
    noise = random.Random(41).randbytes(8192)
    cases = [
        ("empty file", b""),
        ("random bytes", noise),
        ("a theme padded past 64 KiB", (fixture_text("fake-a") + padding).encode()),
        ("a FIFO", "fifo"),
    ]
    dark = graphite()["colors"]
    for what, content in cases:
        try:
            with Scene(content, {"theme": "omarchy"}) as s:
                if not themes.wait_for(lambda: s.paints(dark["background"], column(dark)), LIVE):
                    wrong.append(f"{what}: {s.painted()}, want Graphite dark")
                if not themes.wait_for(lambda: s.notice() == NO_COLOURS_NOTICE, LIVE):
                    wrong.append(f"{what}: notice {s.notice()!r}")
                s.win.focus_window()
                s.win.type("echo typed-$((40+2))\n")
                pane = s.win.panes()[0]
                if not themes.wait_for(lambda pane=pane: "typed-42" in s.win.pane_text(pane), LIVE):
                    wrong.append(f"{what}: typing does not reach the pane within 2 s")
        except (Fail, OSError) as error:
            wrong.append(f"{what}: {error}")
    return wrong


def o12():
    wrong = []
    with Scene("fake-a", {"theme": "omarchy"}) as s:
        wrong += s.follows("fake-a")
        s.omarchy.remove()
        time.sleep(LIVE)
        wrong += [f"after the file went: {d}" for d in s.follows("fake-a", 0.1)]
    dark = graphite()["colors"]
    with Scene(None, {"theme": "omarchy"}) as s:
        if not s.paints(dark["background"], column(dark)):
            wrong.append(f"started without the file: {s.painted()}, want Graphite dark")
        if not themes.wait_for(lambda: s.notice() == NO_FILE_NOTICE, LIVE):
            wrong.append(f"started without the file: notice {s.notice()!r}, want {NO_FILE_NOTICE!r}")
        if s.value("theme") != "omarchy":
            wrong.append(f"the setting became {s.value('theme')!r}")
    return wrong


def reset_appearance(s):
    """Settings > Appearance, "Reset page to defaults", then "Reset page" in its question."""
    s.appearance_page()
    reset = themes.scan(
        s.win, lambda c: c.get("group") == "settings-page" and c.get("label") == "Reset page to defaults"
    )
    if reset is None:
        raise Fail("no 'Reset page to defaults' on the Appearance page")
    s.win.click_box(reset["box"])

    def confirm():
        controls = (s.win.screen("reset-confirm") or {}).get("controls", [])
        return next((c for c in controls if c.get("label") == "Reset page"), None)

    if not themes.wait_for(lambda: confirm() is not None, 3):
        raise Fail("Reset page to defaults asks nothing")
    s.win.click_box(confirm()["box"])


def o13():
    wrong = []
    fake = expected("fake-a")
    background, red = fake["background"], fake["terminal"]["ansi"][1]
    dracula = next(scheme for scheme in themes.SCHEMES if scheme["id"] == "dracula")
    with Scene("fake-a", {"theme": "omarchy"}) as s:
        themes.set_token(s.win, "background", TOKEN_OVERRIDE)
        if not themes.wait_for(lambda: s.paints(TOKEN_OVERRIDE), LIVE):
            wrong.append(f"token override: {s.painted()}, want {TOKEN_OVERRIDE}")
        themes.click(
            s.win,
            lambda c: c.get("group") == "color:background" and c.get("label") == "Reset",
            "the background colour's Reset",
        )
        if not themes.wait_for(lambda: s.paints(background), LIVE):
            wrong.append(f"token reset: {s.painted()}, want {background}")

        s.click_row("terminal-schemes", "Dracula")
        time.sleep(LIVE)
        cell = s.ansi1()
        if not close(cell, themes.rgb(dracula["ansi"][1])):
            wrong.append(f"scheme: ANSI 1 {cell}, want Dracula's {dracula['ansi'][1]}")
        if not close(s.sidebar_pixel(), themes.rgb(column(fake["tokens"]))):
            wrong.append(f"scheme: side tabs {s.sidebar_pixel()}, want fake-a's")
        s.click_row("terminal-schemes", "Follow the window theme")
        time.sleep(LIVE)
        cell = s.ansi1()
        if not close(cell, themes.rgb(red)):
            wrong.append(f"scheme off: ANSI 1 {cell}, want fake-a's {red}")

        # The keyboard preview, reached by Tab so that no theme row is chosen on the way.
        s.click_card()
        for _ in range(60):
            s.win.key("Tab")
            line = themes.settings_line(s.win)
            focused = next((c for c in line.get("controls", []) if c.get("id") == line.get("focus")), None)
            if focused and focused.get("group") == "theme-dark":
                break
        else:
            raise Fail("Tab does not reach the dark theme list")
        s.win.key("Down")
        if not themes.wait_for(lambda: not s.paints(background), LIVE):
            wrong.append("preview: Down shows no other theme")
        s.win.key("Escape")
        if not themes.wait_for(lambda: s.paints(background), LIVE) or s.value("theme") != "omarchy":
            wrong.append(f"preview: after Escape {s.painted()}, theme {s.value('theme')!r}; want fake-a, omarchy")

        s.click_row("theme-dark", "Ink")
        if not themes.wait_for(lambda: s.value("theme") == "dark", LIVE):
            wrong.append(f"the Ink row: theme {s.value('theme')!r}, want 'dark'")
        reset_appearance(s)
        if not themes.wait_for(lambda: not s.differences("fake-a") and not s.theme_keys(), LIVE):
            wrong.append(f"after Reset page: keys {s.theme_keys()}; {s.differences('fake-a')[:3]}")
    return wrong


def o14():
    wrong = []
    background = expected("fake-a")["background"]
    with Scene("fake-a", {"theme": "omarchy"}) as s:
        wrong += s.follows("fake-a")
        themes.click(
            s.win,
            lambda c: c.get("kind") == "button" and c.get("label") == "Save as new theme",
            "'Save as new theme'",
        )
        themes.fill(s.win, "Name", "Omarchy Copy")
        themes.fill(s.win, "File name", "omarchy-copy")
        themes.apply_sheet(s.win)
        saved = s.themes_dir / "omarchy-copy.json"
        if not themes.wait_for(
            lambda: saved.exists() and s.value("theme_dark") == "user:omarchy-copy" and s.value("theme") == "dark",
            LIVE,
        ):
            wrong.append(f"theme {s.value('theme')!r}, theme_dark {s.value('theme_dark')!r}, file {saved.exists()}")
        if saved.exists():
            got = json.loads(saved.read_text(encoding="utf-8")).get("colors", {}).get("background")
            if plain(got) != background:
                wrong.append(f"the saved theme's background {got}, want {background}")
        s.omarchy.switch("fake-b")
        time.sleep(LIVE)
        themes.close_settings(s.win)
        if not s.paints(background):
            wrong.append(f"after an Omarchy switch: {s.painted()}, want the saved {background}")
    return wrong


def pick(s, label, test):
    """Clicks the Settings control that passes `test`."""
    themes.click(s.win, test, label)
    time.sleep(0.4)


def still_follows(s, what, name, picked, tokens=None):
    """What is wrong unless the window shows Omarchy's fixture `name` with `picked` (terminal colours) and `tokens`
    (window colours) on top, the card checked."""
    themes.close_settings(s.win)
    wrong = [f"{what}: {d}" for d in s.follows(name, picked=picked, tokens=tokens)[:4]]
    card = s.card()
    if not card or card.get("checked") is not True:
        wrong.append(f"{what}: the Omarchy card is {'unchecked' if card else 'missing'}")
    themes.close_settings(s.win)
    return wrong


def keep_ai_on(s):
    """Answers the first-start card a window without a settings file shows."""
    keep = next(
        (c for c in s.win.controls() if c.get("group") == "ai-first-start" and c.get("label") == "Keep them on"),
        None,
    )
    if keep is None:
        raise Fail("the first-start card does not show without a settings file")
    s.win.click_box(keep["box"])
    s.win.away()


def o17():
    wrong = []
    dracula = next(scheme for scheme in themes.SCHEMES if scheme["id"] == "dracula")
    scheme = {key: dracula[key] for key in TERMINAL_NAMES}
    scheme = {key: [c.lower() for c in v] if key == "ansi" else v.lower() for key, v in scheme.items()}
    background = {"background": PICKED_BACKGROUND}

    def field(c):
        return c.get("group") == "row:terminal_colors.background" and c.get("kind") == "field"

    with Scene("fake-a", {}) as s:
        wrong += still_follows(s, "before any pick", "fake-a", None)
        pick(s, "the terminal's Background field", field)
        s.win.key("ctrl+a")
        s.win.type(PICKED_BACKGROUND)
        s.win.key("Return")
        wrong += still_follows(s, "after the colour", "fake-a", background)
        s.omarchy.switch("fake-b")
        wrong += still_follows(s, "colour, then theme set", "fake-b", background)
        pick(s, "the Dracula scheme", themes.row("terminal-schemes", "Dracula"))
        wrong += still_follows(s, "after the scheme", "fake-b", scheme)
        kept = s.path.read_text(encoding="utf-8")
    with Scene("fake-b", kept) as s:
        wrong += still_follows(s, "started again", "fake-b", scheme)
        s.omarchy.switch("fake-a")
        wrong += still_follows(s, "started again, then theme set", "fake-a", scheme)
        pick(s, "Follow the window theme", themes.row("terminal-schemes", "Follow the window theme"))
        wrong += still_follows(s, "scheme off", "fake-a", None)
    with Scene("fake-a", None) as s:
        keep_ai_on(s)
        pick(s, "the Dracula scheme", themes.row("terminal-schemes", "Dracula"))
        wrong += still_follows(s, "no settings file, scheme", "fake-a", scheme)
        s.omarchy.switch("fake-b")
        wrong += still_follows(s, "no settings file, then theme set", "fake-b", scheme)
    return wrong


def pick_background(s):
    """Types TOKEN_OVERRIDE into Appearance > Window colours > background."""
    themes.set_token(s.win, "background", TOKEN_OVERRIDE)
    time.sleep(0.4)


def o18():
    wrong = []
    # The pane takes the window's background while terminal_colors sets none.
    tokens, pane = {"background": TOKEN_OVERRIDE}, {"background": TOKEN_OVERRIDE}
    for what, settings in (("chosen", {"theme": "omarchy"}), ("by default", {})):
        with Scene("fake-a", settings) as s:
            wrong += still_follows(s, f"{what}, before the pick", "fake-a", None)
            pick_background(s)
            wrong += still_follows(s, f"{what}, after the pick", "fake-a", pane, tokens)
            s.omarchy.switch("fake-b")
            wrong += still_follows(s, f"{what}, then theme set", "fake-b", pane, tokens)
            kept = s.path.read_text(encoding="utf-8")
        with Scene("fake-b", kept) as s:
            wrong += still_follows(s, f"{what}, started again", "fake-b", pane, tokens)
            s.omarchy.switch("fake-a")
            wrong += still_follows(s, f"{what}, started again, then theme set", "fake-a", pane, tokens)
    return wrong


def colours_removed(s, what):
    """What is wrong unless the settings file loses its window colour overrides."""
    if themes.wait_for(lambda: "colors" not in s.theme_keys(), LIVE):
        return []
    return [f"{what}: the file keeps its window colours after the reset"]


def classic_again(s):
    """Puts `command_input` classic back into the settings file, which the page reset took out with the rest."""
    text = s.path.read_text(encoding="utf-8")
    if "<command_input>" not in text:
        s.path.write_text(text.replace("</boltty>", "<command_input>classic</command_input>\n</boltty>"),
                          encoding="utf-8")
        time.sleep(1.5)


def after_reset(s, what, picked):
    """What is wrong unless, after the Appearance reset, the window follows Omarchy with the terminal colours `picked`
    kept, through a theme switch and a new window on the same file."""
    reset_appearance(s)
    wrong = colours_removed(s, what)
    classic_again(s)
    wrong += still_follows(s, f"{what}, after the reset", "fake-a", picked)
    s.omarchy.switch("fake-b")
    wrong += still_follows(s, f"{what}, then theme set", "fake-b", picked)
    with Scene("fake-b", s.path.read_text(encoding="utf-8")) as again:
        wrong += still_follows(again, f"{what}, started again", "fake-b", picked)
        again.omarchy.switch("fake-a")
        wrong += still_follows(again, f"{what}, started again, then theme set", "fake-a", picked)
    return wrong


def o19():
    wrong = []
    dracula = next(scheme for scheme in themes.SCHEMES if scheme["id"] == "dracula")
    scheme = {key: dracula[key] for key in TERMINAL_NAMES}
    scheme = {key: [c.lower() for c in v] if key == "ansi" else v.lower() for key, v in scheme.items()}
    background = {"background": PICKED_BACKGROUND}
    colour = {"background": TOKEN_OVERRIDE}
    saved = {"theme": "dark", "theme_dark": "ink", "terminal_colors": background, "colors": colour}
    with Scene("fake-a", saved) as s:
        wrong += after_reset(s, "from a saved theme", background)
    with Scene("fake-a", {}) as s:
        pick(s, "the Dracula scheme", themes.row("terminal-schemes", "Dracula"))
        pick_background(s)
        wrong += after_reset(s, "after picks while following", scheme)
    try:
        with Scene("fake-a", {"colors": colour}) as s:
            reset_appearance(s)
            wrong += colours_removed(s, "from a window colour alone")
            classic_again(s)
            wrong += still_follows(s, "from a window colour alone", "fake-a", None)
    except Fail as error:
        wrong.append(f"from a window colour alone: {error}")
    return wrong


def reset_follow_row(s):
    """Settings > Appearance, "Reset to default" on the Follow the system row."""
    s.appearance_page()
    reset = themes.scan(s.win, lambda c: c.get("group") == "row:theme" and c.get("label") == "Reset to default")
    if reset is None:
        raise Fail("no 'Reset to default' on the Follow the system row")
    s.win.click_box(reset["box"])
    time.sleep(1.5)


def row_marks(s, what, changed):
    """What is wrong unless the Follow the system row has its changed dot and "Reset to default" exactly when
    `changed`."""
    themes.close_settings(s.win)
    s.appearance_page()
    if themes.scan(s.win, themes.row("row:theme", "Off")) is None:
        raise Fail(f"{what}: no Follow the system row")
    time.sleep(0.4)
    s.reader.update()
    lines = [
        line
        for (name, _), line in s.reader.landmarks.items()
        if name == "settings-row" and line.get("key") == "theme"
    ]
    if len(lines) != 1:
        raise Fail(f"{what}: {len(lines)} settings-row lines for theme in the record")
    reset = any(
        c.get("group") == "row:theme" and c.get("label") == "Reset to default" for c in themes.controls(s.win)
    )
    themes.close_settings(s.win)
    wrong = []
    for mark, there in (("changed dot", bool(lines[0].get("changed"))), ("Reset to default", reset)):
        if there != changed:
            wrong.append(f"{what}: the Follow the system row has {'a' if there else 'no'} {mark}")
    return wrong


def after_row_reset(settings, what, picked=None, tokens=None, then=None):
    """What is wrong unless, from `settings`, the Follow the system row's reset leaves the window following Omarchy
    with `picked` and `tokens` on top and every other key still in the file, through a theme switch and a new window.
    `then` checks more in that new window."""
    with Scene("fake-a", settings) as s:
        wrong = row_marks(s, f"{what}, before the reset", True)
        reset_follow_row(s)
        lost = [key for key in settings if key != "theme" and key not in s.theme_keys()]
        wrong += [f"{what}: the reset took {', '.join(lost)} out of the file"] if lost else []
        wrong += still_follows(s, f"{what}, after the reset", "fake-a", picked, tokens)
        wrong += row_marks(s, f"{what}, after the reset", False)
        s.omarchy.switch("fake-b")
        wrong += still_follows(s, f"{what}, then theme set", "fake-b", picked, tokens)
        kept = s.path.read_text(encoding="utf-8")
    with Scene("fake-b", kept) as again:
        wrong += still_follows(again, f"{what}, started again", "fake-b", picked, tokens)
        wrong += row_marks(again, f"{what}, started again", False)
        again.omarchy.switch("fake-a")
        wrong += still_follows(again, f"{what}, started again, then theme set", "fake-a", picked, tokens)
        if then:
            wrong += then(again)
    return wrong


def cards_come_back(s):
    """What is wrong unless turning Follow the system off shows the saved dark card, both cards still in the file."""
    s.appearance_page()
    s.click_row("row:theme", "Off")
    wrong = []
    if not themes.wait_for(lambda: s.theme_line().get("id") == "ink", LIVE):
        wrong.append(f"saved cards, following turned off: id {s.theme_line().get('id')!r}, want 'ink'")
    saved = (s.value("theme_dark"), s.value("theme_light"))
    if saved != ("ink", "paper-light"):
        wrong.append(f"saved cards, following turned off: the file holds {saved}, want ('ink', 'paper-light')")
    return wrong + row_marks(s, "saved cards, following turned off", True)


def o20():
    colour = {"background": TOKEN_OVERRIDE}
    background = {"background": PICKED_BACKGROUND}
    wrong = []
    for what, settings in (("chosen", {"theme": "omarchy", "colors": colour}), ("by default", {})):
        with Scene("fake-a", settings) as s:
            wrong += row_marks(s, f"following, {what}", False)
    saved = {"theme": "dark", "terminal_colors": background}
    wrong += after_row_reset(saved, "saved dark, a terminal colour", background)
    cards = {"theme": "dark", "theme_dark": "ink", "theme_light": "paper-light"}
    wrong += after_row_reset(cards, "saved cards", then=cards_come_back)
    with Scene(None, {"theme": "dark"}) as s:
        reset_follow_row(s)
        if not themes.wait_for(lambda: "theme" not in s.theme_keys(), LIVE):
            wrong.append(f"without Omarchy the file holds theme {s.value('theme')!r} after the reset, want none")
    return wrong


# In NAMES order; O15 reads what every other window wrote, after them.
CHECKS = [o1, o2, o3, o4, o5, o6, o7, o8, o9, o10, o11, o12, o13, o14, None, o16, o17, o18, o19, o20]


def main():
    results = {}
    wanted = [n for n in NAMES if not ONLY or n in ONLY]

    def report(number, wrong):
        results[number] = not wrong
        line = f"PASS {number} {NAMES[number]}" if not wrong else f"FAIL {number} {NAMES[number]}: " + "; ".join(wrong)
        print(line, flush=True)

    for number, check in zip(NAMES, CHECKS):
        if number not in wanted or check is None:
            continue
        try:
            wrong = check()
        except (Fail, KeyError, IndexError, TypeError, ValueError, StopIteration, OSError) as error:
            wrong = [f"stopped: {error}"]
        report(number, wrong)
    if "O15" in wanted:
        ran = any(n in results for n in NAMES if n != "O15")
        report("O15", writes[:4] if ran else ["no window ran: run it with other checks"])
    passed = all(results.get(n) for n in wanted)
    if FAULT:
        print(f"fault run: failed checks {[n for n in wanted if not results.get(n)]}", flush=True)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
