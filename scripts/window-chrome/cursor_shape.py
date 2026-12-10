"""The pointer's shape on a gate's Xvfb, read the way the user sees it: XFixes' current cursor image, matched against
the cursor theme's own images.

boltty loads its cursors through x11rb from the Xcursor theme named by XCURSOR_THEME at the size XCURSOR_SIZE,
and x11rb gives the server no cursor name, so the shape is told by its pixels. `pin_theme` sets both variables (and
XCURSOR_PATH) in this process before any window starts, so the windows a gate starts inherit them; `Shapes` loads the
reference image for each shape with libXcursor from the same theme, trying the names gpui-ce tries, in its order
(crates/gpui_linux/src/linux/platform.rs, cursor_style_to_icon_names); `Pointer` reads the image on show with
XFixesGetCursorImage and names the shape whose reference it matches pixel for pixel.

The shape names are gpui's CursorStyle names: Arrow, IBeam, PointingHand, ResizeLeftRight, ResizeUpDown, ClosedHand
and OperationNotAllowed. A cursor that matches none is reported as `other WxH hot X,Y`.

gpui sets no cursor of its own for the arrow: a window that wants the arrow shows its parent's cursor, which on a
desktop is the theme's arrow on the root window. A bare Xvfb's root shows the X server's own cross instead, so
`Pointer` puts the theme's `left_ptr` on the root first, as a desktop session does.
"""

import ctypes
import ctypes.util
import os
import time
from pathlib import Path

THEME = "Adwaita"
SIZE = 24
ICON_PATH = "/usr/share/icons"

# gpui-ce's names for each style, in the order it tries them.
NAMES = {
    "Arrow": ("left_ptr",),
    "IBeam": ("text", "xterm"),
    "PointingHand": ("pointer", "hand", "hand2"),
    "ResizeLeftRight": ("ew-resize", "sb_h_double_arrow"),
    "ResizeUpDown": ("sb_v_double_arrow", "ns-resize"),
    "ClosedHand": ("closedhand", "grabbing", "hand2"),
    "OperationNotAllowed": ("not-allowed", "crossed_circle"),
}


# The expected shape per control kind of the control record (RECORD.md, "Cursor shapes"): a field takes text, every
# other kind is clicked; a disabled control of any kind shows that it cannot be used.
TEXT_KINDS = {"field", "text-area"}


def control_shape(control):
    """The shape the pointer must show over a control of the record."""
    if not control["enabled"]:
        return "OperationNotAllowed"
    return "IBeam" if control["kind"] in TEXT_KINDS else "PointingHand"


class ShapeError(Exception):
    pass


def pin_theme():
    """Pins the cursor theme, size and search path for this process and every window it starts."""
    if not (Path(ICON_PATH) / THEME / "cursors").is_dir():
        raise ShapeError(f"cursor theme {THEME} is not installed in {ICON_PATH}")
    os.environ.update(XCURSOR_THEME=THEME, XCURSOR_SIZE=str(SIZE), XCURSOR_PATH=ICON_PATH)


def _library(name):
    found = ctypes.util.find_library(name)
    if not found:
        raise ShapeError(f"lib{name} not found")
    return ctypes.CDLL(found)


class _XcursorImage(ctypes.Structure):
    _fields_ = [
        ("version", ctypes.c_uint32),
        ("size", ctypes.c_uint32),
        ("width", ctypes.c_uint32),
        ("height", ctypes.c_uint32),
        ("xhot", ctypes.c_uint32),
        ("yhot", ctypes.c_uint32),
        ("delay", ctypes.c_uint32),
        ("pixels", ctypes.POINTER(ctypes.c_uint32)),
    ]


class _XFixesCursorImage(ctypes.Structure):
    _fields_ = [
        ("x", ctypes.c_short),
        ("y", ctypes.c_short),
        ("width", ctypes.c_ushort),
        ("height", ctypes.c_ushort),
        ("xhot", ctypes.c_ushort),
        ("yhot", ctypes.c_ushort),
        ("cursor_serial", ctypes.c_ulong),
        ("pixels", ctypes.POINTER(ctypes.c_ulong)),
        ("atom", ctypes.c_ulong),
        ("name", ctypes.c_char_p),
    ]


