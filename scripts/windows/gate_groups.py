#!/usr/bin/env python3
"""Gate for tabs in the project or group the user chose, whatever folder they work in.

Usage: gate_groups.py [--x11] [--part 1|2|3|4] [--app PATH] [--old-server PATH] [--fault NAME] [--only GR1,...] [--keep]
                      [--manual-ok]

The desk is gate_project_move.py's: two windows of one server, A with project alpha (tabs a1 and a2), beta (b1 and b2)
and Other (o1), B with gamma (g1). Every tab's shell works in its own project's folder throughout. The parts can run
beside each other.

Checks (expected values fixed before the first run):

Part 1, dragging
  GR1  on-header     a2 over beta's header: side-head-drop "beta", no drop line, the card allowed. Released: alpha is a1,
                     beta b1 b2 a2; the server's place of a2 is beta's folder and no other tab has one; a2's shell and
                     folder are as before.
  GR2  between       a2 between b1 and b2: a drop line, no lit header. Released: b1 a2 b2.
  GR3  folded        beta folded, a2 on its header: a2 is beta's last tab.
  GR4  no-place      a2 over Other's header: nothing lit, the card not allowed, all as before. Esc over beta: the same.
  GR5  says-where    a2 in beta: its second line is alpha's folder, its tooltip "Works in ~/alpha, branch main"; a tab
                     that was not moved shows its branch.

Part 2, groups
  GR6  new-group     No "New group" place before a drag; while a2 is dragged one is drawn, lit with the pointer in it.
                     Released: a header with a name field. "Gate tools", Enter: a group "Gate tools" with a2 alone, marked
                     as the user's own, the place ":Gate tools".
  GR7  esc           Esc in that field: no group, a2 back in alpha, no place kept.
  GR8  rename        A group's menu has "Rename group…", "Break up group" and the two moves to a window; a project's
                     has neither of the first two. Renamed to
                     "Tools": the group is "Tools" with the same tabs. The name of another group is not taken: the field
                     stays, a notice says why. A group may be named like a project: "beta" beside beta.
  GR9  break-up      Break up group: its tabs are in their folders' projects, no place kept, the group gone. A group whose
                     only tab leaves is gone too.

Part 3, menus and what comes along
  GR10 menu          a2's menu, "Move to project…": beta and "New group…", not alpha, not Other. beta chosen: a2 is
                     there. "Back to its folder's project", which was not in the menu before, puts it back.
  GR11 palette       The palette has "Move tab to project…", and "Move tab back to its folder's project" only for a tab
                     that was moved; both do what they say.
  GR12 opens         With a2 in beta shown, Ctrl+Shift+T: the new tab is in beta too, wherever its shell works.
  GR13 cd            a2 in beta, its shell goes to gamma's folder: it stays in beta.
  GR14 window        beta with a2 moved to a window of its own by its header's menu: b1, b2 and a2 go.

Part 4, the server
  GR15 restart       a2 is in beta and a1 in the group "Gate tools" after a restart of the server that keeps the shells,
                     and after one that ends them, with the layout restored.
  GR16 older-window  A workspace_set that leaves places out, as a window from before 2.11.0 sends it, takes none away.
  GR17 refuses       tab_place refuses a relative folder, an empty name and a name with a control character, and an
                     agent's connection altogether; the places are as before.
  GR18 old-server    On a server from before 2.11.0 (--old-server): "Move to project…" is greyed, the palette has no
                     entry, a drag shows no place for a new group and lights no header, all as before.
  GR19 own-tabs      After a restart that ends the shells each window shows its own tabs again, with the layout restored,
                     and one new shell each without that; a command typed in A runs.

Planted faults (BOLTTY_CONTROL_FAULT, a control-faults build), each failing exactly the checks named in FAULTS.

Prints "<gate>: PASS" (exit 0) or "<gate>: FAIL ..." (exit 1) last; a fault run always the second, saying whether the
fault was caught by exactly its checks.
"""

from __future__ import annotations

