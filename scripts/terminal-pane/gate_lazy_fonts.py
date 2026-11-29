#!/usr/bin/env python3
"""Gate for loading bundled fonts only when they are used (Marc's decision of 2026-11-28): at start the window gives
gpui's text system only the interface font, the terminal font in effect, the editor's font when editor_font_family
names one, and the Nerd Fonts symbols fallback; any other bundled font is loaded when it is chosen, never because a
fallback wants one of its glyphs; and the window's memory at start falls by most of the unused fonts' size.

Usage: gate_lazy_fonts.py [--app PATH] [--only Z1|...|Z5] [--fault NAME] [--keep] [--measure]

  --measure  prints the resident memory at start (Z5's measure) of --app three times and their median, and exits:
             how Z5's baseline below was taken.

Windows are as gate_coding_fonts.py's (scripts/side-tabs/side_window.py at scale 1, bash, the classic command input,
cursor blink off, the theme graphite-dark, font_size 16, and a private FONTCONFIG_FILE holding DejaVu Sans Mono
alone, so a bundled family can only come from the bundle).

Record contract (to go into scripts/window-chrome/RECORD.md): the main-window screen line gains the field
"fonts_loaded": the family names of the bundled fonts the window has given gpui's text system so far, sorted, each
family once (all its faces count as one). As before, landmark `pane-text` has "font_family" and "cell_width".

The families of the bundle (assets/fonts, NOTICE): Inter (the interface font), JetBrains Mono (the default terminal
font), Symbols Nerd Font Mono (the symbols fallback), Geist and Geist Mono, and the six coding fonts Fira Code,
Cascadia Code, Monaspace Neon, Maple Mono, IBM Plex Mono and Iosevka.

Expected results, fixed before the run (seconds are the longest wait):
  Z1 start set   A window with the default config: within 3 s of its first frame fonts_loaded is exactly
                 ["Inter", "JetBrains Mono", "Symbols Nerd Font Mono"]. With no font_family the terminal font is the
                 bundled JetBrains Mono, not fontconfig's monospace (Marc's decision of 2026-11-28), so the fixture's
                 monospace (DejaVu Sans Mono, a system face) is not in it.
  Z2 editor font A window with editor_font_family "Iosevka": fonts_loaded is exactly
                 ["Inter", "Iosevka", "JetBrains Mono", "Symbols Nerd Font Mono"].
  Z3 chosen live In Z1's window, Fira Code chosen in Settings > Appearance's font menu: within 3 s fonts_loaded holds
                 "Fira Code" (and still every family of Z1), pane-text's font_family is "Fira Code" and its cell_width
                 is the advance of "m" in FiraCode-Regular.ttf (hmtx / unitsPerEm x 16, fontTools) within 0.05.
  Z4 no fallback A window with the default config: the shell prints one character that, of all the bundled fonts and
     loading     the fixture's DejaVu Sans Mono, only a coding font has (the lowest code point above U+00FF, outside
                 the private use areas, in a coding font's cmap and in none of Inter, JetBrains Mono, Geist, Geist
                 Mono, Symbols Nerd Font Mono and DejaVu Sans Mono; found from the files with fontTools); 2 s after
                 it is on screen, fonts_loaded is still exactly Z1's.
  Z5 memory      A window with the default config: the resident memory (VmRSS) of every process whose command line
                 names the window's work folder (the window and the session server it started, as speed.py's
                 processes_under counts them), 4 s after the first frame, is at most BASELINE_KB - 3/4 of UNUSED_KB:
                 BASELINE_KB is the median of three --measure runs of the pinned v2.0.0-dev.19 build (which loads
                 every bundled font at start), and UNUSED_KB the size of the bundled font files outside Z1's
                 families.

Prints one "PASS Zn name" or "FAIL Zn name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted faults
(BOLTTY_CONTROL_FAULT), each must fail its check:
  load-all-fonts        every bundled font is loaded at start, as before this change   -> Z1, Z2 and Z5
  lazy-font-not-loaded  a font chosen in Settings is not loaded                        -> Z3
"""

