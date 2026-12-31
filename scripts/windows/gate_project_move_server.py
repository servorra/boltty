#!/usr/bin/env python3
"""Gate for the session server's part of moving a project to another window: tabs_move, tabs_drag_token and parcels.

Usage: gate_project_move_server.py [--app PATH] [--server PATH] [--cli PATH] [--fault NAME] [--only PS1,...] [--keep]

Every check runs against a private server of its own (windows_kit.WindowServer). A and B are windows, a1 a2 .. and b1
b2 .. their tabs. "Unchanged" means that every window's id, state and tab list is as before the request.

Checks (expected values fixed before the implementation):

  PS0  capability    hello's capabilities hold "tabs_move"; tab_move and tab_drag_token answer as before.
  PS1  order         A [a1 a2 a3 a4], B [b1 b2]; three tabs of A to B in an order that is not the ids': B holds b1 b2
                     and then those three in the order given, A the fourth; the answer is {window: B, from: A}; the
                     shells live.
  PS2  splits        A split tab named by both its panes, or only by the one without the focus, moves once, with its
                     layout, ratio, focus and name.
  PS3  before        before b2 puts the tabs directly before it, also when b2 is named by the second pane of its
                     split; before a moved tab or a pane of A: invalid_request, unchanged.
  PS4  one-step      40 tabs go to and fro 20 times while three clients read windows_list without a pause: every
                     answer has all 40 in one window.
  PS5  new           To "new": an open window with the tabs, the order over all windows as before; a client can claim
                     it; unclaimed it is open at 6 s and closed by 13 s, its shells alive. A tab that was in no window
                     gives from null.
  PS6  retry         A tab of A and b1 to B [b1 b2]: B is b2 and then those two; the same request again changes nothing.
  PS7  source        A's shown tab moves: A shows a tab it still has. All of A's tabs move: A is gone from the list.
  PS8  refusals      A gone tab among good ones, an unknown window, an unknown parcel: not_found. A closed window: the
                     error tab_move gives. An unfinished parcel: refused. No tabs, 1025 ids, wrong types, an unknown
                     field, bad window ids: invalid_request. All unchanged.
  PS9  token         tabs_drag_token gives 32 hex digits, the instance and 30 s. A token moves exactly its tabs, once:
                     with fewer, more or other tabs, spent, or run out (a life of 800 ms, used at 2 s):
                     permission_denied, unchanged.
  PS10 access        A pane's program that has the owner's token, and a connection without it, in v3 and v4: all six
                     operations are refused though id, token and window are live ones; the text is in no answer.
  PS11 text          Characters of 1 to 4 bytes, quotes, newlines and control characters come back byte for byte, a
                     4 byte character lying over the first 512 KiB cut; so do 512 KiB of U+0001. Every answer line is
                     under 1 MiB, every piece at most 512 KiB, next the byte reached and null at the end.
  PS12 states        open, ready, bound, taken; an unknown id is gone. A finished parcel takes no more. After
                     parcel_done, parcel_get by id, by token and by window gives not_found.
  PS13 by-window     Two parcels bound to B: the first bound is given until it is done, then the second, then
                     not_found. Two reads by token leave the token good for the move.
  PS14 limits        A put of 512 KiB and a byte is refused. 64 MiB are taken; one byte more: resource_limit, and the
                     parcel is gone. With eight open parcels the ninth: resource_limit.
  PS15 runs-out      With a life of 1 s (BOLTTY_GATE_PARCEL_MS): a parcel read every 0.4 s is there after 3 s; an open,
                     a ready and a bound one left alone for 2 s are gone, and give not_found.
  PS16 update        The server updates itself between token and move: the same pid, windows unchanged, the parcel
                     gone, the token permission_denied; a new parcel and token work.
  PS17 private       A text put, read, bound, kept over an update and done is in no file under the server's folders
                     and in no event the owner or an agent receives.
  PS18 races         Ten rounds of two clients moving the same three tabs to B and to C at once, and ten of a move to
                     a window that closes: the three are together in one window each time, their shells alive.

Planted faults (BOLTTY_CONTROL_FAULT, a control-faults build), each failing exactly the checks named:
  tabs-move-order-lost PS1       tabs-move-before-ignored PS3   tabs-move-one-by-one PS4   tabs-move-keeps-empty PS7
  tabs-move-skips-gone PS8       tabs-token-any-tabs PS9        parcel-from-pane PS10      parcel-cut-loses PS11
  parcel-kept PS12 PS13          parcel-newest-first PS13       parcel-no-limit PS14       parcel-never-runs-out PS15
  parcel-in-log PS17

Prints "<gate>: PASS" (exit 0) or "<gate>: FAIL ..." (exit 1) last; a fault run always the second, saying whether the
fault was caught by exactly its checks.
"""

from __future__ import annotations

import base64
import hashlib
import json
import random
import re
import shutil
import sys
import threading
import time
from collections.abc import Callable, Iterator
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

from windows_kit import Fail, RawConn, Suite, WindowServer, error_of, make_parser, need, proc_alive, until, wait