import subprocess
import sys
import time
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0, str(HERE))

import gate_project_move as moving
import gate_window_drag as rigs
from gate_project_move import Desk, rigs_drawn
from windows_kit import RawConn, SkipCheck, Suite, WindowHandle, make_parser, need, wait

MOVE, BACK, NEW = "Move to project\u2026", "Back to its folder's project", "New group\u2026"
RENAME, BREAK_UP = "Rename group\u2026", "Break up group"
IN_PALETTE, BACK_IN_PALETTE = "Move tab to project\u2026", "Move tab back to its folder's project"
A_TABS, B_TABS = ("a1", "a2", "b1", "b2", "o1"), ("g1",)
START = {"alpha": ["a1", "a2"], "beta": ["b1", "b2"], "Other": ["o1"]}

FAULTS: dict[str, tuple[str, ...]] = {
    # Listed by its folder, a tab put elsewhere is nowhere the checks look for it.
    "place-ignored": (
        "GR1", "GR2", "GR3", "GR5", "GR6", "GR7", "GR8", "GR9", "GR10", "GR11", "GR12", "GR13", "GR14", "GR15",
    ),
    "placed-folder-hidden": ("GR5",),
    # The drop only changes the order, so the tab stays listed under its folder.
    "drag-crosses-projects": ("GR2",),
    # The window's connection to a new server does not say which window it is, so every tab is shown.
    "window-reconnect-unnamed": ("GR15", "GR19"),
    "place-lost-on-restart": ("GR15",),
    "place-lost-on-set": ("GR16",),
}


class Groups(Desk):
    """The desk with what this gate asks of it."""

    def listed(self, handle: WindowHandle | None = None) -> dict[str, list[str]]:
        """Each header of `handle` with the names of its rows, in order."""
        handle = handle or self.a
        return {project: self.rows(handle, project) for project in self.headers(handle)}

    def is_listed(self, want: dict[str, list[str]], handle: WindowHandle | None = None) -> None:
        need(wait(lambda: self.listed(handle) == want, 5), f"the side tabs are {self.listed(handle)}, want {want}")

    def places(self) -> dict[str, str]:
        """The place the server keeps of each tab that has one, by the tab's name."""
        by_id = {tab: name for name, tab in self.tabs.items()}
        groups = self.owner.call(3, "workspace_get")["groups"]
        return {by_id.get(group["focus"], group["focus"]): group["place"] for group in groups if group.get("place")}

    def row(self, name: str, handle: WindowHandle | None = None) -> dict[str, Any]:
        handle = handle or self.a
        found = wait(lambda: next((r for r in handle.side_rows() if r["text"] == name), None), 5)
        return need(found, f"no row {name}")

    def cwd(self, name: str) -> str:
        return str(self.owner.call(3, "terminal_info", tab_id=self.tabs[name])["cwd"])

    def carry(self, name: str, to: tuple[int, int], over: Callable[[], None] | None = None, **more: Any) -> None:
        """Drags the row `name` of A to `to`."""
        self.focus(self.a)
        self.drag(self.middle(self.a, self.row(name)["box"]), to, over, **more)

    def on_header(self, project: str) -> tuple[int, int]:
        return self.middle(self.a, self.header(self.a, project)["box"])

    def into_beta(self) -> None:
        """a2 dragged to the end of beta."""
        self.carry("a2", self.on_header("beta"))
        self.is_listed({"alpha": ["a1"], "beta": ["b1", "b2", "a2"], "Other": ["o1"]})

    def into_new_group(self, name: str, called: str) -> None:
        """The tab `name` dragged into a new group, which is then called `called`."""

        def aim() -> None:
            zone = need(wait(lambda: rigs_drawn(self.a, "side-new-group"), 2), "no place for a new group while dragging")
            self.point(*self.middle(self.a, zone["box"]))
            lit = wait(lambda: (rigs_drawn(self.a, "side-new-group") or {}).get("over") is True, 2)
            need(lit, "the place for a new group is not lit")

        self.carry(name, self.on_header("beta"), aim)
        self.named(called)

    def named(self, name: str, key: str = "Return") -> None:
        """Types `name` over what the open name field holds."""
        need(wait(lambda: rigs_drawn(self.a, "group-name-field"), 3), "no field for the group's name")
        self.key("ctrl+a")
        self.type(name)
        self.key(key)

    def tab_menu(self, name: str) -> list[dict[str, Any]]:
        self.focus(self.a)
        self.click(self.a, self.row(name)["box"], right=True)
        return need(wait(lambda: self.a.controls("tab-menu"), 3), f"no menu on {name}")