class Shapes:
    """The theme's image for each shape: (width, height, xhot, yhot, pixels as a tuple of 32-bit ARGB)."""

    def __init__(self):
        xcursor = _library("Xcursor")
        xcursor.XcursorLibraryLoadImage.restype = ctypes.POINTER(_XcursorImage)
        xcursor.XcursorLibraryLoadImage.argtypes = [ctypes.c_char_p, ctypes.c_char_p, ctypes.c_int]
        xcursor.XcursorImageDestroy.argtypes = [ctypes.POINTER(_XcursorImage)]
        self.images = {}
        for shape, names in NAMES.items():
            for name in names:
                image = xcursor.XcursorLibraryLoadImage(name.encode(), THEME.encode(), SIZE)
                if image:
                    i = image.contents
                    self.images[shape] = (
                        i.width,
                        i.height,
                        i.xhot,
                        i.yhot,
                        tuple(i.pixels[k] for k in range(i.width * i.height)),
                    )
                    xcursor.XcursorImageDestroy(image)
                    break
            else:
                raise ShapeError(f"{THEME} has none of {names} for {shape}")
        # Every shape must look different, or a check could pass on the wrong one.
        seen = {}
        for shape, image in self.images.items():
            if image in seen.values():
                twin = next(s for s, i in seen.items() if i == image)
                raise ShapeError(f"{THEME} draws {shape} and {twin} alike")
            seen[shape] = image

    def name(self, width, height, xhot, yhot, pixels):
        for shape, (w, h, x, y, ref) in self.images.items():
            if (w, h, x, y) == (width, height, xhot, yhot) and all(
                abs(((a >> s) & 255) - ((b >> s) & 255)) <= 2
                for a, b in zip(pixels, ref)
                for s in (0, 8, 16, 24)
            ):
                return shape
        return f"other {width}x{height} hot {xhot},{yhot}"


class Pointer:
    """The cursor on show on one X display."""

    def __init__(self, display, shapes):
        self.shapes = shapes
        self.x11 = _library("X11")
        self.xfixes = _library("Xfixes")
        self.x11.XOpenDisplay.restype = ctypes.c_void_p
        self.x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
        self.x11.XCloseDisplay.argtypes = [ctypes.c_void_p]
        self.x11.XFree.argtypes = [ctypes.c_void_p]
        self.xfixes.XFixesQueryExtension.argtypes = [
            ctypes.c_void_p,
            ctypes.POINTER(ctypes.c_int),
            ctypes.POINTER(ctypes.c_int),
        ]
        self.xfixes.XFixesGetCursorImage.restype = ctypes.POINTER(_XFixesCursorImage)
        self.xfixes.XFixesGetCursorImage.argtypes = [ctypes.c_void_p]
        self.display = self.x11.XOpenDisplay(display.encode())
        if not self.display:
            raise ShapeError(f"cannot open X display {display}")
        event, error = ctypes.c_int(), ctypes.c_int()
        if not self.xfixes.XFixesQueryExtension(self.display, ctypes.byref(event), ctypes.byref(error)):
            raise ShapeError("the X server has no XFixes")
        self._cache = (None, None)
        # The desktop's arrow on the root window, which every window that sets no cursor of its own shows.
        xcursor = _library("Xcursor")
        xcursor.XcursorLibraryLoadCursor.restype = ctypes.c_ulong
        xcursor.XcursorLibraryLoadCursor.argtypes = [ctypes.c_void_p, ctypes.c_char_p]
        self.x11.XDefaultRootWindow.restype = ctypes.c_ulong
        self.x11.XDefaultRootWindow.argtypes = [ctypes.c_void_p]
        self.x11.XDefineCursor.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_ulong]
        self.x11.XSync.argtypes = [ctypes.c_void_p, ctypes.c_int]
        arrow = xcursor.XcursorLibraryLoadCursor(self.display, NAMES["Arrow"][0].encode())
        if not arrow:
            raise ShapeError(f"cannot load {NAMES['Arrow'][0]} from {THEME}")
        self.x11.XDefineCursor(self.display, self.x11.XDefaultRootWindow(self.display), arrow)
        self.x11.XSync(self.display, 0)

    def shape(self):
        """The name of the shape on show now."""
        image = self.xfixes.XFixesGetCursorImage(self.display)
        if not image:
            raise ShapeError("XFixesGetCursorImage returned nothing")
        try:
            i = image.contents
            if i.cursor_serial == self._cache[0]:
                return self._cache[1]
            pixels = tuple(i.pixels[k] & 0xFFFFFFFF for k in range(i.width * i.height))
            name = self.shapes.name(i.width, i.height, i.xhot, i.yhot, pixels)
            self._cache = (i.cursor_serial, name)
            return name
        finally:
            self.x11.XFree(image)

    def wait(self, want, timeout=1.5):
        """The shape once it is `want`, or the last one seen when `timeout` runs out (the window sets the cursor on
        the frame after the pointer moves)."""
        end = time.monotonic() + timeout
        while True:
            got = self.shape()
            if got == want or time.monotonic() > end:
                return got
            time.sleep(0.05)

    def close(self):
        if self.display:
            self.x11.XCloseDisplay(self.display)
            self.display = None