NAMES = {
    "PS0": "capability",
    "PS1": "order",
    "PS2": "splits",
    "PS3": "before",
    "PS4": "one-step",
    "PS5": "new",
    "PS6": "retry",
    "PS7": "source",
    "PS8": "refusals",
    "PS9": "token",
    "PS10": "access",
    "PS11": "text",
    "PS12": "states",
    "PS13": "by-window",
    "PS14": "limits",
    "PS15": "runs-out",
    "PS16": "update",
    "PS17": "private",
    "PS18": "races",
}
FAULTS: dict[str, tuple[str, ...]] = {
    "tabs-move-order-lost": ("PS1",),
    "tabs-move-before-ignored": ("PS3",),
    "tabs-move-one-by-one": ("PS4",),
    "tabs-move-keeps-empty": ("PS7",),
    "tabs-move-skips-gone": ("PS8",),
    "tabs-token-any-tabs": ("PS9",),
    "parcel-from-pane": ("PS10",),
    "parcel-cut-loses": ("PS11",),
    "parcel-kept": ("PS12", "PS13"),
    "parcel-newest-first": ("PS13",),
    "parcel-no-limit": ("PS14",),
    "parcel-never-runs-out": ("PS15",),
    "parcel-in-log": ("PS17",),
}
PIECE = 512 * 1024
LINE = 1024 * 1024
PARCEL = 64 * LINE
UNKNOWN = "0" * 32
QUIET = ["sleep", "600"]


