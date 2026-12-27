#!/usr/bin/env python3
"""Gate for inline images in the gpui-ce window: Kitty graphics and iTerm2 inline images (Marc, Y15 A and Y16 B).

Usage: gate_images.py [--app PATH] [--fault NAME] [--keep] [--only I1|I2|...]

Runs boltty (--app, else $BOLTTY_BIN, else target/release/boltty) under Xvfb at scale 1 (device px =
logical px) in the side tabs harness, one fresh window per check: bash, Editor input, one pane, PATH=/usr/bin:/bin,
cursor blink, animations and the startup animation off (nothing moves but what a check makes move).
Each check writes the exact bytes a program would print to a file in HOME, and the pane runs `cat FILE; sleep 600`
through the owner API: the bytes switch to the alternate screen and clear it first, so the pane draws the plain
grid (no block spacing) and nothing else moves. Pixels come from a screenshot of the window; the grid's geometry
from the "pane-text" landmark (its left edge and top are cell (0, 0)'s; cell width = its width / the server's column
count; row height = its height; its row_tops field, when there, gives each row's top) and the screen's rows and
columns from the owner API. The background is the colour at the centre of cell (rows - 2, cols - 2), read after the
clear. Colours match within 8 per channel.

Limits, from the old window's image design (docs/design-m2.md, "Kitty images"): encoded transfer at most 16 MiB,
decoded images at most 4096 px per axis, nearest sampling. Images below are made by the gate with PIL; Kitty
commands are ESC _ G <keys> ; <base64> ESC \\ with q=2 (no replies) and C=1 (the cursor stays), payloads over 4096
base64 characters sent in m=1 chunks; iTerm2 images are OSC 1337 ; File=<keys> : <base64> BEL. A cell (r, c) is 0-based.

Expected results, fixed before the run:
  I1 kitty-at-origin     a 16 x 16 opaque red RGBA image (f=32) at cell (0, 0) with c=4, r=2: within 3 s red at the
                         centre of the 4 x 2 cell area; the background at the centre of cell (0, 4).
  I2 kitty-placed        the same at cell (5, 10): red at the area's centre; the background at the centres of the
                         cells one outside each edge: (4, 11), (7, 11), (5, 9) and (5, 14).
  I3 kitty-scrolls       the same at cell (30, 0), then 30 lines printed from the bottom row: red at the centre of the
                         area at rows 0-1 (it moved up exactly 30 rows); the screen's row 0 is still the image's row.
  I4 kitty-delete        the I1 image, then a=d,d=a (delete all): within 2 s the background at the area's centre.
  I5 kitty-one-upload    one image sent once (a=t, i=77), placed twice (a=p, i=77, at (0, 0) and at (5, 10)): red at
                         both areas' centres, and the request log (BOLTTY_REQUEST_LOG) holds exactly one image_pixels
                         line: the window fetches an image's pixels once, however often it is placed (record
                         contract: one log line named image_pixels per fetch).
  I6 kitty-formats       pure blue (0, 0, 255) as RGB (f=24), RGBA (f=32) and PNG (f=100), 8 x 8 each, at cells (0, 0),
                         (3, 0) and (6, 0) with c=4, r=2: blue at each area's centre (a swapped channel shows red).
  I7 kitty-bad-input     at (0, 0) bad base64 ("@@@@"); at (3, 0) an oversized image (s=4097, v=1, its 4097 RGBA
                         pixels sent in chunks); at (6, 0) a red 1 x 1 image with an unknown key (Z=9): background at
                         all three areas' centres; the window keeps running and, after them, a red image at (9, 0)
                         shows red within 3 s.
  I8 kitty-large         a 4096 x 4096 blue PNG at (0, 0) with c=4, r=2: blue at the area's centre and the background
                         at cell (0, 4) within 5 s (scaled into its cells); then, after 1 s, 0 frames drawn in 5 s
                         (BOLTTY_FRAME_TRACE).
  I9 pi-protocol         `printf '%s\\n' "${PI_IMAGE_PROTOCOL-unset}"` prints kitty in the first pane and in a new
                         pane (Ctrl+Shift+D); in a window started with PI_IMAGE_PROTOCOL=iterm2 it prints iterm2.
  I10 iterm2-inline      an 8 x 8 blue PNG, File=inline=1;width=4;height=2;preserveAspectRatio=0 at cell (0, 0): the
                         blue pixels' bounding box is exactly the 4 x 2 cell area (each edge within 1 px), and the
                         cursor (owner API) is then at row 2, column 0, the line below the image.
  I11 iterm2-sizes       a 40 x 20 blue PNG drawn six times, each at column 0 of its own band of rows; each band's
                         blue bounding box (left edge at the band's cell 0, top at its first row's top) is:
                           A width=4;height=2;preserveAspectRatio=0        4 cw x 2 ch
                           B width=80px;height=30px;preserveAspectRatio=0  80 x 30
                           C width=auto;height=auto                        40 x 20 (the image's own size)
                           D width=80px;height=80px (preserved aspect)     80 x 40, at the box's top left
                           E width=10;height=auto (preserved aspect)       10 cw x 5 cw
                           F width=50%;height=2;preserveAspectRatio=0      half the grid's width x 2 ch
                         (cw, ch: cell width and row height; cw may be fractional, 9.6 at this size). B and C to the pixel;
                         A, D, E and F, where a fraction can arise, within 1 px.
  I12 iterm2-download    an 8 x 8 blue PNG with File=name=<base64 "gate-download.png">;inline=0: no blue pixel in the
                         pane within 3 s, and no file named gate-download.png anywhere under the window's folders
                         (HOME, XDG folders), HOME/Downloads included.
  I13 iterm2-bad-input   bad base64, an oversized image (a 4097 x 1 PNG) and a payload cut short (its OSC ended with
                         BEL half way through the base64), each followed by a line "after-<n>": no blue pixel in the
                         pane, the window keeps running, and the screen (owner API) shows after-1, after-2, after-3 on
                         three rows of their own.
  I15 iterm2-jpeg-gif    a 16 x 16 blue JPEG through OSC 1337 (inline=1;width=4;height=2;preserveAspectRatio=0) at
                         (0, 0): blue within 16 per channel (JPEG is lossy) at the area's centre; a two-frame GIF,
                         first frame blue and second red, the same way at (3, 0): blue at its centre (the first frame).
  I16 iterm2-jpeg-large  a valid 5000 x 1 JPEG (over the 4096 px axis limit, a payload of a few KiB) through OSC 1337
                         at (0, 0), then the line "after-jpeg": no blue pixel in the pane, the window keeps running,
                         and the screen shows after-jpeg on a row of its own.

Prints one "PASS In name" or "FAIL In name: why" line per check, then PASS (exit 0) or FAIL (exit 1). Planted faults
(I14; a boltty built with the control-faults feature, see control_record.rs), each failing its check:
  kitty-image-hidden I1, image-offset-by-one I2, image-stays-on-scroll I3, image-delete-ignored I4,
  image-pixels-per-placement I5, image-channels-swapped I6, image-limits-off I7, image-idle-redraw I8,
  pi-protocol-overwritten I9, iterm2-cursor-stays I10, iterm2-height-ignored I11, iterm2-download-drawn I12,
  iterm2-bad-input-drawn I13, iterm2-gif-last-frame I15, image-limits-off I16 (as I7).
"""

