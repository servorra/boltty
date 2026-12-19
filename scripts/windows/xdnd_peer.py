#!/usr/bin/env python3
"""A foreign X11 client for the X11 drag checks of gate_window_drag.py, speaking XDND through Xlib by ctypes.

Modes (each writes one JSON line per event it sees to --log, and runs until killed or done):

  plain   a top-level window without XdndAware at --geometry X,Y,W,H: a place where nothing can be dropped (WX2).
  sink    a top-level window with XdndAware 5 at --geometry: it accepts every XdndPosition (XdndStatus accept,
          action copy) and never sends XdndFinished after XdndDrop (WX4).
  source  a drag source that never was a Boltty window (WX3): it owns XdndSelection, offers --mime, and sends
          XdndEnter, XdndPosition at root --at X,Y and XdndDrop to the window --target, serving the selection with
          the bytes of --payload (one property, any size). It logs the target's XdndStatus and XdndFinished replies.

The display is $DISPLAY; the gate gives every peer its own private Xvfb's.
"""

from __future__ import annotations

import argparse
import ctypes
import json
import os
import sys
import time
from pathlib import Path

X = ctypes.CDLL("libX11.so.6")
X.XOpenDisplay.restype = ctypes.c_void_p
X.XOpenDisplay.argtypes = [ctypes.c_char_p]
X.XDefaultRootWindow.restype = ctypes.c_ulong
X.XDefaultRootWindow.argtypes = [ctypes.c_void_p]
X.XCreateSimpleWindow.restype = ctypes.c_ulong
X.XCreateSimpleWindow.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_int, ctypes.c_int, ctypes.c_uint,
                                  ctypes.c_uint, ctypes.c_uint, ctypes.c_ulong, ctypes.c_ulong]
X.XInternAtom.restype = ctypes.c_ulong
X.XInternAtom.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_int]
X.XGetAtomName.restype = ctypes.c_void_p
X.XGetAtomName.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
X.XFree.argtypes = [ctypes.c_void_p]
X.XChangeProperty.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_ulong, ctypes.c_ulong, ctypes.c_int,
                              ctypes.c_int, ctypes.c_void_p, ctypes.c_int]
X.XMapWindow.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
X.XSelectInput.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_long]
X.XSendEvent.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_int, ctypes.c_long, ctypes.c_void_p]
X.XFlush.argtypes = [ctypes.c_void_p]
X.XSync.argtypes = [ctypes.c_void_p, ctypes.c_int]
X.XPending.argtypes = [ctypes.c_void_p]
X.XNextEvent.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
X.XSetSelectionOwner.argtypes = [ctypes.c_void_p, ctypes.c_ulong, ctypes.c_ulong, ctypes.c_ulong]

CLIENT_MESSAGE, SELECTION_REQUEST, SELECTION_NOTIFY = 33, 30, 31
XA_ATOM = 4
PROP_MODE_REPLACE = 0
STRUCTURE_NOTIFY_MASK = 1 << 17


class ClientMessage(ctypes.Structure):
    _fields_ = [("type", ctypes.c_int), ("serial", ctypes.c_ulong), ("send_event", ctypes.c_int),
                ("display", ctypes.c_void_p), ("window", ctypes.c_ulong), ("message_type", ctypes.c_ulong),
                ("format", ctypes.c_int), ("data", ctypes.c_long * 5)]


class SelectionRequest(ctypes.Structure):
    _fields_ = [("type", ctypes.c_int), ("serial", ctypes.c_ulong), ("send_event", ctypes.c_int),
                ("display", ctypes.c_void_p), ("owner", ctypes.c_ulong), ("requestor", ctypes.c_ulong),
                ("selection", ctypes.c_ulong), ("target", ctypes.c_ulong), ("property", ctypes.c_ulong),
                ("time", ctypes.c_ulong)]


class SelectionNotify(ctypes.Structure):
    _fields_ = [("type", ctypes.c_int), ("serial", ctypes.c_ulong), ("send_event", ctypes.c_int),
                ("display", ctypes.c_void_p), ("requestor", ctypes.c_ulong), ("selection", ctypes.c_ulong),
                ("target", ctypes.c_ulong), ("property", ctypes.c_ulong), ("time", ctypes.c_ulong)]


class Peer:
    def __init__(self, log: Path) -> None:
        self.display = X.XOpenDisplay(None)
        if not self.display:
            sys.exit("xdnd_peer: cannot open $DISPLAY")
        self.root = X.XDefaultRootWindow(self.display)
        self.log_path = log
        self.event = (ctypes.c_long * 24)()

    def atom(self, name: str) -> int:
        return X.XInternAtom(self.display, name.encode(), 0)

    def atom_name(self, atom: int) -> str:
        pointer = X.XGetAtomName(self.display, atom)
        if not pointer:
            return ""
        name = ctypes.string_at(pointer).decode(errors="replace")
        X.XFree(pointer)
        return name

    def log(self, **fields: object) -> None:
        with self.log_path.open("a", encoding="utf-8") as out:
            out.write(json.dumps({"t": round(time.monotonic(), 3), **fields}) + "\n")

    def window(self, x: int, y: int, w: int, h: int) -> int:
        window = X.XCreateSimpleWindow(self.display, self.root, x, y, w, h, 0, 0, 0x404040)
        X.XSelectInput(self.display, window, STRUCTURE_NOTIFY_MASK)
        X.XMapWindow(self.display, window)
        X.XSync(self.display, 0)
        return window

    def send(self, to: int, kind: str, data: list[int]) -> None:
        event = (ctypes.c_long * 24)()
        message = ClientMessage.from_buffer(event)
        message.type, message.window, message.format = CLIENT_MESSAGE, to, 32
        message.message_type = self.atom(kind)
        for index, value in enumerate(data):
            message.data[index] = value
        X.XSendEvent(self.display, to, 0, 0, ctypes.byref(event))
        X.XFlush(self.display)

    @staticmethod
    def kind(event: ctypes.Array) -> int:
        """An event's type: the C int at its start (the long around it holds padding bytes too)."""
        return ctypes.c_int.from_buffer(event).value

    def next_event(self, timeout: float) -> ctypes.Array | None:
        """The next event within `timeout` seconds, or None."""
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            if X.XPending(self.display):
                X.XNextEvent(self.display, ctypes.byref(self.event))
                return self.event
            time.sleep(0.005)
        return None


