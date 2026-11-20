"""Which Boltty the gate harnesses drive, and the environment every one of them must use.

BOLTTY_BIN names another window binary (boltty-gpui) to drive instead of today's boltty from the build folder. That
binary is also its own session server (`--server --socket PATH`), as today's boltty is. Features it does not have
yet (tabs, chrome, the startup robot, cursor blinking) are skipped by the gates, which say so in their output.

isolated_env() is the environment for any window or server a gate starts: no variable that reaches the user's
desktop session (a Wayland display, the D-Bus session bus) and nothing that looks like a credential.
"""

import os
from pathlib import Path

DESKTOP = ('WAYLAND_DISPLAY', 'DBUS_SESSION_BUS_ADDRESS', 'XDG_SESSION_TYPE')
CREDENTIAL_WORDS = ('KEY', 'TOKEN', 'SECRET', 'PASSWORD', 'PASSWD')


def override():
    """The window binary from BOLTTY_BIN, or None for today's boltty."""
    value = os.environ.get('BOLTTY_BIN')
    if not value:
        return None
    path = Path(value)
    if not (path.is_file() and os.access(path, os.X_OK)):
        raise RuntimeError(f'BOLTTY_BIN={value} is not an executable file')
    return path


def window_binary(bins):
    return override() or Path(bins) / 'boltty'


def server_argv(bins, socket):
    return [str(window_binary(bins)), '--server', '--socket', str(socket)]


def agent_gate(bins):
    """The owner test client: BOLTTY_AGENT_GATE when set, else the one in the build folder."""
    return Path(os.environ.get('BOLTTY_AGENT_GATE') or Path(bins) / 'boltty-agent-gate')


def isolated_env(base=None):
    env = dict(os.environ if base is None else base)
    for key in list(env):
        if key in DESKTOP or any(word in key.upper() for word in CREDENTIAL_WORDS):
            env.pop(key)
    return env


def single_pane():
    """True when the window under test has one pane and no chrome (boltty-gpui in its first milestone)."""
    return override() is not None
