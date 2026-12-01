"""A pointer for gates that drive a window on a headless Wayland compositor.

A headless sway has no pointer device, so its seat offers windows no wl_pointer and sway's own `seat cursor` commands
reach nobody. This module gives the seat a pointer through the wlr virtual pointer protocol
(zwlr_virtual_pointer_v1): absolute moves over the whole output layout and left clicks, each sent and confirmed with
a round trip before it returns.

Test requirements: python-pywayland (the Wayland client and its protocol scanner) and wlr-protocols (the protocol's
XML, found through pkg-config). The protocol's Python module is generated once per process into a scratch folder.
"""

import atexit
import importlib
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from pywayland.client import Display

PROTOCOL = "wlr-virtual-pointer-unstable-v1"
BTN_LEFT = 0x110
PRESSED, RELEASED = 1, 0
_module = None


def _data_dir(package):
    """The XML folder pkg-config names for `package` (wayland-scanner for the core protocol)."""
    return Path(
        subprocess.run(
            ["pkg-config", "--variable=pkgdatadir", package],
            check=True,
            capture_output=True,
            text=True,
        ).stdout.strip()
    )


def _protocol():
    """The generated Python module of the virtual pointer protocol, made on first use."""
    global _module
    if _module is None:
        folder = Path(tempfile.mkdtemp(prefix="boltty-wayland-protocols-"))
        atexit.register(shutil.rmtree, folder, ignore_errors=True)
        package = folder / "gate_wayland_protocols"
        package.mkdir()
        subprocess.run(
            [
                sys.executable,
                "-m",
                "pywayland.scanner",
                "-i",
                str(_data_dir("wayland-scanner") / "wayland.xml"),
                str(_data_dir("wlr-protocols") / "unstable" / f"{PROTOCOL}.xml"),
                "-o",
                str(package),
            ],
            check=True,
            capture_output=True,
        )
        (package / "__init__.py").write_text("")
        sys.path.insert(0, str(folder))
        _module = importlib.import_module(
            f"gate_wayland_protocols.{PROTOCOL.replace('-', '_')}"
        )
    return _module


def _now():
    return int(time.monotonic() * 1000) & 0xFFFFFFFF


class VirtualPointer:
    """One virtual pointer on the compositor whose socket is `socket_path`, over a layout of `width` x `height`."""

    def __init__(self, socket_path, width, height):
        protocol = _protocol()
        self.width, self.height = int(width), int(height)
        self.display = Display(str(socket_path))
        self.display.connect()
        globals_ = {}
        registry = self.display.get_registry()

        def announced(_registry, name, interface, version):
            globals_[interface] = (name, version)

        registry.dispatcher["global"] = announced
        self.display.roundtrip()
        if "zwlr_virtual_pointer_manager_v1" not in globals_:
            self.display.disconnect()
            raise RuntimeError(
                "the compositor offers no zwlr_virtual_pointer_manager_v1"
            )
        name, version = globals_["zwlr_virtual_pointer_manager_v1"]
        self.manager = registry.bind(
            name, protocol.ZwlrVirtualPointerManagerV1, min(version, 2)
        )
        self.pointer = self.manager.create_virtual_pointer(None)
        self.display.roundtrip()

    def move(self, x, y):
        """Puts the pointer at (x, y) of the layout."""
        self.pointer.motion_absolute(_now(), int(x), int(y), self.width, self.height)
        self.pointer.frame()
        self.display.roundtrip()

    def click(self, button=BTN_LEFT):
        """Presses and releases `button` where the pointer is."""
        for state in (PRESSED, RELEASED):
            self.pointer.button(_now(), button, state)
            self.pointer.frame()
            self.display.roundtrip()
            time.sleep(0.05)

    def close(self):
        try:
            self.pointer.destroy()
            self.display.roundtrip()
        finally:
            self.display.disconnect()
