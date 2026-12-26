"""An input method and a keyboard for gates that drive a window on a headless Wayland compositor.

An input method (for Chinese, or an emoji picker) hands a window whole text, with no key press. This one speaks
input-method-unstable-v2 to the compositor, which passes the text to whichever window asks for text just then.

The keyboard speaks virtual-keyboard-unstable-v1 and stays plugged in until it is closed. wtype unplugs its own after
every call, and a seat without a keyboard gives no window the focus, so nobody would ask for text.

Test requirements: python-pywayland and xkbcli (libxkbcommon). The protocols' Python modules are generated once per
process into a scratch folder, from the requests and events below; the system's packages have no files for them.
"""

import atexit
import functools
import importlib
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from pywayland.client import Display
from virtual_pointer import _data_dir

INPUT_METHOD = """<?xml version="1.0" encoding="UTF-8"?>
<protocol name="input_method_unstable_v2">
  <interface name="zwp_input_method_v2" version="1">
    <event name="activate"/>
    <event name="deactivate"/>
    <event name="surrounding_text"><arg name="text" type="string"/><arg name="cursor" type="uint"/><arg name="anchor" type="uint"/></event>
    <event name="text_change_cause"><arg name="cause" type="uint"/></event>
    <event name="content_type"><arg name="hint" type="uint"/><arg name="purpose" type="uint"/></event>
    <event name="done"/>
    <request name="commit_string"><arg name="text" type="string"/></request>
    <request name="set_preedit_string"><arg name="text" type="string"/><arg name="cursor_begin" type="int"/><arg name="cursor_end" type="int"/></request>
    <request name="delete_surrounding_text"><arg name="before_length" type="uint"/><arg name="after_length" type="uint"/></request>
    <request name="commit"><arg name="serial" type="uint"/></request>
    <event name="unavailable"/>
    <request name="destroy" type="destructor"/>
  </interface>
  <interface name="zwp_input_method_manager_v2" version="1">
    <request name="get_input_method"><arg name="seat" type="object" interface="wl_seat"/><arg name="input_method" type="new_id" interface="zwp_input_method_v2"/></request>
    <request name="destroy" type="destructor"/>
  </interface>
</protocol>
"""

KEYBOARD = """<?xml version="1.0" encoding="UTF-8"?>
<protocol name="virtual_keyboard_unstable_v1">
  <interface name="zwp_virtual_keyboard_v1" version="1">
    <request name="keymap">
      <arg name="format" type="uint"/>
      <arg name="fd" type="fd"/>
      <arg name="size" type="uint"/>
    </request>
    <request name="key">
      <arg name="time" type="uint"/>
      <arg name="key" type="uint"/>
      <arg name="state" type="uint"/>
    </request>
    <request name="modifiers">
      <arg name="mods_depressed" type="uint"/>
      <arg name="mods_latched" type="uint"/>
      <arg name="mods_locked" type="uint"/>
      <arg name="group" type="uint"/>
    </request>
    <request name="destroy" type="destructor" since="1"/>
  </interface>
  <interface name="zwp_virtual_keyboard_manager_v1" version="1">
    <request name="create_virtual_keyboard">
      <arg name="seat" type="object" interface="wl_seat"/>
      <arg name="id" type="new_id" interface="zwp_virtual_keyboard_v1"/>
    </request>
  </interface>
</protocol>
"""
# The key codes of a US keyboard, by what they type or are called.
KEYS = {
    char: code
    for row, first in (("1234567890", 2), ("qwertyuiop", 16), ("asdfghjkl", 30), ("zxcvbnm", 44))
    for code, char in enumerate(row, first)
}
KEYS |= {" ": 57, "-": 12, "/": 53, ".": 52, ",": 51, "ctrl": 29, "shift": 42, "Tab": 15, "Escape": 1, "Return": 28}
KEYS |= {"BackSpace": 14}
MASKS = {"shift": 1, "ctrl": 4}


