"""A private session bus with a real gnome-keyring in any state a session server may meet at its start.

`Keyring(folder, state)` makes the bus, the keyring and what is stored in it, all below `folder`; `address` is the bus
for the server under test. The user's own bus and keyring are never reached: the bus starts no services, and the keyring
has its own HOME and data folder. States:

  none      no bus: the address names a socket that does not exist
  mute-bus  a bus that accepts a connection and never says a word
  bare      a bus without a secret service
  empty     an unlocked keyring with nothing in it
  open      an unlocked keyring
  mute      an unlocked keyring whose daemon is stopped (SIGSTOP): it has its name on the bus and never answers, until
            `wake()`
  locked    a locked keyring whose password prompt stays open for `prompt_seconds`, then is answered as `answer` says:
            "password" or "cancel"

The prompt is libgcr's own mock prompter, which gnome-keyring takes through GNOME_KEYRING_TEST_PROMPTER. dbus-monitor
notes every call to the secret service and every prompt.
"""

from __future__ import annotations

import shutil
import signal
import socket
import subprocess
import sys
import time
from pathlib import Path

SERVICE = "org.freedesktop.secrets"
PASSWORD = "gate-password"
CONFIG = """<busconfig><type>session</type><listen>{address}</listen><auth>EXTERNAL</auth>
<policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy>
</busconfig>"""
PROMPTER = """
import ctypes, sys, time
gcr = ctypes.CDLL("libgcr-base-3.so.1")
gcr.gcr_mock_prompter_start.restype = ctypes.c_char_p
name = gcr.gcr_mock_prompter_start()
gcr.gcr_mock_prompter_set_delay_msec(ctypes.c_uint(int(sys.argv[1])))
for _ in range(20):
    if sys.argv[2] == "password":
        gcr.gcr_mock_prompter_expect_password_ok(sys.argv[3].encode(), None)
    else:
        gcr.gcr_mock_prompter_expect_password_cancel()
print(name.decode(), flush=True)
time.sleep(3600)
"""


def _until(test, what: str, seconds: float = 10) -> None:
    end = time.monotonic() + seconds
    while not test():
        if time.monotonic() > end:
            raise RuntimeError(f"setup: {what} within {seconds:g} s")
        time.sleep(0.02)


