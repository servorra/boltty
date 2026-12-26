"""A stand-in in front of a running session server: it passes every request on and answers `history_saved` itself.

A host decides what its server sends, so a window must bear any answer. The stand-in takes the server's socket path (the
real socket gets another name beside it until close) and serves each new connection with one of its own to the server.
A bridge that is running already opens each lane as a new connection, so lanes opened from then on come here.
"""

from __future__ import annotations

import json
import socket
import threading
import time
from collections.abc import Callable
from pathlib import Path
from typing import Any

# What `history_saved` is answered with: the page's result for a `before`, or an error's code and message.
Pages = Callable[[Any], "dict[str, Any] | tuple[str, str]"]


class StandIn:
    """`pages` answers history_saved (None: the server does); `folders_take` holds each history_folders that long."""

    def __init__(self, path: Path) -> None:
        self.path, self.real = path, path.with_name("real.sock")
        self.pages: Pages | None = None
        self.folders_take = 0.0
        self.calls: list[tuple[float, str]] = []
        path.rename(self.real)
        self.listener = socket.socket(socket.AF_UNIX)
        self.listener.bind(str(path))
        path.chmod(0o600)
        self.listener.listen(16)
        threading.Thread(target=self._accept, daemon=True).start()

    def _accept(self) -> None:
        while True:
            try:
                client, _ = self.listener.accept()
            except OSError:
                return
            threading.Thread(target=self._serve, args=(client,), daemon=True).start()

    def _serve(self, client: socket.socket) -> None:
        server = socket.socket(socket.AF_UNIX)
        server.connect(str(self.real))
        threading.Thread(target=self._back, args=(server, client), daemon=True).start()
        try:
            for line in client.makefile("rb"):
                request = json.loads(line)
                op = request.get("op", "")
                if op.startswith("history_"):
                    self.calls.append((time.monotonic(), op))
                if op == "history_folders":
                    time.sleep(self.folders_take)
                if op != "history_saved" or self.pages is None:
                    server.sendall(line)
                    continue
                answer = self.pages(request.get("before"))
                reply = {"id": request["id"], "ok": isinstance(answer, dict)}
                if isinstance(answer, dict):
                    reply["result"] = answer
                else:
                    reply["error"] = {"code": answer[0], "message": answer[1]}
                client.sendall(json.dumps(reply).encode() + b"\n")
        except (OSError, ValueError):
            pass
        finally:
            server.close()

    @staticmethod
    def _back(server: socket.socket, client: socket.socket) -> None:
        try:
            while chunk := server.recv(65536):
                client.sendall(chunk)
        except OSError:
            pass
        client.close()

    def asked(self, *ops: str, after: float = 0.0) -> int:
        """How many requests of `ops` came later than `after` (time.monotonic)."""
        return sum(op in ops and when > after for when, op in list(self.calls))

    def close(self) -> None:
        self.listener.close()
        self.path.unlink(missing_ok=True)
        self.real.rename(self.path)