@contextmanager
def groups(suite: Suite, check: str, **config: Any) -> Iterator[Groups]:
    made = Groups(suite, check, **config)
    try:
        made.open(A_TABS, B_TABS)
        yield made
    finally:
        made.close()


def labels(controls: list[dict[str, Any]]) -> list[str]:
    return [str(control["label"]) for control in controls]


# ---------------------------------------------------------------- dragging


def gr1(suite: Suite) -> None:
    with groups(suite, "GR1") as d:
        shell, folder = d.pid("a2"), d.cwd("a2")

        def over() -> None:
            lit = wait(lambda: rigs_drawn(d.a, "side-head-drop"), 2)
            need((lit or {}).get("project") == "beta", f"the lit header is {lit}")
            need(rigs_drawn(d.a, "side-drop-line") is None, "a drop line beside the lit header")
            card = rigs_drawn(d.a, "side-drag")
            need((card or {}).get("allowed") is True, f"the card is {card}")

        d.carry("a2", d.on_header("beta"), over)
        d.is_listed({"alpha": ["a1"], "beta": ["b1", "b2", "a2"], "Other": ["o1"]})
        need(d.places() == {"a2": str(d.home / "beta")}, f"the server's places are {d.places()}")
        need((d.pid("a2"), d.cwd("a2")) == (shell, folder), "a2 has another shell or folder")


def gr2(suite: Suite) -> None:
    with groups(suite, "GR2") as d:
        def over() -> None:
            need(wait(lambda: rigs_drawn(d.a, "side-drop-line"), 2), "no drop line between beta's tabs")
            need(rigs_drawn(d.a, "side-head-drop") is None, "a header is lit too")

        d.carry("a2", d.middle(d.a, d.row("b2")["box"], 0.2), over)
        d.is_listed({"alpha": ["a1"], "beta": ["b1", "a2", "b2"], "Other": ["o1"]})


def gr3(suite: Suite) -> None:
    with groups(suite, "GR3") as d:
        d.fold(d.a, "beta", True)
        d.carry("a2", d.on_header("beta"))
        need(wait(lambda: d.rows(d.a, "alpha") == ["a1"], 5), f"alpha still has {d.rows(d.a, 'alpha')}")
        d.fold(d.a, "beta", False)
        d.is_listed({"alpha": ["a1"], "beta": ["b1", "b2", "a2"], "Other": ["o1"]})


def gr4(suite: Suite) -> None:
    with groups(suite, "GR4") as d:
        def over() -> None:
            lit = rigs_drawn(d.a, "side-head-drop") or rigs_drawn(d.a, "side-drop-line")
            need(lit is None, f"Other takes the tab: {lit}")
            card = rigs_drawn(d.a, "side-drag")
            need((card or {}).get("allowed") is False, f"over Other the card is {card}")

        d.carry("a2", d.on_header("Other"), over)
        d.is_listed(START)
        d.carry("a2", d.on_header("beta"), escape=True)
        d.is_listed(START)
        need(not d.places(), f"the server keeps {d.places()}")


def gr5(suite: Suite) -> None:
    with groups(suite, "GR5") as d:
        d.into_beta()
        row = d.row("a2")
        need(row["sub"] == "~/alpha", f"a2's second line is {row['sub']!r}")
        need(row["tooltip"] == "Works in ~/alpha, branch main", f"a2's tooltip is {row['tooltip']!r}")
        need("Works in" not in str(d.row("b1").get("tooltip")), f"b1's tooltip is {d.row('b1').get('tooltip')!r}")