import re
import statistics
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import gate_coding_fonts as cf  # noqa: E402  (its windows, cells and font menu; the same arguments)
from chrome_harness import Fail  # noqa: E402

ARGS = sys.argv[1:]
ONLY = cf.ONLY
FAULT = cf.FAULT
MEASURE = "--measure" in ARGS
FONTS = cf.FONTS
START_SET = ["Inter", "JetBrains Mono", "Symbols Nerd Font Mono"]
EDITOR_SET = ["Inter", "Iosevka", "JetBrains Mono", "Symbols Nerd Font Mono"]
# Z5's baseline: the median VmRSS in KiB of three --measure runs of the pinned v2.0.0-dev.19 build
# (/tmp/boltty-pin.ygYpOw/boltty-gpui, 2026-11-28: 371020, 371604 and 368864 at load 6 to 8), which loads every
# bundled font at start. With UNUSED_KB 40830 (2026-11-28's assets) the limit is 340398 KiB.
BASELINE_KB = 371020
# The bundled fonts' files by family; the ones outside START_SET make UNUSED_KB.
START_FILES = ("Inter-", "JetBrainsMono-", "SymbolsNerdFontMono-")
CODING_STEMS = ("FiraCode", "CascadiaCode", "MonaspaceNeon", "MapleMono", "IBMPlexMono", "Iosevka")
OTHER_STEMS = ("Inter", "JetBrainsMono", "Geist", "GeistMono", "SymbolsNerdFontMono", "DejaVuSansMono")

NAMES = {"Z1": "start-set", "Z2": "editor-font", "Z3": "chosen-live", "Z4": "no-fallback-loading", "Z5": "memory"}
FAULTS = {"load-all-fonts": "Z1", "lazy-font-not-loaded": "Z3"}
results = {}


def check(number, passed, why=""):
    if number in results:
        return
    results[number] = bool(passed)
    print(f"PASS {number} {NAMES[number]}" if passed else f"FAIL {number} {NAMES[number]}: {why}", flush=True)


def loaded(win):
    """fonts_loaded from the main-window screen line, or None when the field is missing."""
    return (win.screen("main-window") or {}).get("fonts_loaded")


def font_files():
    return sorted(p for p in FONTS.iterdir() if p.suffix in (".ttf", ".otf"))


def unused_kb():
    return sum(p.stat().st_size for p in font_files() if not p.name.startswith(START_FILES)) // 1024


def only_in_coding_font():
    """The lowest code point above U+00FF, outside the private use areas, that a coding font has and none of the
    other bundled fonts or DejaVu Sans Mono has; None when there is none."""
    from fontTools.ttLib import TTFont

    def cmap(path):
        return set(TTFont(path, lazy=True).getBestCmap() or {})

    others = set()
    coding = set()
    for path in font_files():
        stem = path.stem.split("-")[0]
        if stem in OTHER_STEMS:
            others |= cmap(path)
        elif stem in CODING_STEMS:
            coding |= cmap(path)

    def private(c):
        return 0xE000 <= c <= 0xF8FF or c >= 0xF0000

    candidates = sorted(c for c in coding - others if c > 0xFF and not private(c) and chr(c).isprintable())
    return candidates[0] if candidates else None


def rss_kb(work):
    total = 0
    for pid in processes_under(work):
        try:
            status = Path(f"/proc/{pid}/status").read_text()
        except OSError:
            continue
        found = re.search(r"^VmRSS:\s+(\d+) kB", status, re.M)
        total += int(found.group(1)) if found else 0
    return total


def processes_under(work):
    """The window and the session server it started, as speed.py counts a run's own processes."""
    from speed import processes_under as under

    return under(work)


def guarded(numbers, run):
    try:
        run()
    except Exception as error:  # a crash fails the checks, never passes them
        for number in numbers:
            check(number, False, f"stopped: {type(error).__name__}: {error}")


def first_frame_then(win, seconds):
    cf.until(lambda: win.screen("main-window"), "the window draws", 20)
    time.sleep(seconds)


# ---------------------------------------------------------------- checks


def z1(win):
    first_frame_then(win, 0)
    got = cf.wait_for(lambda: loaded(win) == START_SET and loaded(win), 3)
    check("Z1", got == START_SET, f"fonts_loaded {loaded(win)!r}, want {START_SET}")


