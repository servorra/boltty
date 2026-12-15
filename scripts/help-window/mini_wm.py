#!/usr/bin/env python3
"""The smallest window manager a gate needs on its private Xvfb: it maps and places windows as they ask, and acts on
_NET_ACTIVE_WINDOW the way a desktop's window manager does, by raising the window and giving it the keyboard.

Usage: mini_wm.py LOG   (DISPLAY names the gate's Xvfb)

Without a window manager an X server ignores a program's request to bring one of its windows to the front (gpui sends
_NET_ACTIVE_WINDOW to the root window), so a gate could not tell whether the program asked at all. This one writes a
line to LOG for each request it acts on, "map WID", "configure WID WxH" and "active WID", each followed by the time
on the monotonic clock, and runs until it is terminated. It needs only libX11.
"""

import ctypes
import os
import select
import signal
import sys
import time

MAP_REQUEST = 20
CONFIGURE_REQUEST = 23
CLIENT_MESSAGE = 33
SUBSTRUCTURE_NOTIFY = 1 << 19
SUBSTRUCTURE_REDIRECT = 1 << 20
REVERT_TO_PARENT = 2
CURRENT_TIME = 0


class MapRequest(ctypes.Structure):
    _fields_ = [
        ("type", ctypes.c_int),
        ("serial", ctypes.c_ulong),
        ("send_event", ctypes.c_int),
        ("display", ctypes.c_void_p),
        ("parent", ctypes.c_ulong),
        ("window", ctypes.c_ulong),
    ]


class ConfigureRequest(ctypes.Structure):
    _fields_ = [
        ("type", ctypes.c_int),
        ("serial", ctypes.c_ulong),
        ("send_event", ctypes.c_int),
        ("display", ctypes.c_void_p),
        ("parent", ctypes.c_ulong),
        ("window", ctypes.c_ulong),
        ("x", ctypes.c_int),
        ("y", ctypes.c_int),
        ("width", ctypes.c_int),
        ("height", ctypes.c_int),
        ("border_width", ctypes.c_int),
        ("above", ctypes.c_ulong),
        ("detail", ctypes.c_int),
        ("value_mask", ctypes.c_ulong),
    ]


class ClientMessage(ctypes.Structure):
    _fields_ = [
        ("type", ctypes.c_int),
        ("serial", ctypes.c_ulong),
        ("send_event", ctypes.c_int),
        ("display", ctypes.c_void_p),
        ("window", ctypes.c_ulong),
        ("message_type", ctypes.c_ulong),
        ("format", ctypes.c_int),
        ("data", ctypes.c_long * 5),
    ]


class Event(ctypes.Union):
    _fields_ = [
        ("type", ctypes.c_int),
        ("map", MapRequest),
        ("configure", ConfigureRequest),
        ("client", ClientMessage),
        ("pad", ctypes.c_long * 24),
    ]


class Changes(ctypes.Structure):
    _fields_ = [
        ("x", ctypes.c_int),
        ("y", ctypes.c_int),
        ("width", ctypes.c_int),
        ("height", ctypes.c_int),
        ("border_width", ctypes.c_int),
        ("sibling", ctypes.c_ulong),
        ("stack_mode", ctypes.c_int),
    ]


ERROR_HANDLER = ctypes.CFUNCTYPE(ctypes.c_int, ctypes.c_void_p, ctypes.c_void_p)
# A window can be gone by the time its request is handled; the default handler would end this process.
IGNORE_ERRORS = ERROR_HANDLER(lambda display, error: 0)


def main(log_path):
    x11 = ctypes.CDLL("libX11.so.6")
    x11.XOpenDisplay.restype = ctypes.c_void_p
    x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
    x11.XDefaultRootWindow.restype = ctypes.c_ulong
    x11.XDefaultRootWindow.argtypes = [ctypes.c_void_p]
    x11.XInternAtom.restype = ctypes.c_ulong
    x11.XInternAtom.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_int]
    x11.XSelectInput.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_long]
    x11.XNextEvent.argtypes = [ctypes.c_void_p, ctypes.POINTER(Event)]
    x11.XPending.argtypes = [ctypes.c_void_p]
    x11.XConnectionNumber.argtypes = [ctypes.c_void_p]
    x11.XMapWindow.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
    x11.XRaiseWindow.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
    x11.XSetInputFocus.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_int, ctypes.c_ulong]
    x11.XConfigureWindow.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_uint, ctypes.POINTER(Changes)]
    x11.XSync.argtypes = [ctypes.c_void_p, ctypes.c_int]
    x11.XFlush.argtypes = [ctypes.c_void_p]
    x11.XSetErrorHandler(IGNORE_ERRORS)

    display = x11.XOpenDisplay(os.environ["DISPLAY"].encode())
    if not display:
        print("mini_wm: cannot open the display", file=sys.stderr)
        return 1
    root = x11.XDefaultRootWindow(display)
    active = x11.XInternAtom(display, b"_NET_ACTIVE_WINDOW", 0)
    x11.XSelectInput(display, root, SUBSTRUCTURE_REDIRECT | SUBSTRUCTURE_NOTIFY)
    x11.XSync(display, 0)
    log = open(log_path, "a", encoding="utf-8")  # noqa: SIM115  (open for the process's whole life)

    def say(text):
        log.write(f"{text} {time.monotonic():.3f}\n")
        log.flush()

    say("ready 0")
    running = [True]
    signal.signal(signal.SIGTERM, lambda *_: running.__setitem__(0, False))
    connection = x11.XConnectionNumber(display)
    event = Event()
    while running[0]:
        if not x11.XPending(display):
            try:
                select.select([connection], [], [], 0.1)
            except InterruptedError:
                pass
            continue
        x11.XNextEvent(display, ctypes.byref(event))
        if event.type == MAP_REQUEST:
            x11.XMapWindow(display, event.map.window)
            say(f"map {event.map.window}")
        elif event.type == CONFIGURE_REQUEST:
            request = event.configure
            changes = Changes(request.x, request.y, request.width, request.height, request.border_width,
                              request.above, request.detail)
            x11.XConfigureWindow(display, request.window, ctypes.c_uint(request.value_mask & 0x7F),
                                 ctypes.byref(changes))
            say(f"configure {request.window} {request.width}x{request.height}")
        elif event.type == CLIENT_MESSAGE and event.client.message_type == active:
            x11.XRaiseWindow(display, event.client.window)
            x11.XSetInputFocus(display, event.client.window, REVERT_TO_PARENT, CURRENT_TIME)
            say(f"active {event.client.window}")
        x11.XFlush(display)
    log.close()
    return 0


if __name__ == "__main__":
    if len(sys.argv) != 2:
        print("usage: mini_wm.py LOG", file=sys.stderr)
        sys.exit(2)
    sys.exit(main(sys.argv[1]))