# ---------------------------------------------------------------- groups


def gr6(suite: Suite) -> None:
    with groups(suite, "GR6") as d:
        need(rigs_drawn(d.a, "side-new-group") is None, "the place for a new group shows without a drag")
        d.into_new_group("a2", "Gate tools")
        need(wait(lambda: d.rows(d.a, "Gate tools") == ["a2"], 5), f"the side tabs are {d.listed()}")
        need(d.header(d.a, "Gate tools").get("own") is True, "the group is not marked as the user's own")
        need(d.header(d.a, "beta").get("own") is False, "beta is marked as the user's own")
        need(d.places() == {"a2": ":Gate tools"}, f"the server's places are {d.places()}")
        need(rigs_drawn(d.a, "side-new-group") is None, "the place for a new group stays after the drag")


def gr7(suite: Suite) -> None:
    with groups(suite, "GR7") as d:
        d.carry("a2", d.on_header("beta"), lambda: d.point(*d.middle(d.a, need(
            wait(lambda: rigs_drawn(d.a, "side-new-group"), 2), "no place for a new group")["box"])))
        need(wait(lambda: any(group.get("own") for group in d.a.side_groups()), 3), f"no group: {d.listed()}")
        d.named("Gate tools", "Escape")
        d.is_listed(START)
        need(not d.places(), f"the server keeps {d.places()}")


def gr8(suite: Suite) -> None:
    with groups(suite, "GR8") as d:
        d.into_new_group("a2", "Gate tools")
        need(wait(lambda: d.rows(d.a, "Gate tools") == ["a2"], 5), f"the side tabs are {d.listed()}")
        offered = labels(d.menu(d.a, "beta"))
        need(offered and not {RENAME, BREAK_UP} & set(offered), f"beta's menu is {offered}")
        d.key("Escape")
        offered = labels(d.menu(d.a, "Gate tools"))
        want = [RENAME, BREAK_UP, "Move group to new window", "Move group to window"]
        need(offered == want, f"the group's menu is {offered}")
        d.pick(d.a, "project-menu", RENAME)
        d.named("Tools")
        need(wait(lambda: d.rows(d.a, "Tools") == ["a2"], 5), f"renamed: {d.listed()}")
        need("Gate tools" not in d.headers(d.a), "the old name is still there")
        d.into_new_group("a1", "More")
        need(wait(lambda: d.rows(d.a, "More") == ["a1"], 5), f"a second group: {d.listed()}")
        d.menu(d.a, "More")
        d.pick(d.a, "project-menu", RENAME)
        d.named("Tools")
        says = "There is a group Tools already."
        need(wait(lambda: says in str((rigs_drawn(d.a, "notice") or {}).get("text")), 3), "no notice of the taken name")
        need(rigs_drawn(d.a, "group-name-field"), "the field closed on a taken name")
        need(d.places() == {"a2": ":Tools", "a1": ":More"}, f"the server's places are {d.places()}")
        d.named("beta")
        need(wait(lambda: d.places() == {"a2": ":Tools", "a1": ":beta"}, 5), f"the server's places are {d.places()}")
        need(wait(lambda: d.headers(d.a).count("beta") == 2, 5), f"the headers are {d.headers(d.a)}")


def gr9(suite: Suite) -> None:
    with groups(suite, "GR9") as d:
        d.into_new_group("a2", "Gate tools")
        need(wait(lambda: d.rows(d.a, "Gate tools") == ["a2"], 5), f"the side tabs are {d.listed()}")
        d.carry("b1", d.on_header("Gate tools"))
        need(wait(lambda: d.rows(d.a, "Gate tools") == ["a2", "b1"], 5), f"the side tabs are {d.listed()}")
        d.menu(d.a, "Gate tools")
        d.pick(d.a, "project-menu", BREAK_UP)
        at_home = {project: set(names) for project, names in START.items()}
        need(wait(lambda: {p: set(n) for p, n in d.listed().items()} == at_home, 5), f"broken up: {d.listed()}")
        need(not d.places(), f"the server keeps {d.places()}")
        d.into_new_group("a2", "Once")
        need(wait(lambda: d.rows(d.a, "Once") == ["a2"], 5), f"the side tabs are {d.listed()}")
        d.carry("a2", d.on_header("beta"))
        need(wait(lambda: "Once" not in d.headers(d.a), 5), f"the empty group stays: {d.listed()}")