@functools.cache
def _protocols():
    folder = Path(tempfile.mkdtemp(prefix="boltty-input-method-"))
    atexit.register(shutil.rmtree, folder, ignore_errors=True)
    package = folder / "gate_input_method_protocols"
    package.mkdir()
    files = {"input-method-unstable-v2.xml": INPUT_METHOD, "virtual-keyboard-unstable-v1.xml": KEYBOARD}
    for name, text in files.items():
        (folder / name).write_text(text, encoding="utf-8")
    core = _data_dir("wayland-scanner") / "wayland.xml"
    words = [sys.executable, "-m", "pywayland.scanner", "-i", str(core), *(str(folder / name) for name in files)]
    subprocess.run([*words, "-o", str(package)], check=True, capture_output=True)
    (package / "__init__.py").write_text("")
    sys.path.insert(0, str(folder))
    modules = ("wayland", "input_method_unstable_v2", "virtual_keyboard_unstable_v1")
    return [importlib.import_module(f"gate_input_method_protocols.{module}") for module in modules]


def _connected(socket_path):
    """A connection to the compositor, its registry and the names of what it offers."""
    display = Display(str(socket_path))
    display.connect()
    names = {}
    registry = display.get_registry()
    registry.dispatcher["global"] = lambda _registry, name, interface, _version: names.setdefault(interface, name)
    display.roundtrip()
    return display, registry, names


class Keyboard:
    """A US keyboard of the seat, plugged in from its making to `close`."""

    def __init__(self, socket_path):
        wayland, _, protocol = _protocols()
        self.display, registry, names = _connected(socket_path)
        seat = registry.bind(names["wl_seat"], wayland.WlSeat, 1)
        manager = registry.bind(names["zwp_virtual_keyboard_manager_v1"], protocol.ZwpVirtualKeyboardManagerV1, 1)
        self.device = manager.create_virtual_keyboard(seat)
        self.kept = (registry, seat, manager)
        words = ["xkbcli", "compile-keymap", "--layout", "us"]
        keymap = subprocess.run(words, check=True, capture_output=True).stdout + b"\0"
        shared = os.memfd_create("gate-keymap")
        os.write(shared, keymap)
        self.device.keymap(1, shared, len(keymap))
        self.display.roundtrip()
        os.close(shared)

    def press(self, key, *held):
        """Presses and releases `key` while the modifiers `held` are down."""
        for name in held:
            self._key(name, 1)
        self.device.modifiers(sum(MASKS[name] for name in held), 0, 0, 0)
        self._key(key, 1)
        self._key(key, 0)
        for name in held:
            self._key(name, 0)
        self.device.modifiers(0, 0, 0, 0)
        self.display.roundtrip()

    def _key(self, key, state):
        self.device.key(int(time.monotonic() * 1000) & 0xFFFFFFFF, KEYS[key], state)
        self.display.roundtrip()
        time.sleep(0.01)

    def type(self, text):
        for char in text:
            self.press(char)

    def close(self):
        self.device.destroy()
        self.display.roundtrip()
        self.display.disconnect()


class InputMethod:
    """The one input method of the compositor whose socket is `socket_path`."""

    def __init__(self, socket_path):
        wayland, protocol, _ = _protocols()
        self.display, registry, names = _connected(socket_path)
        seat = registry.bind(names["wl_seat"], wayland.WlSeat, 1)
        manager = registry.bind(names["zwp_input_method_manager_v2"], protocol.ZwpInputMethodManagerV2, 1)
        self.method = manager.get_input_method(seat)
        self.kept = (registry, seat, manager)
        self.active, self.dones = False, 0
        self.method.dispatcher["activate"] = lambda _method: setattr(self, "active", True)
        self.method.dispatcher["deactivate"] = lambda _method: setattr(self, "active", False)
        self.method.dispatcher["done"] = lambda _method: setattr(self, "dones", self.dones + 1)
        for event in ("surrounding_text", "text_change_cause", "content_type", "unavailable"):
            self.method.dispatcher[event] = lambda *_: None
        self.listen()

    def listen(self):
        for _ in range(3):
            self.display.roundtrip()
            time.sleep(0.05)

    def compose(self, text):
        """Shows `text` as still being composed."""
        self.listen()
        self.method.set_preedit_string(text, len(text.encode()), len(text.encode()))
        self.method.commit(self.dones)
        self.listen()

    def hand_over(self, text):
        """Gives the window `text` whole; whether a window asked for text at all just then."""
        self.listen()
        self.method.commit_string(text)
        self.method.commit(self.dones)
        self.listen()
        return self.active

    def close(self):
        self.display.disconnect()
