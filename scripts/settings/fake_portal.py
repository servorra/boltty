#!/usr/bin/env python3
"""A stand-in xdg-desktop-portal Settings interface for gates, on a private session bus.

Owns org.freedesktop.portal.Desktop on the bus named by DBUS_SESSION_BUS_ADDRESS and serves
org.freedesktop.portal.Settings (version 2) at /org/freedesktop/portal/desktop with one setting,
org.freedesktop.appearance color-scheme (uint32: 0 no preference, 1 dark, 2 light).

Usage: fake_portal.py SCHEME_FILE LOG_FILE READY_FILE

The scheme is read from SCHEME_FILE at start. On SIGUSR1 it is read again and, when it changed, SettingChanged is
emitted for it. Every method call is appended to LOG_FILE as "METHOD namespace key". READY_FILE is created once the
name is owned. The process ends on SIGTERM.
"""

from __future__ import annotations

import signal
import sys
from pathlib import Path

from gi.repository import Gio, GLib

NAMESPACE, KEY = "org.freedesktop.appearance", "color-scheme"
PATH = "/org/freedesktop/portal/desktop"
INTERFACE = "org.freedesktop.portal.Settings"
XML = f"""
<node>
  <interface name="{INTERFACE}">
    <method name="Read">
      <arg type="s" name="namespace" direction="in"/>
      <arg type="s" name="key" direction="in"/>
      <arg type="v" name="value" direction="out"/>
    </method>
    <method name="ReadOne">
      <arg type="s" name="namespace" direction="in"/>
      <arg type="s" name="key" direction="in"/>
      <arg type="v" name="value" direction="out"/>
    </method>
    <method name="ReadAll">
      <arg type="as" name="namespaces" direction="in"/>
      <arg type="a{{sa{{sv}}}}" name="value" direction="out"/>
    </method>
    <signal name="SettingChanged">
      <arg type="s" name="namespace"/>
      <arg type="s" name="key"/>
      <arg type="v" name="value"/>
    </signal>
    <property name="version" type="u" access="read"/>
  </interface>
</node>
"""


def main() -> int:
    scheme_file, log_file, ready_file = (Path(arg) for arg in sys.argv[1:4])
    state = {"scheme": int(scheme_file.read_text().strip()), "connection": None}

    def log(line: str) -> None:
        with log_file.open("a", encoding="utf-8") as stream:
            stream.write(line + "\n")

    def call(connection, sender, path, interface, method, parameters, invocation):
        args = parameters.unpack()
        log(f"{method} {' '.join(str(a) for a in args)}")
        value = GLib.Variant("u", state["scheme"])
        if method in ("Read", "ReadOne"):
            namespace, key = args
            if (namespace, key) != (NAMESPACE, KEY):
                invocation.return_dbus_error("org.freedesktop.portal.Error.NotFound", "Requested setting not found")
                return
            # Read (version 1) wraps the value in one more variant; ReadOne does not.
            inner = GLib.Variant("v", value) if method == "Read" else value
            invocation.return_value(GLib.Variant("(v)", (inner,)))
        else:
            (namespaces,) = args
            wanted = not namespaces or any(NAMESPACE.startswith(n.rstrip("*")) for n in namespaces)
            result = {NAMESPACE: {KEY: value}} if wanted else {}
            invocation.return_value(GLib.Variant("(a{sa{sv}})", (result,)))

    def get_property(connection, sender, path, interface, name):
        return GLib.Variant("u", 2) if name == "version" else None

    def acquired(connection, name):
        info = Gio.DBusNodeInfo.new_for_xml(XML).interfaces[0]
        connection.register_object(PATH, info, call, get_property, None)
        state["connection"] = connection

    def owned(connection, name):
        ready_file.write_text("ready\n")

    def reread() -> bool:
        scheme = int(scheme_file.read_text().strip())
        if scheme != state["scheme"] and state["connection"] is not None:
            state["scheme"] = scheme
            state["connection"].emit_signal(
                None, PATH, INTERFACE, "SettingChanged",
                GLib.Variant("(ssv)", (NAMESPACE, KEY, GLib.Variant("u", scheme))),
            )
            log(f"SettingChanged {NAMESPACE} {KEY} {scheme}")
        return GLib.SOURCE_CONTINUE

    loop = GLib.MainLoop()
    GLib.unix_signal_add(GLib.PRIORITY_DEFAULT, signal.SIGUSR1, reread)
    GLib.unix_signal_add(GLib.PRIORITY_DEFAULT, signal.SIGTERM, lambda: loop.quit() or GLib.SOURCE_REMOVE)
    Gio.bus_own_name(
        Gio.BusType.SESSION, "org.freedesktop.portal.Desktop", Gio.BusNameOwnerFlags.NONE, acquired, owned, None
    )
    loop.run()
    return 0


if __name__ == "__main__":
    sys.exit(main())