class Wire(RawConn):
    """A connection that sends text as UTF-8, as the window does, and knows the length of the last answer line."""

    answered = 0

    def exchange(self, version: int, op: str, **arguments: Any) -> dict[str, Any]:
        self.seq += 1
        message = {"v": version, "id": str(self.seq), "op": op, **arguments}
        line = (json.dumps(message, ensure_ascii=False) + "\n").encode()
        self.stream.sendall(line)
        raw = self.reader.readline(8 * LINE)
        if not raw:
            raise Fail(f"{op} (a line of {len(line)} bytes): the server closed the connection")
        self.answered = len(raw)
        return json.loads(raw)

    def ask(self, op: str, **arguments: Any) -> dict[str, Any]:
        return self.call(3, op, **arguments)

    def refused(self, op: str, codes: tuple[str, ...], what: str, **arguments: Any) -> None:
        reply = self.exchange(3, op, **arguments)
        error = error_of(reply)
        need(error is not None and error[0] in codes, f"{what}: want {' or '.join(codes)}, got {str(reply)[:300]}")

    def put(self, text: str, last: bool = True, parcel: str | None = None) -> str:
        """Puts `text` in pieces that fit a request line, each cut at a character; the parcel's id."""
        at = 0
        while True:
            # A character is at most 4 bytes of UTF-8 and 6 of JSON escapes.
            piece = text[at : at + PIECE // 6]
            at += len(piece)
            ended = at >= len(text)
            arguments = {} if parcel is None else {"parcel": parcel}
            parcel = str(self.ask("parcel_put", data=piece, last=last and ended, **arguments)["id"])
            if ended:
                need(re.fullmatch(r"[0-9a-f]{32}", parcel), f"a parcel's id is 32 hex digits: {parcel!r}")
                return parcel

    def text(self, **source: str) -> str:
        """The whole text of the parcel `source` names (parcel, token or window), its pieces and lines checked."""
        got, at = b"", 0
        while True:
            answer = self.ask("parcel_get", at=at, **source)
            piece = answer["data"].encode()
            need(self.answered <= LINE, f"an answer line of {self.answered} bytes at {at}")
            need(len(piece) <= PIECE, f"a piece of {len(piece)} bytes at {at}")
            got += piece
            if answer["next"] is None:
                return got.decode()
            need(answer["next"] == at + len(piece) and piece, f"next {answer['next']} after {len(piece)} bytes at {at}")
            at = answer["next"]

    def state(self, parcel: str) -> str:
        return str(self.ask("parcel_state", parcel=parcel)["state"])


def folder_of(suite: Suite, check: str) -> Path:
    """The check's own folder. What a check leaves is found by its folder's name, and checks run side by side, so no
    name may be the beginning of another, as ps1 is of ps10."""
    return suite.check_folder(f"{check}-run")


class Bench:
    """A server with an owner connection, and windows and tabs by name."""

    def __init__(self, suite: Suite, check: str, server: Path | None = None, **options: Any) -> None:
        work = folder_of(suite, check)
        self.server = WindowServer(server or suite.server, suite.cli, work, fault=suite.args.fault, **options)
        self.owner = self.connect()
        self.windows: dict[str, str] = {}
        self.clients: dict[str, RawConn] = {}

    def connect(self, owner: bool = True) -> Wire:
        conn = Wire(self.server.sock, timeout=30)
        self.server.conns.append(conn)
        if owner:
            conn.auth(self.server.token)
        return conn

    def window(self, name: str, tabs: int, argv: list[str] | None = None) -> list[str]:
        """Opens window `name` with `tabs` tabs; their ids, in the ids' own order, which is also the tabs' order."""
        conn, window = self.server.open_window(f"client-{name}", "new")
        self.clients[name], self.windows[name] = conn, window
        made = [self.server.open_tab(conn, argv=argv) for _ in range(tabs)]
        if made != sorted(made):
            view = conn.call(3, "workspace_get")
            groups = sorted(view["groups"], key=lambda group: group["focus"])
            conn.call(3, "workspace_set", revision=view["revision"], groups=groups, active=0)
        return sorted(made)

    def listed(self) -> list[tuple[str, str, list[str]]]:
        return [(w["id"], w["state"], list(w["tabs"])) for w in self.owner.ask("windows_list")["windows"]]

    def tabs(self, name: str) -> list[str] | None:
        return next((tabs for window, _, tabs in self.listed() if window == self.windows[name]), None)

    def state_of(self, window: str) -> str | None:
        return next((state for found, state, _ in self.listed() if found == window), None)

    def move(self, tabs: list[str], to: str, **more: Any) -> dict[str, Any]:
        return self.owner.ask("tabs_move", tabs=tabs, window=self.windows.get(to, to), **more)

    def unchanged(self, what: str, act: Callable[[], None]) -> None:
        before = self.listed()
        act()
        after = self.listed()
        need(after == before, f"{what} changed the windows: {before} became {after}")

    def split(self, name: str, tab: str) -> str:
        """Splits `tab` of window `name` with a new pane, 0.3 to 0.7, the focus staying with `tab`; the new pane."""
        conn = self.clients[name]
        pane = self.server.open_tab(conn, argv=QUIET)
        view = conn.call(3, "workspace_get")
        layout = {"Split": {"axis": "Columns", "ratio": 0.3, "first": {"Leaf": tab}, "second": {"Leaf": pane}}}
        groups = [g if g["focus"] != tab else {"layout": layout, "focus": tab, "name": "split"}
                  for g in view["groups"] if g["focus"] != pane]
        conn.call(3, "workspace_set", revision=view["revision"], groups=groups, active=0)
        return pane


@contextmanager
def bench(suite: Suite, check: str, **options: Any) -> Iterator[Bench]:
    made = Bench(suite, check, **options)
    try:
        yield made
    finally:
        made.server.close()


def ps0(suite: Suite) -> None:
    with bench(suite, "PS0") as b:
        hello = b.owner.ask("hello")
        need("tabs_move" in hello["capabilities"], f"no tabs_move among the capabilities {hello['capabilities']}")
        a1, a2 = b.window("A", 2)
        b.window("B", 1)
        token = b.owner.ask("tab_drag_token", tab_id=a1)
        need(sorted(token) == ["expires_in", "instance", "token"], f"tab_drag_token answers {token}")
        answer = b.owner.ask("tab_move", tab_id=a1, window=b.windows["B"], token=token["token"])
        need(answer == {"window": b.windows["B"]}, f"tab_move answers {answer}")
        need(b.tabs("A") == [a2], f"A after tab_move: {b.tabs('A')}")


def ps1(suite: Suite) -> None:
    with bench(suite, "PS1") as b:
        a, bs = b.window("A", 4), b.window("B", 2)
        pids = [b.server.pid_of(tab) for tab in a]
        given = [a[3], a[0], a[2]]
        answer = b.move(given, "B")
        need(b.tabs("B") == bs + given, f"B holds {b.tabs('B')}, want {bs + given}")
        need(b.tabs("A") == [a[1]], f"A holds {b.tabs('A')}, want {[a[1]]}")
        need(answer == {"window": b.windows["B"], "from": b.windows["A"]}, f"the answer {answer}")
        need(all(proc_alive(pid) for pid in pids), "a moved shell ended")
        need([b.server.pid_of(tab) for tab in a] == pids, "a tab has another shell after the move")


def ps2(suite: Suite) -> None:
    with bench(suite, "PS2") as b:
        a = b.window("A", 3, QUIET)
        b.window("B", 1, QUIET)
        pane = b.split("A", a[0])

        def held(name: str) -> dict[str, Any] | None:
            groups = b.clients[name].call(3, "workspace_get")["groups"]
            return next((group for group in groups if group["focus"] == a[0]), None)

        before = need(held("A"), "A holds the split tab")
        for named, to in ((sorted([a[0], pane]), "B"), ([pane], "A")):
            b.move(named, to)
            need(held(to) == before, f"named by {len(named)} panes the tab became {held(to)}, was {before}")
            everywhere = [tab for _, _, tabs in b.listed() for tab in tabs]
            need(len(everywhere) == 4 and len(set(everywhere)) == 4, f"four tabs, each once: {b.listed()}")


def ps3(suite: Suite) -> None:
    with bench(suite, "PS3") as b:
        a, bs = b.window("A", 3, QUIET), b.window("B", 2, QUIET)
        b.move(a[:1], "B", before=bs[1])
        need(b.tabs("B") == [bs[0], a[0], bs[1]], f"before b2: {b.tabs('B')}, want {[bs[0], a[0], bs[1]]}")
        pane = b.split("B", bs[1])
        b.move(a[1:2], "B", before=pane)
        want = [bs[0], a[0], a[1], bs[1]]
        need(b.tabs("B") == want, f"before b2's second pane: {b.tabs('B')}, want {want}")
        to = b.windows["B"]
        for what, tabs, before in (
            ("before a moved tab", [a[0], a[1]], a[1]),
            ("before a pane of another window", [a[0]], a[2]),
            ("before a pane that is none", [a[0]], "no-such-pane"),
        ):
            b.unchanged(what, lambda t=tabs, p=before, w=what: b.owner.refused(
                "tabs_move", ("invalid_request",), w, tabs=t, window=to, before=p))


def ps4(suite: Suite) -> None:
    with bench(suite, "PS4") as b:
        a = b.window("A", 41, QUIET)
        b.window("B", 1, QUIET)
        moving, stop = set(a[1:]), threading.Event()
        torn: list[str] = []
        reads = [0, 0, 0]

        def read(place: int, conn: Wire) -> None:
            while not stop.is_set():
                windows = conn.ask("windows_list")["windows"]
                counts = [len(moving & set(window["tabs"])) for window in windows]
                reads[place] += 1
                if sorted(counts) != [0, 40]:
                    torn.append(str(counts))

        threads = [threading.Thread(target=read, args=(n, b.connect())) for n in range(3)]
        for thread in threads:
            thread.start()
        try:
            for turn in range(20):
                b.move(a[1:], "BA"[turn % 2])
                time.sleep(0.02)
        finally:
            stop.set()
            for thread in threads:
                thread.join(30)
        need(min(reads) >= 20, f"the readers read too seldom to judge: {reads}")
        need(not torn, f"{len(torn)} of {sum(reads)} answers saw the tabs apart, per window: {torn[:3]}")


def ps5(suite: Suite) -> None:
    with bench(suite, "PS5") as b:
        loose = b.server.open_tab(argv=QUIET)
        need(b.move([loose], "new")["from"] is None, "a tab in no window has from null")
        a = b.window("A", 4)
        pids = [b.server.pid_of(tab) for tab in a]

        def order() -> list[str]:
            return [group["focus"] for group in b.owner.ask("workspace_get")["groups"]]

        before = order()
        claimed = b.move([a[0], a[2]], "new")["window"]
        left = b.move([a[1]], "new")["window"]
        started = time.monotonic()
        need(order() == before, f"the order over all windows {order()}, was {before}")
        found = {window: (state, tabs) for window, state, tabs in b.listed()}
        need(found.get(claimed) == ("open", [a[0], a[2]]), f"the new window: {found.get(claimed)}")
        conn, _ = b.server.open_window("claims", claimed)
        groups = [group["focus"] for group in conn.call(3, "workspace_get")["groups"]]
        need(groups == [a[0], a[2]], f"the claiming window shows {groups}")
        time.sleep(max(0.0, started + 6 - time.monotonic()))
        need(b.state_of(left) == "open", f"unclaimed for 6 s the window is {b.state_of(left)}")
        need(wait(lambda: b.state_of(left) == "closed", 7, 0.2), f"unclaimed for 13 s it is {b.state_of(left)}")
        need(b.state_of(claimed) == "open", f"the claimed window is {b.state_of(claimed)}")
        need(all(proc_alive(pid) for pid in pids), "a moved shell ended")


def ps6(suite: Suite) -> None:
    with bench(suite, "PS6") as b:
        a, bs = b.window("A", 2, QUIET), b.window("B", 2, QUIET)
        named = sorted([a[0], bs[0]])
        for turn in ("the move", "the same again"):
            b.move(named, "B")
            need(b.tabs("B") == [bs[1], *named], f"{turn}: B holds {b.tabs('B')}, want {[bs[1], *named]}")
            need(b.tabs("A") == [a[1]], f"{turn}: A holds {b.tabs('A')}")


def ps7(suite: Suite) -> None:
    with bench(suite, "PS7") as b:
        a = b.window("A", 3, QUIET)
        b.window("B", 1, QUIET)
        view = b.clients["A"].call(3, "workspace_get")
        b.clients["A"].call(3, "workspace_set", revision=view["revision"], groups=view["groups"], active=2)
        b.move([a[2]], "B")
        view = b.clients["A"].call(3, "workspace_get")
        shown = view["active"]
        need(isinstance(shown, int) and 0 <= shown < len(view["groups"]) == 2, f"A shows tab {shown} of {view['groups']}")
        b.move(a[:2], "B")
        need(b.state_of(b.windows["A"]) is None, f"A without a tab is still listed: {b.listed()}")


def ps8(suite: Suite) -> None:
    with bench(suite, "PS8") as b:
        a = b.window("A", 3, QUIET)
        b.window("B", 1, QUIET)
        b.window("C", 1, QUIET)
        b.clients["C"].call(3, "window_close", window=b.windows["C"])
        need(wait(lambda: b.state_of(b.windows["C"]) == "closed", 5), "C is closed")
        gone = b.server.open_tab(b.clients["A"], argv=QUIET)
        b.owner.call(1, "close_tab", tab_id=gone)
        need(wait(lambda: gone not in (b.tabs("A") or []), 10), "the ended tab leaves A")
        to, closed = b.windows["B"], b.windows["C"]
        as_before = need(error_of(b.owner.exchange(3, "tab_move", tab_id=a[0], window=closed)), "tab_move to a closed window")
        begun = b.owner.put("half", last=False)
        cases: list[tuple[str, tuple[str, ...], dict[str, Any]]] = [
            ("a gone tab among good ones", ("not_found",), {"tabs": [a[0], gone, a[1]], "window": to}),
            ("an unknown window", ("not_found",), {"tabs": a[:2], "window": "w99"}),
            ("a closed window", (as_before[0],), {"tabs": a[:2], "window": closed}),
            ("an unknown parcel", ("not_found",), {"tabs": a[:2], "window": to, "parcel": UNKNOWN}),
            ("an unfinished parcel", ("not_found", "invalid_request", "conflict"),
             {"tabs": a[:2], "window": to, "parcel": begun}),
            ("no tabs", ("invalid_request",), {"tabs": [], "window": to}),
            ("1025 ids", ("invalid_request",), {"tabs": [a[0]] * 1025, "window": to}),
            ("tabs that are no list", ("invalid_request",), {"tabs": a[0], "window": to}),
            ("a tab that is a number", ("invalid_request",), {"tabs": [7], "window": to}),
            ("tabs left out", ("invalid_request",), {"window": to}),
            ("the window left out", ("invalid_request",), {"tabs": a[:2]}),
            ("a token that is a number", ("invalid_request",), {"tabs": a[:2], "window": to, "token": 7}),
            ("an unknown field", ("invalid_request",), {"tabs": a[:2], "window": to, "extra": 1}),
        ]
        cases += [(f"the window id {bad!r}", ("invalid_request",), {"tabs": a[:2], "window": bad})
                  for bad in ("", "w" * 65, "w 1", "w\x1b1", "w\u202e1", "../w1")]
        for what, codes, arguments in cases:
            b.unchanged(what, lambda w=what, c=codes, g=arguments: b.owner.refused("tabs_move", c, w, **g))
        b.owner.refused("tabs_drag_token", ("not_found",), "a token for a gone tab", tabs=[a[0], gone])
        b.owner.refused("tabs_drag_token", ("invalid_request",), "a token for no tabs", tabs=[])


def ps9(suite: Suite) -> None:
    with bench(suite, "PS9") as b:
        a = b.window("A", 5, QUIET)
        b.window("B", 1, QUIET)
        to = b.windows["B"]
        pair = a[:2]
        made = b.owner.ask("tabs_drag_token", tabs=pair)
        instance = hashlib.sha256(str(b.server.sock).encode()).hexdigest()[:16]
        need(re.fullmatch(r"[0-9a-f]{32}", str(made.get("token"))), f"a token of 32 hex digits: {made}")
        need((made.get("instance"), made.get("expires_in")) == (instance, 30), f"instance {instance}, 30 s: {made}")
        for what, tabs in (("fewer tabs", a[:1]), ("more tabs", a[:3]), ("other tabs", a[2:4])):
            # A token of its own for each case: a refusal may well spend it.
            token = b.owner.ask("tabs_drag_token", tabs=pair)["token"]
            b.unchanged(what, lambda w=what, t=tabs, k=token: b.owner.refused(
                "tabs_move", ("permission_denied",), f"a token used for {w}", tabs=t, window=to, token=k))
        b.unchanged("an unknown token", lambda: b.owner.refused(
            "tabs_move", ("permission_denied",), "an unknown token", tabs=pair, window=to, token=UNKNOWN))
        b.move(pair, "B", token=made["token"])
        need(b.tabs("A") == a[2:], f"the token's own tabs moved: A holds {b.tabs('A')}")
        b.unchanged("a spent token", lambda: b.owner.refused(
            "tabs_move", ("permission_denied",), "a spent token", tabs=pair, window=b.windows["A"], token=made["token"]))
    with bench(suite, "PS9-old", extra_env={"BOLTTY_GATE_DRAG_TOKEN_MS": "800"}) as b:
        a = b.window("A", 2, QUIET)
        b.window("B", 1, QUIET)
        token = b.owner.ask("tabs_drag_token", tabs=a[:1])["token"]
        time.sleep(2)
        b.unchanged("a token run out", lambda: b.owner.refused(
            "tabs_move", ("permission_denied",), "a token run out", tabs=a[:1], window=b.windows["B"], token=token))


def ps10(suite: Suite) -> None:
    with bench(suite, "PS10") as b:
        a = b.window("A", 3, QUIET)
        b.window("B", 1, QUIET)
        marker = "parcel-secret-5150"
        ready, bound = b.owner.put(marker), b.owner.put(marker)
        token = b.owner.ask("tabs_drag_token", tabs=a[:1], parcel=ready)["token"]
        b.move(a[1:2], "B", parcel=bound)
        to = b.windows["B"]
        calls: list[dict[str, Any]] = [
            {"op": "tabs_move", "tabs": a[:1], "window": to, "token": token},
            {"op": "tabs_drag_token", "tabs": a[:1]},
            {"op": "parcel_put", "data": "x", "last": True},
            {"op": "parcel_get", "parcel": ready, "at": 0},
            {"op": "parcel_get", "token": token, "at": 0},
            {"op": "parcel_get", "window": to, "at": 0},
            {"op": "parcel_state", "parcel": ready},
            {"op": "parcel_done", "parcel": ready},
        ]
        requests = [{"v": version, **call} for version in (3, 4) for call in calls]
        # Windows of its own for the pane's program, so that A and B are the same before and after.
        side, _ = b.server.open_window("client-side", "new")
        b.server.open_tab(side, argv=QUIET)
        before = {name: b.tabs(name) for name in "AB"}
        answers = b.server.pane_requests([{"v": 3, "op": "auth", "token": b.server.token}, *requests], conn=side)[1:]
        stranger = b.connect(owner=False)
        answers += [stranger.exchange(call["v"], **{k: v for k, v in call.items() if k != "v"}) for call in requests]
        need(len(answers) == 2 * len(requests), f"an answer to every request: {answers}")
        for who, call, answer in zip(["a pane's program"] * len(requests) + ["a stranger"] * len(requests),
                                     requests * 2, answers, strict=True):
            error = error_of(answer) if isinstance(answer, dict) else None
            codes = ("permission_denied",) if call["v"] == 3 else ("permission_denied", "unknown_operation")
            need(error is not None and error[0] in codes, f"{who}, {call}: want it refused, got {answer}")
            need(marker not in json.dumps(answer), f"{who}, {call}: the text is in the answer")
        need({name: b.tabs(name) for name in "AB"} == before, f"the windows changed: {b.listed()}")
        need((b.owner.state(ready), b.owner.state(bound)) == ("ready", "bound"), "a stranger changed a parcel")


def ps11(suite: Suite) -> None:
    with bench(suite, "PS11") as b:
        letters = ["a", "é", "€", "😀", '"', "\\", "\n", "\t", "\r", "\x01", "\x7f", "\u2028"]
        mixed = "".join(random.Random(29).choices(letters, k=600_000))
        # One byte and then characters of four: the first cut at 512 KiB lies inside a character.
        for what, text in (
            ("4 byte characters", "a" + "😀" * (PIECE // 4 + 1000)),
            ("mixed characters", mixed),
            ("control characters", "\x01" * PIECE),
            ("nothing", ""),
        ):
            parcel = b.owner.put(text)
            got = b.owner.text(parcel=parcel)
            same = next((n for n, (x, y) in enumerate(zip(got, text, strict=False)) if x != y), min(len(got), len(text)))
            need(got == text, f"{what}: {len(got)} characters came back of {len(text)}, the same up to {same}")
            b.owner.ask("parcel_done", parcel=parcel)
        full = "b" * PIECE
        parcel = b.owner.ask("parcel_put", data=full, last=True)["id"]
        need(b.owner.text(parcel=parcel) == full, "a put of exactly 512 KiB comes back")


def ps12(suite: Suite) -> None:
    with bench(suite, "PS12") as b:
        a = b.window("A", 3, QUIET)
        b.window("B", 1, QUIET)
        own = b.owner
        seen = [own.state(UNKNOWN)]
        parcel = own.put("one", last=False)
        seen.append(own.state(parcel))
        own.put(" two", parcel=parcel)
        seen.append(own.state(parcel))
        own.refused("parcel_put", ("invalid_request", "resource_limit", "not_found", "conflict"), "a put to a finished parcel",
                    parcel=parcel, data="more", last=True)
        need(own.text(parcel=parcel) == "one two", f"the parcel holds {own.text(parcel=parcel)!r}")
        b.move(a[:1], "B", parcel=parcel)
        seen.append(own.state(parcel))
        need(own.text(window=b.windows["B"]) == "one two", "B's parcel is the one bound to it")
        own.ask("parcel_done", parcel=parcel)
        seen.append(own.state(parcel))
        need(seen == ["gone", "open", "ready", "bound", "taken"], f"the states {seen}")
        own.refused("parcel_get", ("not_found",), "by id after done", parcel=parcel, at=0)
        own.refused("parcel_get", ("not_found",), "by window after done", window=b.windows["B"], at=0)
        tied = own.put("three")
        token = own.ask("tabs_drag_token", tabs=a[1:2], parcel=tied)["token"]
        need(own.text(token=token) == "three", "the token's parcel")
        own.ask("parcel_done", parcel=tied)
        own.refused("parcel_get", ("not_found",), "by token after done", token=token, at=0)


def ps13(suite: Suite) -> None:
    with bench(suite, "PS13") as b:
        a = b.window("A", 5, QUIET)
        b.window("B", 1, QUIET)
        own, to = b.owner, b.windows["B"]
        own.refused("parcel_get", ("not_found",), "a window with no parcel", window=to, at=0)
        # Put in the other order than bound: what counts is how long a parcel has waited for the window.
        second = own.put("second")
        first = own.put("first")
        b.move(a[:1], "B", parcel=first)
        time.sleep(0.05)
        b.move(a[1:2], "B", parcel=second)
        for parcel, text in ((first, "first"), (second, "second")):
            for _ in range(2):
                answer = own.ask("parcel_get", window=to, at=0)
                need((answer["id"], answer["data"], answer["next"]) == (parcel, text, None), f"want {text}: {answer}")
            own.ask("parcel_done", parcel=parcel)
        own.refused("parcel_get", ("not_found",), "a window whose parcels are done", window=to, at=0)
        tied = own.put("tied")
        token = own.ask("tabs_drag_token", tabs=a[2:3], parcel=tied)["token"]
        need([own.text(token=token) for _ in range(2)] == ["tied", "tied"], "two reads by token")
        b.move(a[2:3], "B", token=token)
        need(b.tabs("A") == a[3:], f"the token moves after two reads: A holds {b.tabs('A')}")


def ps14(suite: Suite) -> None:
    with bench(suite, "PS14") as b:
        own = b.owner
        own.refused("parcel_put", ("invalid_request", "resource_limit"), "a put over 512 KiB", data="x" * (PIECE + 1), last=False)
        parcel, piece = None, "x" * PIECE
        for _ in range(PARCEL // PIECE):
            parcel = own.ask("parcel_put", data=piece, last=False, **({"parcel": parcel} if parcel else {}))["id"]
        need(own.state(parcel) == "open", f"at 64 MiB the parcel is {own.state(parcel)}")
        own.refused("parcel_put", ("resource_limit",), "a byte over 64 MiB", parcel=parcel, data="x", last=True)
        need(own.state(parcel) == "gone", f"over 64 MiB the parcel is {own.state(parcel)}")
        for _ in range(8):
            own.put("x", last=False)
        own.refused("parcel_put", ("resource_limit",), "a ninth parcel", data="x", last=True)


def ps15(suite: Suite) -> None:
    with bench(suite, "PS15", extra_env={"BOLTTY_GATE_PARCEL_MS": "1000"}) as b:
        a = b.window("A", 2, QUIET)
        b.window("B", 1, QUIET)
        own = b.owner
        read = own.put("read")
        end = time.monotonic() + 3
        while time.monotonic() < end:
            time.sleep(0.4)
            need(own.state(read) == "ready", f"a parcel read every 0.4 s is {own.state(read)}")
            own.text(parcel=read)
        begun, ready, bound = own.put("open", last=False), own.put("ready"), own.put("bound")
        b.move(a[:1], "B", parcel=bound)
        need([own.state(p) for p in (begun, ready, bound)] == ["open", "ready", "bound"], "the three before they run out")
        time.sleep(2)
        states = [own.state(p) for p in (read, begun, ready, bound)]
        need(states == ["gone"] * 4, f"left alone for 2 s: {states}")
        own.refused("parcel_get", ("not_found",), "by id, run out", parcel=ready, at=0)
        own.refused("parcel_get", ("not_found",), "by window, run out", window=b.windows["B"], at=0)


def updated(b: Bench) -> None:
    """Has the server update itself (boltty-cli server restart) and connects again."""
    before = b.server.pid
    done = b.server.cli("server", "restart")
    need(done.returncode == 0, f"server restart ({done.returncode}): {done.stderr}")
    b.server._close_conns()
    until(b.server.sock.exists, "the socket after the update", 10)
    b.server.token = Path(f"{b.server.sock}.owner").read_text(encoding="utf-8").strip()
    b.owner = b.connect()
    b.server.owner = b.owner
    need(b.owner.ask("hello")["server_pid"] == before, "the server has another pid after the update")


def own_server(suite: Suite, check: str) -> Path:
    """A copy of the server in the check's own folder: an update starts the program from its path again."""
    copy = folder_of(suite, check) / "boltty-server"
    shutil.copy2(suite.server, copy)
    return copy


def ps16(suite: Suite) -> None:
    with bench(suite, "PS16", server=own_server(suite, "PS16")) as b:
        a = b.window("A", 3, QUIET)
        b.window("B", 1, QUIET)
        parcel = b.owner.put("over an update")
        token = b.owner.ask("tabs_drag_token", tabs=a[:1], parcel=parcel)["token"]
        before = b.listed()
        updated(b)
        need(b.listed() == before, f"the update changed the windows: {before} became {b.listed()}")
        need(b.owner.state(parcel) == "gone", f"after the update the parcel is {b.owner.state(parcel)}")
        b.owner.refused("parcel_get", ("not_found",), "the parcel after the update", parcel=parcel, at=0)
        b.unchanged("the token after the update", lambda: b.owner.refused(
            "tabs_move", ("permission_denied",), "the token after the update", tabs=a[:1], window=b.windows["B"], token=token))
        parcel = b.owner.put("new")
        token = b.owner.ask("tabs_drag_token", tabs=a[:1], parcel=parcel)["token"]
        need(b.owner.text(token=token) == "new", "a new parcel")
        b.move(a[:1], "B", token=token)
        need(a[0] in (b.tabs("B") or []), f"a new token moves: {b.listed()}")


def ps17(suite: Suite) -> None:
    marker = "parcel-private-7391-é"
    forms = {marker.encode(), marker.encode("utf-16-le"), marker[:-1].encode(), json.dumps(marker)[1:-1].encode()}
    # Base64 of the marker as it stands at any of the three places in a group of three bytes, its uneven ends left out.
    forms |= {base64.b64encode(b"\0" * n + marker.encode())[4:-4] for n in range(3)}

    def holding(b: Bench) -> list[str]:
        found = []
        for path in b.server.work.rglob("*"):
            if path.is_file() and not path.is_symlink() and path.name != "boltty-server":
                data = path.read_bytes()
                found += [str(path.relative_to(b.server.work))] if any(form in data for form in forms) else []
        return found

    settings = {"restore_layout": True, "restore_scrollback_lines": 100, "restore_save_seconds": 5}
    with bench(suite, "PS17", server=own_server(suite, "PS17"), config=settings) as b:
        a = b.window("A", 3)
        b.window("B", 1)
        (b.server.home / "control.txt").write_text(marker, encoding="utf-8")
        need(holding(b) == ["home/control.txt"], f"the search finds a file that holds the text: {holding(b)}")
        (b.server.home / "control.txt").unlink()
        own = b.owner
        done, bound, ready = own.put(marker * 50), own.put(marker * 50), own.put(marker * 50)
        own.text(parcel=done)
        b.move(a[:1], "B", parcel=done)
        own.ask("parcel_done", parcel=done)
        b.move(a[1:2], "B", parcel=bound)
        own.ask("tabs_drag_token", tabs=a[2:], parcel=ready)
        heard = [conn.exchange(version, op, after=0, timeout_ms=0)
                 for conn in (own, b.connect(owner=False)) for version in (3, 4) for op in ("events", "agent_events")]
        need(any(error_of(answer) is None for answer in heard), f"no events could be read: {heard}")
        need(not any(form.decode("latin-1") in json.dumps(heard, ensure_ascii=False).encode().decode("latin-1")
                     for form in forms), "the text is in an event")
        # Longer than the server's save of the layout and the panes' output, and then an update.
        time.sleep(7)
        updated(b)
        time.sleep(1)
        need(not holding(b), f"the text is in {holding(b)}")


def ps18(suite: Suite) -> None:
    with bench(suite, "PS18") as b:
        a = b.window("A", 4)
        b.window("B", 1, QUIET)
        b.window("C", 1, QUIET)
        three = a[1:]
        pids = [b.server.pid_of(tab) for tab in three]
        one, two = b.connect(), b.connect()

        def race(*acts: Callable[[], Any]) -> None:
            barrier = threading.Barrier(len(acts))

            def run(act: Callable[[], Any]) -> None:
                barrier.wait(5)
                act()

            threads = [threading.Thread(target=run, args=(act,)) for act in acts]
            for thread in threads:
                thread.start()
            for thread in threads:
                thread.join(20)

        def together(what: str, homes: tuple[str, ...]) -> None:
            holders = [window for window, _, tabs in b.listed() for tab in tabs if tab in three]
            need(len(holders) == 3 and len(set(holders)) == 1 and holders[0] in homes, f"{what}: {b.listed()}")

        for turn in range(10):
            race(lambda: one.exchange(3, "tabs_move", tabs=three, window=b.windows["B"]),
                 lambda: two.exchange(3, "tabs_move", tabs=three, window=b.windows["C"]))
            together(f"round {turn}, to B and to C", (b.windows["B"], b.windows["C"]))
            b.move(three, "A")
            need((b.tabs("A") or [])[1:] == three, f"round {turn}: back in A: {b.listed()}")
        for turn in range(10):
            b.window("D", 1, QUIET)
            closing = b.windows["D"]
            race(lambda to=closing: one.exchange(3, "tabs_move", tabs=three, window=to),
                 lambda to=closing: two.exchange(3, "window_close", window=to))
            together(f"round {turn}, to a closing window", (b.windows["A"], closing))
            b.move(three, "A")
        need(all(proc_alive(pid) for pid in pids), "a moved shell ended")


CHECKS = {"PS0": ps0, "PS1": ps1, "PS2": ps2, "PS3": ps3, "PS4": ps4, "PS5": ps5, "PS6": ps6, "PS7": ps7, "PS8": ps8,
          "PS9": ps9, "PS10": ps10, "PS11": ps11, "PS12": ps12, "PS13": ps13, "PS14": ps14, "PS15": ps15,
          "PS16": ps16, "PS17": ps17, "PS18": ps18}


def main() -> int:
    order = tuple(CHECKS)
    args = make_parser("Gate for the server's part of moving a project between windows", order).parse_args()
    if args.fault and args.fault not in FAULTS:
        print(f"FAIL: unknown fault {args.fault!r}; the faults are {', '.join(FAULTS)}", flush=True)
        return 1
    suite = Suite("gate-project-move-server", "BOLTTY_PROJECT_MOVE_SERVER_WORK", order, NAMES, FAULTS, args)
    suite.exact_faults = True
    # The checks spend nearly all their time waiting, each for a server of its own, so four run at a time.
    with ThreadPoolExecutor(4) as pool:
        for name in suite.selected:
            pool.submit(suite.run_check, name, lambda check=CHECKS[name]: check(suite))
    return suite.finish()


if __name__ == "__main__":
    sys.exit(main())