def z3(win):
    if loaded(win) is None:
        check("Z3", False, "the main-window screen has no fonts_loaded")
        return
    cf.choose_family(win, "Fira Code")
    cf.close_settings(win)
    want = cf.expected_cell("FiraCode")

    def done():
        text = cf.pane_text(win)
        cell = text.get("cell_width")
        fonts = loaded(win) or []
        return (
            "Fira Code" in fonts
            and all(family in fonts for family in START_SET)
            and text.get("font_family") == "Fira Code"
            and cell is not None
            and abs(float(cell) - want) <= cf.CELL_TOLERANCE
        )

    ok = cf.wait_for(done, 3)
    text = cf.pane_text(win)
    check(
        "Z3",
        ok,
        f"fonts_loaded {loaded(win)!r}, font_family {text.get('font_family')!r}, cell_width "
        f"{text.get('cell_width')!r} (want {want:.3f})",
    )


def z1_and_z3(win):
    if "Z1" in chosen():
        z1(win)
    else:
        first_frame_then(win, 1)
    if "Z3" in chosen():
        z3(win)


def z2(win):
    first_frame_then(win, 0)
    got = cf.wait_for(lambda: loaded(win) == EDITOR_SET and loaded(win), 3)
    check("Z2", got == EDITOR_SET, f"fonts_loaded {loaded(win)!r}, want {EDITOR_SET}")


def z4(win):
    first_frame_then(win, 0)
    code = only_in_coding_font()
    if code is None:
        check("Z4", False, "no character only a coding font has (the fixture fonts changed?)")
        return
    if loaded(win) is None:
        check("Z4", False, "the main-window screen has no fonts_loaded")
        return
    win.send(0, f"printf '\\U{code:08x}\\n'\n")
    try:
        cf.row_holding(win, chr(code), exclude="printf")
    except Fail:
        pass  # the screen's text is masked for agents; the character's place is not what is judged
    time.sleep(2)
    check("Z4", loaded(win) == START_SET, f"after U+{code:04X}: fonts_loaded {loaded(win)!r}, want {START_SET}")


def measure_once():
    holder = {}

    def step(win):
        first_frame_then(win, 4)
        holder["kb"] = rss_kb(win.work)

    cf.window({}, step)
    return holder["kb"]


def z5():
    if BASELINE_KB is None:
        check("Z5", False, "no baseline: run --measure on the pinned v2.0.0-dev.19 build and fix BASELINE_KB")
        return
    limit = BASELINE_KB - 3 * unused_kb() // 4
    kb = measure_once()
    check("Z5", kb <= limit, f"VmRSS at start {kb} KiB, want at most {limit} KiB (baseline {BASELINE_KB})")


def chosen():
    if ONLY:
        return [ONLY]
    if FAULT == "load-all-fonts":
        return ["Z1", "Z2", "Z5"]
    if FAULT:
        return [FAULTS[FAULT]]
    return list(NAMES)


def main():
    if MEASURE:
        runs = [measure_once() for _ in range(3)]
        print(f"VmRSS at start, KiB: {runs}; median {statistics.median(runs)}; unused fonts {unused_kb()} KiB")
        return 0
    if FAULT and FAULT not in FAULTS:
        print(f"FAIL: unknown fault {FAULT!r}; the faults are {', '.join(FAULTS)}")
        return 1
    wanted = chosen()
    if not cf.APP.is_file():
        for number in wanted:
            check(number, False, f"no boltty-gpui at {cf.APP}")
    else:
        if "Z1" in wanted or "Z3" in wanted:
            guarded([n for n in ("Z1", "Z3") if n in wanted], lambda: cf.window({}, z1_and_z3))
        if "Z2" in wanted:
            guarded(["Z2"], lambda: cf.window({"editor_font_family": "Iosevka"}, z2))
        if "Z4" in wanted:
            guarded(["Z4"], lambda: cf.window({}, z4))
        if "Z5" in wanted:
            guarded(["Z5"], z5)
    passed = all(results.get(n) for n in wanted)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