# ---------------------------------------------------------------- menus, and what comes along


def gr10(suite: Suite) -> None:
    with groups(suite, "GR10") as d:
        offered = labels(d.tab_menu("a2"))
        need(MOVE in offered and BACK not in offered, f"a2's menu is {offered}")
        d.pick(d.a, "tab-menu", MOVE)
        need(wait(lambda: d.a.controls("move-to-project"), 3), "the list of projects does not open")
        listed = labels(d.a.controls("move-to-project"))
        need(listed == ["beta", NEW], f"the list is {listed}")
        d.pick(d.a, "move-to-project", "beta")
        d.is_listed({"alpha": ["a1"], "beta": ["b1", "b2", "a2"], "Other": ["o1"]})
        d.tab_menu("a2")
        d.pick(d.a, "tab-menu", BACK)
        need(wait(lambda: sorted(d.rows(d.a, "alpha")) == ["a1", "a2"], 5), f"put back: {d.listed()}")
        need(not d.places(), f"the server keeps {d.places()}")


def gr11(suite: Suite) -> None:
    with groups(suite, "GR11") as d:
        d.show(d.a, "a2")
        offered = d.palette(d.a, "Move tab")
        need(IN_PALETTE in offered and BACK_IN_PALETTE not in offered, f"the palette has {offered}")
        d.pick(d.a, "palette", IN_PALETTE)
        need(wait(lambda: d.a.controls("move-to-project"), 3), "the list of projects does not open")
        d.pick(d.a, "move-to-project", "beta")
        d.is_listed({"alpha": ["a1"], "beta": ["b1", "b2", "a2"], "Other": ["o1"]})
        d.show(d.a, "a2")
        need(BACK_IN_PALETTE in d.palette(d.a, "Move tab"), "the palette does not offer the way back")
        d.pick(d.a, "palette", BACK_IN_PALETTE)
        need(wait(lambda: sorted(d.rows(d.a, "alpha")) == ["a1", "a2"], 5), f"put back: {d.listed()}")


def gr12(suite: Suite) -> None:
    with groups(suite, "GR12") as d:
        d.into_beta()
        d.show(d.a, "a2")
        new = d.tab_by_key(d.a, str(d.home / "gamma"))
        d.tabs["new"] = new
        d.owner.call(3, "tab_rename", tab_id=new, name="new")
        need(wait(lambda: "new" in d.rows(d.a, "beta"), 5), f"the side tabs are {d.listed()}")
        need(d.places() == {"a2": str(d.home / "beta"), "new": str(d.home / "beta")}, f"the server's places: {d.places()}")


def gr13(suite: Suite) -> None:
    with groups(suite, "GR13") as d:
        d.into_beta()
        d.send("a2", f"cd {d.home / 'gamma'}\n")
        need(wait(lambda: d.cwd("a2") == str(d.home / "gamma"), 5), "setup: a2's shell goes to gamma")
        need(wait(lambda: d.row("a2")["sub"] == "~/gamma", 5), f"its second line is {d.row('a2')['sub']!r}")
        d.is_listed({"alpha": ["a1"], "beta": ["b1", "b2", "a2"], "Other": ["o1"]})