class Keyring:
    def __init__(
        self,
        folder: Path,
        state: str,
        items: dict[str, str] | None = None,
        prompt_seconds: float = 3600,
        answer: str = "cancel",
    ) -> None:
        """`items` are secrets by the user name they are stored under."""
        self.folder, self.state = folder, state
        self.children: list[subprocess.Popen] = []
        self.daemon: subprocess.Popen | None = None
        self.listener: socket.socket | None = None
        self.calls_file = folder / "calls"
        for name in ("home", "run", "data"):
            (folder / name).mkdir(parents=True)
            (folder / name).chmod(0o700)
        self.address = f"unix:path={folder / 'bus'}"
        self.env = {
            "PATH": "/usr/bin:/bin",
            "HOME": str(folder / "home"),
            "XDG_RUNTIME_DIR": str(folder / "run"),
            "XDG_DATA_HOME": str(folder / "data"),
            "DBUS_SESSION_BUS_ADDRESS": self.address,
        }
        try:
            self._set_up(items or {}, prompt_seconds, answer)
        except BaseException:
            self.close()
            raise

    def _set_up(self, items: dict[str, str], prompt_seconds: float, answer: str) -> None:
        if self.state == "none":
            return
        if self.state == "mute-bus":
            self.listener = socket.socket(socket.AF_UNIX)
            self.listener.bind(str(self.folder / "bus"))
            self.listener.listen(16)
            return
        config = self.folder / "bus.conf"
        config.write_text(CONFIG.format(address=self.address), encoding="utf-8")
        self._child(["dbus-daemon", f"--config-file={config}", "--nofork"])
        _until(lambda: (self.folder / "bus").exists(), "the private bus starts")
        if self.state == "bare":
            return
        self._keyring("--unlock")
        for user, secret in items.items():
            self.store(user, secret)
        if self.state == "locked":
            assert self.daemon
            self.daemon.terminate()
            self.daemon.wait(5)
            words = [sys.executable, "-c", PROMPTER, str(int(prompt_seconds * 1000)), answer, PASSWORD]
            prompter = self._child(words, stdout=subprocess.PIPE, text=True)
            assert prompter.stdout
            self.env["GNOME_KEYRING_TEST_PROMPTER"] = prompter.stdout.readline().strip()
            self._keyring()
        with self.calls_file.open("wb") as out:
            rules = [
                "type='method_call',path_namespace='/org/freedesktop/secrets'",
                "type='method_call',member='BeginPrompting'",
            ]
            self._child(["dbus-monitor", "--profile", *rules], stdout=out)
        _until(lambda: self.calls_file.stat().st_size, "dbus-monitor listens")
        if self.state == "mute":
            assert self.daemon
            self.daemon.send_signal(signal.SIGSTOP)

    def _child(self, words: list[str], **options) -> subprocess.Popen:
        given = {"stdin": subprocess.DEVNULL, "stdout": subprocess.DEVNULL, "stderr": subprocess.DEVNULL, **options}
        child = subprocess.Popen(words, env=self.env, **given)
        self.children.append(child)
        return child

    def _keyring(self, *unlock: str) -> None:
        words = ["gnome-keyring-daemon", "--foreground", "--components=secrets", *unlock]
        self.daemon = self._child(words, stdin=subprocess.PIPE)
        assert self.daemon.stdin
        if unlock:
            self.daemon.stdin.write(PASSWORD.encode())
        self.daemon.stdin.close()
        _until(self._answers, "gnome-keyring takes its name")

    def _answers(self) -> bool:
        words = ["dbus-send", "--session", "--print-reply", "--dest=org.freedesktop.DBus", "/org/freedesktop/DBus"]
        words += ["org.freedesktop.DBus.NameHasOwner", f"string:{SERVICE}"]
        done = subprocess.run(words, env=self.env, capture_output=True, text=True, timeout=10, check=False)
        return "boolean true" in done.stdout

    def store(self, user: str, secret: str) -> None:
        self.store_key(user, "gate", secret)

    def store_key(self, owner: str, address: str, secret: str) -> None:
        """A key of the models at `address`, stored the way the window stores it."""
        words = ["secret-tool", "store", "--label=gate", "url", f"boltty-ai:{owner}@{address}", "username", owner]
        done = subprocess.run(
            words, env=self.env, input=secret, capture_output=True, text=True, timeout=10, check=False
        )
        if done.returncode:
            raise RuntimeError(f"setup: secret-tool store: {done.stderr.strip()}")

    def wake(self) -> None:
        """The stopped daemon goes on, and answers what it was asked meanwhile."""
        assert self.daemon
        self.daemon.send_signal(signal.SIGCONT)

    def sleep(self) -> None:
        assert self.daemon
        self.daemon.send_signal(signal.SIGSTOP)

    def _noted(self) -> list[list[str]]:
        text = self.calls_file.read_text(errors="replace") if self.calls_file.exists() else ""
        return [line.split("\t") for line in text.splitlines() if line.startswith("mc")]

    def calls(self) -> list[str]:
        """The members called on the secret service."""
        return [line[7] for line in self._noted() if len(line) > 7 and line[7] != "BeginPrompting"]

    def prompts(self) -> int:
        """How often a program asked for a password prompt. The dialogs would not do: the keyring keeps a second request
        waiting behind an open one and shows it afterwards."""
        return self.calls().count("Prompt")

    def close(self) -> None:
        if self.listener:
            self.listener.close()
        for child in reversed(self.children):
            if child.poll() is None:
                child.send_signal(signal.SIGCONT)
                child.kill()
            child.wait(5)
        shutil.rmtree(self.folder, ignore_errors=True)