def run_target(peer: Peer, geometry: list[int], aware: bool) -> None:
    window = peer.window(*geometry)
    if aware:
        version = (ctypes.c_ulong * 1)(5)
        X.XChangeProperty(peer.display, window, peer.atom("XdndAware"), XA_ATOM, 32, PROP_MODE_REPLACE,
                          version, 1)
        X.XSync(peer.display, 0)
    peer.log(event="ready", window=window, aware=aware)
    names = {peer.atom(n): n for n in ("XdndEnter", "XdndPosition", "XdndLeave", "XdndDrop")}
    while True:
        event = peer.next_event(3600)
        if event is None or peer.kind(event) != CLIENT_MESSAGE:
            continue
        message = ClientMessage.from_buffer(event)
        kind = names.get(message.message_type)
        if kind is None:
            continue
        source = message.data[0]
        peer.log(event=kind, source=source)
        if kind == "XdndPosition" and aware:
            # Accept every position, copy; the drop then gets no XdndFinished at all.
            peer.send(source, "XdndStatus", [window, 1, 0, 0, peer.atom("XdndActionCopy")])


def run_source(peer: Peer, target: int, at: tuple[int, int], payload: bytes, mime: str) -> None:
    window = peer.window(0, 0, 1, 1)
    selection, mime_atom = peer.atom("XdndSelection"), peer.atom(mime)
    X.XSetSelectionOwner(peer.display, selection, window, 0)
    X.XSync(peer.display, 0)
    names = {peer.atom("XdndStatus"): "XdndStatus", peer.atom("XdndFinished"): "XdndFinished"}

    def pump(seconds: float, until: str | None = None) -> bool:
        """Serves the selection and logs replies for `seconds`; True once `until` arrived."""
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            event = peer.next_event(max(0.0, deadline - time.monotonic()))
            if event is None:
                break
            if peer.kind(event) == SELECTION_REQUEST:
                request = SelectionRequest.from_buffer(event)
                served = request.target == mime_atom
                if served:
                    data = ctypes.create_string_buffer(payload, len(payload))
                    X.XChangeProperty(peer.display, request.requestor, request.property, mime_atom, 8,
                                      PROP_MODE_REPLACE, data, len(payload))
                peer.log(event="SelectionRequest", target=peer.atom_name(request.target), served=served,
                         bytes=len(payload) if served else 0)
                reply = (ctypes.c_long * 24)()
                notify = SelectionNotify.from_buffer(reply)
                notify.type, notify.requestor, notify.selection = SELECTION_NOTIFY, request.requestor, selection
                notify.target, notify.property, notify.time = request.target, request.property if served else 0, 0
                X.XSendEvent(peer.display, request.requestor, 0, 0, ctypes.byref(reply))
                X.XFlush(peer.display)
            elif peer.kind(event) == CLIENT_MESSAGE:
                message = ClientMessage.from_buffer(event)
                kind = names.get(message.message_type)
                if kind:
                    peer.log(event=kind, accept=bool(message.data[1] & 1))
                    if kind == until:
                        return True
        return False

    peer.send(target, "XdndEnter", [window, 5 << 24, mime_atom, 0, 0])
    for step in range(5):
        peer.send(target, "XdndPosition", [window, 0, (at[0] << 16) | (at[1] + step), 0,
                                           peer.atom("XdndActionCopy")])
        pump(0.4, "XdndStatus")
    peer.send(target, "XdndDrop", [window, 0, 0, 0, 0])
    finished = pump(3.0, "XdndFinished")
    peer.log(event="done", finished=finished)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("mode", choices=("plain", "sink", "source"))
    parser.add_argument("--log", type=Path, required=True)
    parser.add_argument("--geometry", default="0,0,400,200")
    parser.add_argument("--target", type=lambda v: int(v, 0))
    parser.add_argument("--at", default="0,0")
    parser.add_argument("--payload", type=Path)
    parser.add_argument("--mime", default="application/x-boltty-tab-drag")
    args = parser.parse_args()
    if not os.environ.get("DISPLAY"):
        sys.exit("xdnd_peer: no DISPLAY")
    peer = Peer(args.log)
    if args.mode in ("plain", "sink"):
        run_target(peer, [int(v) for v in args.geometry.split(",")], aware=args.mode == "sink")
    else:
        x, y = (int(v) for v in args.at.split(","))
        run_source(peer, args.target, (x, y), args.payload.read_bytes(), args.mime)


if __name__ == "__main__":
    main()