def gr14(suite: Suite) -> None:
    with groups(suite, "GR14") as d:
        d.into_beta()
        before = {window for window, _, _ in rigs.placement(d.owner)}
        d.menu(d.a, "beta")
        d.pick(d.a, "project-menu", moving.TO_NEW)
        want = {d.tabs[name] for name in ("b1", "b2", "a2")}

        def went() -> bool:
            return [set(tabs) for window, _, tabs in rigs.placement(d.owner) if window not in before] == [want]

        need(wait(went, 8), f"the windows are {rigs.placement(d.owner)}")
        d.is_listed({"alpha": ["a1"], "Other": ["o1"]})
        need(d.places() == {"a2": str(d.home / "beta")}, f"the server's places are {d.places()}")


# ---------------------------------------------------------------- the server


def gr15(suite: Suite) -> None:
    with groups(suite, "GR15", restore_layout=True, restore_save_seconds=5) as d:
        d.into_beta()
        d.into_new_group("a1", "Gate tools")
        want = {"beta": ["b1", "b2", "a2"], "Gate tools": ["a1"], "Other": ["o1"]}
        need(wait(lambda: d.listed() == want, 5), f"the side tabs are {d.listed()}")
        for how, more in (("keeps the shells", ()), ("ends them", ("--end-shells",))):
            done = subprocess.run([str(suite.cli), "server", "restart", *more, "--socket", str(d.rig.sock)],
                                  env=d.rig.env, capture_output=True, text=True, timeout=30, check=False)
            need(done.returncode == 0, f"the restart that {how}: {done.stdout}{done.stderr}")
            time.sleep(2)
            now = wait(lambda: d.listed() == want, 15)
            need(now, f"after the restart that {how} the side tabs are {d.listed()}, want {want}")


def gr16(suite: Suite) -> None:
    with groups(suite, "GR16") as d:
        d.owner.call(3, "tab_place", tab_id=d.tabs["a2"], place=str(d.home / "beta"))
        view = d.owner.call(3, "workspace_get")
        bare = [{key: value for key, value in group.items() if key != "place"} for group in view["groups"]]
        d.owner.call(3, "workspace_set", revision=view["revision"], groups=bare, active=view["active"])
        need(d.places() == {"a2": str(d.home / "beta")}, f"the server's places are {d.places()}")


def gr17(suite: Suite) -> None:
    with groups(suite, "GR17") as d:
        d.owner.call(3, "tab_place", tab_id=d.tabs["a2"], place=":Kept")
        for place in ("beta", "", ":", ":a\nb", "/a\x1b[31m"):
            reply = d.owner.exchange(3, "tab_place", tab_id=d.tabs["a2"], place=place)
            need(reply.get("ok") is not True, f"tab_place takes {place!r}: {reply}")
        agent = RawConn(d.rig.sock)
        try:
            reply = agent.exchange(3, "tab_place", tab_id=d.tabs["a2"], place=":Agent")
            need(reply.get("ok") is not True, f"a connection without the owner's key moves a tab: {reply}")
        finally:
            agent.close()
        need(d.places() == {"a2": ":Kept"}, f"the server's places are {d.places()}")


def gr18(suite: Suite) -> None:
    old = suite.old_server
    if old is None:
        raise SkipCheck("no --old-server (a boltty-server from before 2.11.0)")
    d = Groups(suite, "GR18")
    try:
        rig = d.rig
        rig.procs.append(subprocess.Popen([str(old), "--config", str(rig.config_path), "--socket", str(rig.sock)],
                                          env=rig.env, cwd=str(rig.home), stdout=subprocess.DEVNULL,
                                          stderr=(rig.work / "server.err").open("wb")))
        need(wait(lambda: Path(f"{rig.sock}.owner").exists(), 10), "setup: the older server starts")
        d.open(A_TABS, B_TABS)
        told = d.owner.call(3, "hello")["capabilities"]
        need("tab_place" not in told, f"setup: --old-server knows tab_place: {told}")
        item = next((c for c in d.tab_menu("a2") if c["label"] == MOVE), None)
        need(item is not None and item.get("enabled") is False, f"{MOVE!r} is {item}")
        d.key("Escape")
        need(IN_PALETTE not in d.palette(d.a, "Move tab"), "the palette offers the move")
        d.key("Escape")

        def over() -> None:
            shown = [name for name in ("side-new-group", "side-head-drop", "side-drop-line") if rigs_drawn(d.a, name)]
            need(not shown, f"the drag shows {shown}")

        d.carry("a2", d.on_header("beta"), over)
        d.is_listed(START)
    finally:
        d.close()