import base64
import io
import os
import shutil
import sys
import tempfile
import time
from pathlib import Path

import numpy as np
from PIL import Image

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent / "side-tabs"))
sys.path.insert(0, str(HERE.parent / "window-chrome"))
from chrome_harness import Fail, until
from pane_api import blocks, screen, to_shell, wait_for
from side_window import SideWindow

ARGS = sys.argv[1:]


def arg(name, default=None):
    return ARGS[ARGS.index(name) + 1] if name in ARGS else default


APP = Path(
    arg("--app", os.environ.get("BOLTTY_BIN", REPO / "target/release/boltty"))
).resolve()
FAULT = arg("--fault")
KEEP = "--keep" in ARGS
ONLY = arg("--only")

FIXED_PATH = "/usr/bin:/bin"
RED, BLUE = (255, 0, 0), (0, 0, 255)
TOLERANCE = 8
JPEG_TOLERANCE = 16
DRAW_SECONDS = 3.0
LARGE_SECONDS = 5.0
IDLE_SECONDS = 5.0
CHUNK = 4096
ESC = b"\x1b"
ALT_SCREEN = ESC + b"[?1049h" + ESC + b"[2J" + ESC + b"[H"

NAMES = {
    "I1": "kitty-at-origin",
    "I2": "kitty-placed",
    "I3": "kitty-scrolls",
    "I4": "kitty-delete",
    "I5": "kitty-one-upload",
    "I6": "kitty-formats",
    "I7": "kitty-bad-input",
    "I8": "kitty-large",
    "I9": "pi-protocol",
    "I10": "iterm2-inline",
    "I11": "iterm2-sizes",
    "I12": "iterm2-download",
    "I13": "iterm2-bad-input",
    "I15": "iterm2-jpeg-gif",
    "I16": "iterm2-jpeg-large",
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


# ---------------------------------------------------------------- the bytes a program prints


def at(row, col):
    """Moves the cursor to the 0-based cell (row, col)."""
    return ESC + b"[%d;%dH" % (row + 1, col + 1)


def pixels(colour, width, height, mode):
    """Raw bytes of a solid image: mode RGB or RGBA."""
    return Image.new(
        mode, (width, height), colour + ((255,) if mode == "RGBA" else ())
    ).tobytes()


def png(colour, width, height):
    out = io.BytesIO()
    Image.new("RGB", (width, height), colour).save(out, format="PNG")
    return out.getvalue()


def kitty(keys, payload=b""):
    """One Kitty graphics command, chunked when its base64 is longer than CHUNK."""
    data = base64.b64encode(payload)
    if len(data) <= CHUNK:
        return ESC + b"_G" + keys.encode() + b";" + data + ESC + b"\\"
    parts = [data[i : i + CHUNK] for i in range(0, len(data), CHUNK)]
    out = ESC + b"_G" + keys.encode() + b",m=1;" + parts[0] + ESC + b"\\"
    for part in parts[1:-1]:
        out += ESC + b"_Gm=1;" + part + ESC + b"\\"
    return out + ESC + b"_Gm=0;" + parts[-1] + ESC + b"\\"


def kitty_rgba(colour, row, col, extra="", size=16):
    return at(row, col) + kitty(
        f"a=T,f=32,s={size},v={size},c=4,r=2,C=1,q=2{extra}",
        pixels(colour, size, size, "RGBA"),
    )


def iterm(keys, payload):
    return (
        b"\x1b]1337;File=" + keys.encode() + b":" + base64.b64encode(payload) + b"\x07"
    )


# ---------------------------------------------------------------- the window and its grid


class Grid:
    """The pane's cell geometry, from the pane-text landmark and the server's screen."""

    def __init__(self, win, pane):
        line = win.landmark_lines("pane-text").get(0) or {}
        box = line.get("box")
        if not box or box[2] <= 0:
            raise Fail("no pane-text landmark to place the grid")
        reply = screen(win, pane)
        self.rows, self.cols = reply["rows"], reply["cols"]
        self.x0, self.y0 = box[0], box[1]
        self.cw, self.ch = box[2] / self.cols, box[3]
        self.tops = line.get("row_tops") or []

    def top(self, row):
        return self.y0 + (self.tops[row] if row < len(self.tops) else row * self.ch)

    def area(self, row, col, cols, rows):
        """[x, y, w, h] of the cells from (row, col), cols wide and rows high."""
        top = self.top(row)
        return [
            self.x0 + col * self.cw,
            top,
            cols * self.cw,
            self.top(row + rows) - top,
        ]

    def centre(self, row, col, cols=1, rows=1):
        x, y, w, h = self.area(row, col, cols, rows)
        return int(x + w / 2), int(y + h / 2)

    def pane_area(self):
        return [self.x0, self.y0, self.cols * self.cw, self.top(self.rows) - self.y0]


def colour_at(image, point):
    x, y = point
    return tuple(int(v) for v in image[y, x])


def near(colour, want, tolerance=TOLERANCE):
    return all(abs(a - b) <= tolerance for a, b in zip(colour, want))


def blue_box(image, area):
    """The bounding box [x, y, w, h] of pure-blue pixels inside `area`, or None."""
    x, y, w, h = (round(v) for v in area)
    part = image[y : y + h, x : x + w].astype(int)
    mask = (
        (part[:, :, 2] >= 255 - TOLERANCE)
        & (part[:, :, 0] <= TOLERANCE)
        & (part[:, :, 1] <= TOLERANCE)
    )
    ys, xs = np.nonzero(mask)
    if not len(xs):
        return None
    return [
        x + int(xs.min()),
        y + int(ys.min()),
        int(xs.max() - xs.min() + 1),
        int(ys.max() - ys.min() + 1),
    ]


def show(win, pane, name, data):
    """Writes `data` to HOME/<name>.bin and has the pane print it, then wait."""
    path = win.work / "home" / f"{name}.bin"
    path.write_bytes(data)
    to_shell(win, pane, f"cat ~/{name}.bin; sleep 600\r".encode())


def ready(win):
    pane = win.pane_of(0)
    until(lambda: win.cwd(pane).endswith("/HIH"), "the shell starts", 20)
    time.sleep(1.0)
    return pane


def prepared(win, pane):
    """Clears to the alternate screen, measures the grid and the background, and returns (grid, background)."""
    show(win, pane, "clear", ALT_SCREEN)
    time.sleep(1.0)
    grid = Grid(win, pane)
    background = colour_at(win.shot("bg"), grid.centre(grid.rows - 2, grid.cols - 2))
    to_shell(win, pane, b"\x03")
    time.sleep(0.5)
    return grid, background


def colour_soon(win, point, want, seconds=DRAW_SECONDS, tolerance=TOLERANCE):
    """Whether the pixel at `point` shows `want` within `seconds`; and the last colour seen."""
    seen = [None]

    def test():
        seen[0] = colour_at(win.shot("probe"), point)
        return near(seen[0], want, tolerance)

    return wait_for(test, seconds), seen[0]


# ---------------------------------------------------------------- the checks


def i1(win):
    pane = ready(win)
    grid, bg = prepared(win, pane)
    show(win, pane, "i1", ALT_SCREEN + kitty_rgba(RED, 0, 0))
    red, seen = colour_soon(win, grid.centre(0, 0, 4, 2), RED)
    nxt = colour_at(win.shot("i1"), grid.centre(0, 4))
    check(
        "I1",
        red and near(nxt, bg),
        f"area centre {seen} (want red), cell (0, 4) {nxt} (want background {bg})",
    )


def i2(win):
    pane = ready(win)
    grid, bg = prepared(win, pane)
    show(win, pane, "i2", ALT_SCREEN + kitty_rgba(RED, 5, 10))
    red, seen = colour_soon(win, grid.centre(5, 10, 4, 2), RED)
    image = win.shot("i2")
    outside = {
        cell: colour_at(image, grid.centre(*cell))
        for cell in ((4, 11), (7, 11), (5, 9), (5, 14))
    }
    wrong = {cell: c for cell, c in outside.items() if not near(c, bg)}
    check(
        "I2",
        red and not wrong,
        f"area centre {seen} (want red); not background outside: {wrong} (background {bg})",
    )


def i3(win):
    pane = ready(win)
    grid, _ = prepared(win, pane)
    if grid.rows < 33:
        check(
            "I3",
            False,
            f"the screen has {grid.rows} rows, fewer than the 33 the check needs",
        )
        return
    lines = b"".join(b"\r\nline %d" % n for n in range(30))
    show(
        win,
        pane,
        "i3",
        ALT_SCREEN + kitty_rgba(RED, 30, 0) + at(grid.rows - 1, 0) + lines,
    )
    red, seen = colour_soon(win, grid.centre(0, 0, 4, 2), RED)
    check(
        "I3",
        red,
        f"after 30 lines the image should be at rows 0-1 (centre {seen}, want red)",
    )


def i4(win):
    pane = ready(win)
    grid, bg = prepared(win, pane)
    show(win, pane, "i4", ALT_SCREEN + kitty_rgba(RED, 0, 0))
    shown, _ = colour_soon(win, grid.centre(0, 0, 4, 2), RED)
    if not shown:
        check("I4", False, "the image to delete never showed")
        return
    to_shell(win, pane, b"\x03")
    time.sleep(0.3)
    show(win, pane, "i4d", kitty("a=d,d=a,q=2"))
    gone, seen = colour_soon(win, grid.centre(0, 0, 4, 2), bg, 2.0)
    check("I4", gone, f"after a=d the area's centre is {seen} (want background {bg})")


def i5(win):
    pane = ready(win)
    grid, _ = prepared(win, pane)
    log = win.work / "requests.log"
    data = ALT_SCREEN + kitty(
        "a=t,f=32,s=16,v=16,i=77,q=2", pixels(RED, 16, 16, "RGBA")
    )
    for row, col in ((0, 0), (5, 10)):
        data += at(row, col) + kitty("a=p,i=77,c=4,r=2,C=1,q=2")
    before = (
        [line.split()[:1] for line in log.read_text().splitlines()].count(
            ["image_pixels"]
        )
        if log.exists()
        else 0
    )
    show(win, pane, "i5", data)
    both = [
        colour_soon(win, grid.centre(r, c, 4, 2), RED) for r, c in ((0, 0), (5, 10))
    ]
    time.sleep(1.0)
    fetched = (
        [line.split()[:1] for line in log.read_text().splitlines()].count(
            ["image_pixels"]
        )
        if log.exists()
        else 0
    ) - before
    check(
        "I5",
        all(ok for ok, _ in both) and fetched == 1,
        f"both placements red: {[seen for _, seen in both]}; image_pixels fetches {fetched} (want 1)",
    )


def i6(win):
    pane = ready(win)
    grid, _ = prepared(win, pane)
    data = (
        ALT_SCREEN
        + at(0, 0)
        + kitty("a=T,f=24,s=8,v=8,c=4,r=2,C=1,q=2", pixels(BLUE, 8, 8, "RGB"))
        + at(3, 0)
        + kitty("a=T,f=32,s=8,v=8,c=4,r=2,C=1,q=2", pixels(BLUE, 8, 8, "RGBA"))
        + at(6, 0)
        + kitty("a=T,f=100,c=4,r=2,C=1,q=2", png(BLUE, 8, 8))
    )
    show(win, pane, "i6", data)
    got = {
        label: colour_soon(win, grid.centre(row, 0, 4, 2), BLUE)
        for label, row in (("RGB", 0), ("RGBA", 3), ("PNG", 6))
    }
    wrong = {label: seen for label, (ok, seen) in got.items() if not ok}
    check("I6", not wrong, f"not blue: {wrong}")


def i7(win):
    pane = ready(win)
    grid, bg = prepared(win, pane)
    oversized = kitty(
        "a=T,f=32,s=4097,v=1,c=4,r=2,C=1,q=2", pixels(RED, 4097, 1, "RGBA")
    )
    data = (
        ALT_SCREEN
        + at(0, 0)
        + ESC
        + b"_Ga=T,f=32,s=1,v=1,c=4,r=2,C=1,q=2;@@@@"
        + ESC
        + b"\\"
        + at(3, 0)
        + oversized
        + at(6, 0)
        + kitty("a=T,f=32,s=1,v=1,c=4,r=2,C=1,q=2,Z=9", pixels(RED, 1, 1, "RGBA"))
        + at(9, 0)
        + kitty_rgba(RED, 9, 0)
    )
    show(win, pane, "i7", data)
    good, seen = colour_soon(win, grid.centre(9, 0, 4, 2), RED)
    image = win.shot("i7")
    drawn = {row: colour_at(image, grid.centre(row, 0, 4, 2)) for row in (0, 3, 6)}
    wrong = {row: c for row, c in drawn.items() if not near(c, bg)}
    alive = win.process.poll() is None
    check(
        "I7",
        alive and good and not wrong,
        f"window running {alive}; the good image after them {seen} (want red); drawn where nothing should be: {wrong}",
    )


def i8(win):
    pane = ready(win)
    grid, bg = prepared(win, pane)
    show(
        win,
        pane,
        "i8",
        ALT_SCREEN
        + at(0, 0)
        + kitty("a=T,f=100,c=4,r=2,C=1,q=2", png(BLUE, 4096, 4096)),
    )
    blue, seen = colour_soon(win, grid.centre(0, 0, 4, 2), BLUE, LARGE_SECONDS)
    nxt = colour_at(win.shot("i8"), grid.centre(0, 4))
    time.sleep(1.0)
    before = win.frame_count()
    time.sleep(IDLE_SECONDS)
    frames = win.frame_count() - before
    check(
        "I8",
        blue and near(nxt, bg) and frames == 0,
        f"area centre {seen} (want blue), cell (0, 4) {nxt} (want background); {frames} frames in {IDLE_SECONDS:g} s idle",
    )


def protocol_of(win, pane):
    count = len(blocks(win, pane))
    to_shell(win, pane, b"printf '%s\\n' \"${PI_IMAGE_PROTOCOL-unset}\"\r")
    until(
        lambda: any(b.get("complete") for b in blocks(win, pane)[count:]),
        "the printf",
        10,
    )
    return (blocks(win, pane)[count].get("output") or "").strip()


def i9_first(found):
    def run(win):
        pane = ready(win)
        found["first pane"] = protocol_of(win, pane)
        win.key("ctrl+shift+d")
        until(lambda: len(win.panes()) == 2, "the split opens", 10)
        (second,) = [p for p in win.panes() if p != pane]
        until(lambda: win.cwd(second).endswith("/HIH"), "the new pane's shell", 20)
        time.sleep(1.0)
        found["new pane"] = protocol_of(win, second)

    return run


def i9_user(found):
    def run(win):
        found["user's iterm2"] = protocol_of(win, ready(win))

    return run


def i10(win):
    pane = ready(win)
    grid, _ = prepared(win, pane)
    show(
        win,
        pane,
        "i10",
        ALT_SCREEN
        + at(0, 0)
        + iterm("inline=1;width=4;height=2;preserveAspectRatio=0", png(BLUE, 8, 8)),
    )
    want = grid.area(0, 0, 4, 2)
    got = [None]
    wait_for(
        lambda: (
            got.__setitem__(0, blue_box(win.shot("i10"), grid.pane_area())) or got[0]
        ),
        DRAW_SECONDS,
    )
    box = got[0]
    fits = box is not None and all(abs(a - b) <= 1 for a, b in zip(box, want))
    cursor = screen(win, pane).get("cursor")
    check(
        "I10",
        fits and cursor == [2, 0],
        f"blue box {box} (want {[round(v, 1) for v in want]}); cursor {cursor} (want [2, 0])",
    )


SIZES = (
    ("A", "width=4;height=2;preserveAspectRatio=0", lambda g: (4 * g.cw, 2 * g.ch), 1),
    ("B", "width=80px;height=30px;preserveAspectRatio=0", lambda g: (80, 30), 0),
    ("C", "width=auto;height=auto", lambda g: (40, 20), 0),
    ("D", "width=80px;height=80px", lambda g: (80, 40), 1),
    ("E", "width=10;height=auto", lambda g: (10 * g.cw, 5 * g.cw), 1),
    (
        "F",
        "width=50%;height=2;preserveAspectRatio=0",
        lambda g: (g.cols * g.cw / 2, 2 * g.ch),
        1,
    ),
)
SIZE_BAND_ROWS = 5


def i11(win):
    pane = ready(win)
    grid, _ = prepared(win, pane)
    image = png(BLUE, 40, 20)
    data = ALT_SCREEN
    for n, (_, keys, _, _) in enumerate(SIZES):
        data += at(n * SIZE_BAND_ROWS, 0) + iterm(f"inline=1;{keys}", image)
    show(win, pane, "i11", data)
    time.sleep(DRAW_SECONDS)
    shot = win.shot("i11")
    wrong = []
    for n, (label, keys, size, slack) in enumerate(SIZES):
        band = grid.area(n * SIZE_BAND_ROWS, 0, grid.cols, SIZE_BAND_ROWS)
        box = blue_box(shot, band)
        w, h = size(grid)
        want = [band[0], band[1], w, h]
        if box is None or any(abs(a - b) > slack for a, b in zip(box, want)):
            wrong.append(f"{label} {keys}: {box} (want {[round(v, 1) for v in want]})")
    check("I11", not wrong, "; ".join(wrong))


def i12(win):
    pane = ready(win)
    grid, _ = prepared(win, pane)
    name = base64.b64encode(b"gate-download.png").decode()
    show(
        win,
        pane,
        "i12",
        ALT_SCREEN + at(0, 0) + iterm(f"name={name};inline=0", png(BLUE, 8, 8)),
    )
    time.sleep(DRAW_SECONDS)
    box = blue_box(win.shot("i12"), grid.pane_area())
    written = [str(p) for p in win.work.rglob("gate-download.png")]
    downloads = win.work / "home/Downloads"
    if downloads.exists():
        written += [str(p) for p in downloads.iterdir()]
    check(
        "I12",
        box is None and not written,
        f"blue drawn at {box}; files written {written}",
    )


def i13(win):
    pane = ready(win)
    grid, _ = prepared(win, pane)
    whole = base64.b64encode(png(BLUE, 8, 8))
    data = (
        ALT_SCREEN
        + at(0, 0)
        + b"\x1b]1337;File=inline=1;width=4;height=2:@@@@\x07after-1\r\n"
        + iterm("inline=1;width=4;height=2", png(BLUE, 4097, 1))
        + b"after-2\r\n"
        + b"\x1b]1337;File=inline=1;width=4;height=2:"
        + whole[: len(whole) // 2]
        + b"\x07after-3\r\n"
    )
    show(win, pane, "i13", data)
    time.sleep(DRAW_SECONDS)
    box = blue_box(win.shot("i13"), grid.pane_area())
    rows = [row.strip() for row in screen(win, pane)["lines"]]
    texts = [row for row in rows if row.startswith("after-")]
    alive = win.process.poll() is None
    check(
        "I13",
        alive and box is None and texts == ["after-1", "after-2", "after-3"],
        f"window running {alive}; blue drawn at {box}; rows with text after the images: {texts}",
    )


def encoded(fmt, frames, size):
    """An image file of solid frames in format `fmt` (JPEG, GIF), each frame one colour, `size` (w, h)."""
    out = io.BytesIO()
    images = [Image.new("RGB", size, colour) for colour in frames]
    if fmt == "GIF":
        images[0].save(
            out,
            format="GIF",
            save_all=True,
            append_images=images[1:],
            duration=500,
            loop=0,
        )
    else:
        images[0].save(out, format=fmt, quality=95)
    return out.getvalue()


def i15(win):
    pane = ready(win)
    grid, _ = prepared(win, pane)
    keys = "inline=1;width=4;height=2;preserveAspectRatio=0"
    data = (
        ALT_SCREEN
        + at(0, 0)
        + iterm(keys, encoded("JPEG", [BLUE], (16, 16)))
        + at(3, 0)
        + iterm(keys, encoded("GIF", [BLUE, RED], (16, 16)))
    )
    show(win, pane, "i15", data)
    jpeg, jpeg_seen = colour_soon(
        win, grid.centre(0, 0, 4, 2), BLUE, tolerance=JPEG_TOLERANCE
    )
    gif, gif_seen = colour_soon(win, grid.centre(3, 0, 4, 2), BLUE)
    check(
        "I15",
        jpeg and gif,
        f"JPEG centre {jpeg_seen} (want blue within {JPEG_TOLERANCE}); GIF centre {gif_seen} (want its first frame, blue)",
    )


def i16(win):
    pane = ready(win)
    grid, _ = prepared(win, pane)
    data = (
        ALT_SCREEN
        + at(0, 0)
        + iterm("inline=1", encoded("JPEG", [BLUE], (5000, 1)))
        + b"\r\nafter-jpeg\r\n"
    )
    show(win, pane, "i16", data)
    time.sleep(DRAW_SECONDS)
    box = blue_box(win.shot("i16"), grid.pane_area())
    rows = [row.strip() for row in screen(win, pane)["lines"]]
    alive = win.process.poll() is None
    check(
        "I16",
        alive and box is None and "after-jpeg" in rows,
        f"window running {alive}; blue drawn at {box}; after-jpeg on a row of its own: {'after-jpeg' in rows}",
    )


# ---------------------------------------------------------------- the windows


def config_writer(folder):
    folder.mkdir(parents=True, exist_ok=True)
    path = folder / "config.xml"
    path.write_text(
        '<?xml version="1.0"?>\n<boltty version="1">\n'
        "  <new_window_panes>1</new_window_panes>\n"
        "  <restore_layout>false</restore_layout>\n"
        "  <tools_panel>off</tools_panel>\n"
        "  <command_input>editor</command_input>\n"
        # Nothing else on screen moves, so I8's idle frames count the image alone.
        "  <cursor_blink>off</cursor_blink>\n"
        "  <animations>false</animations>\n"
        "</boltty>\n",
        encoding="utf-8",
    )
    return path


def with_window(number, step, extra_env=None):
    work = Path(tempfile.mkdtemp(prefix="boltty-images-"))
    try:
        try:
            win = SideWindow(
                work,
                APP,
                {},
                fault=FAULT,
                extra_env={
                    "SHELL": "/bin/bash",
                    "PATH": FIXED_PATH,
                    "BOLTTY_REQUEST_LOG": str(work / "scale-1/requests.log"),
                    **(extra_env or {}),
                },
                keep=KEEP,
                config_file=config_writer,
            )
        except Fail as error:
            check(number, False, f"the window did not start: {error}")
            return False
        try:
            until(lambda: win.screen("main-window"), "the window draws", 20)
            time.sleep(1.0)
            try:
                step(win)
            except (Fail, KeyError, IndexError, TypeError, ValueError) as error:
                if number not in results:
                    check(number, False, f"stopped: {error!r}")
        finally:
            win.close()
        return True
    finally:
        if not KEEP:
            shutil.rmtree(work, ignore_errors=True)


def pi_protocol():
    found = {}
    with_window("I9", i9_first(found))
    with_window("I9", i9_user(found), {"PI_IMAGE_PROTOCOL": "iterm2"})
    if "I9" in results:
        return
    want = {"first pane": "kitty", "new pane": "kitty", "user's iterm2": "iterm2"}
    check("I9", found == want, f"printed {found} (want {want})")


def main():
    if ONLY and ONLY not in NAMES:
        print(f"no such check: {ONLY}; the checks are {', '.join(NAMES)}", file=sys.stderr)
        return 2
    steps = {
        "I1": i1,
        "I2": i2,
        "I3": i3,
        "I4": i4,
        "I5": i5,
        "I6": i6,
        "I7": i7,
        "I8": i8,
        "I10": i10,
        "I11": i11,
        "I12": i12,
        "I13": i13,
        "I15": i15,
        "I16": i16,
    }
    for number in NAMES:
        if ONLY and number != ONLY:
            continue
        if number == "I9":
            pi_protocol()
        else:
            with_window(number, steps[number])
    wanted = [n for n in NAMES if not ONLY or n == ONLY]
    passed = all(results.get(n) for n in wanted)
    print("PASS" if passed else "FAIL")
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