def gr19(suite: Suite) -> None:
    for restore in (True, False):
        with groups(suite, f"GR19-{restore}", restore_layout=restore, restore_save_seconds=5) as d:
            wait(lambda: False, 6)
            done = subprocess.run([str(suite.cli), "server", "restart", "--end-shells", "--socket", str(d.rig.sock)],
                                  env=d.rig.env, capture_output=True, text=True, timeout=30, check=False)
            need(done.returncode == 0, f"the restart: {done.stdout}{done.stderr}")
            want = [START, {"gamma": ["g1"]}] if restore else None

            def own(want: list[dict[str, list[str]]] | None = want) -> bool:
                now = [d.listed(d.a), d.listed(d.b)]
                return now == want if want else [sum(map(len, shown.values())) for shown in now] == [1, 1]

            time.sleep(3)
            need(wait(own, 12), f"restore {restore}: the windows show {d.listed(d.a)} and {d.listed(d.b)}")
            mark = d.home / "typed"
            d.focus(d.a)
            pane = need(wait(lambda: rigs_drawn(d.a, "pane"), 3), "no pane in A")
            d.click(d.a, [pane["box"][0], pane["box"][1], pane["box"][2], pane["box"][3] // 2])
            d.type(f"echo here > {mark}")
            d.key("Return")
            need(wait(mark.exists, 5), f"restore {restore}: a command typed in A did not run")


CHECKS: dict[str, tuple[str, Callable[[Suite], None]]] = {
    "GR1": ("on-header", gr1),
    "GR2": ("between", gr2),
    "GR3": ("folded", gr3),
    "GR4": ("no-place", gr4),
    "GR5": ("says-where", gr5),
    "GR6": ("new-group", gr6),
    "GR7": ("esc", gr7),
    "GR8": ("rename", gr8),
    "GR9": ("break-up", gr9),
    "GR10": ("menu", gr10),
    "GR11": ("palette", gr11),
    "GR12": ("opens", gr12),
    "GR13": ("cd", gr13),
    "GR14": ("window", gr14),
    "GR15": ("restart", gr15),
    "GR16": ("older-window", gr16),
    "GR17": ("refuses", gr17),
    "GR18": ("old-server", gr18),
    "GR19": ("own-tabs", gr19),
}
PARTS = {"1": range(1, 6), "2": range(6, 10), "3": range(10, 15), "4": range(15, 20)}


def main() -> int:
    if "--x11" in sys.argv:
        sys.argv.remove("--x11")
        rigs.PLATFORM = "x11"
    parser = make_parser("Gate for tabs in the project the user chose", tuple(CHECKS))
    parser.add_argument("--part", choices=tuple(PARTS), help="only this part's checks")
    args = parser.parse_args()
    if args.part:
        args.only = ",".join(name for name in args.only.split(",") if int(name[2:]) in PARTS[args.part])
    if args.fault and args.fault not in FAULTS:
        print(f"FAIL: unknown fault {args.fault!r}; the faults are {', '.join(FAULTS)}", flush=True)
        return 1
    moving.use_size()
    names = {name: title for name, (title, _) in CHECKS.items()}
    suite = Suite("gate-groups", "BOLTTY_GROUPS_WORK", tuple(CHECKS), names, FAULTS, args)
    suite.exact_faults = True
    for name in suite.selected:
        started = time.monotonic()
        suite.run_check(name, lambda check=CHECKS[name][1]: check(suite))
        print(f"     {name} took {time.monotonic() - started:.1f} s", flush=True)
    return suite.finish()


if __name__ == "__main__":
    sys.exit(main())
