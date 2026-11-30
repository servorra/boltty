"""The hierarchy lines' drawing model and the pixel checks both hierarchy gates share.

The model is the approved mockup's drawLines (mockups/side-tabs-hierarchy.html,
Marc, 2026-11-29), worked in logical px and turned into device px by the window's scale:

  a node's anchor is the element a guide starts under or a line ends at (the project header's chevron, a tab's icon,
  a pane's small icon, a folder's chevron, a file's name); its mid is row top + min(row height, 48) / 2.
  guide   under each parent with children: x = floor(anchor centre) + 0.5, from anchor bottom + 1 down to the last
          child's mid - 8.
  turn    for each child: an 8 px quarter circle from (x, mid - 8) to (x + 8, mid) (centre (x + 8, mid - 8)), then a
          straight leg at mid to end = child anchor left - (3 for a folder in Git graph, 2 for a folder otherwise, 5
          for a file or a plain tab), at least x + 8.
  colour  Git graph: by the parent's level, the theme's ANSI 4, 5, 6, 3 (blue, magenta, cyan, yellow), then again,
          width 1.5, opacity .78; dots of radius 2 at (x, anchor bottom + 3.5) where a guide starts and 2.5 at
          (end, mid) for a folder child. Quiet: the theme's foreground, width 1, opacity .18 dark and .30 light.
          Trace: as Quiet at .14 dark and .24 light, and the route from the top to the current node (each guide from
          its start to the turn into the next node down the route, the turn and the leg) width 1.5, opacity .9, in
          ANSI 12 (dark) or ANSI 4 (light), with a 2.5 dot at the route's end. Cards and Off draw no line.

Node records (RECORD.md, hierarchy lines): one landmark per drawn node, in list order, with the fields "id",
"parent" (null for a top node), "level", "folder" (bool), "anchor" ([x, y, w, h]) and "row" ([x, y, w, h]), device px.

Pixel expectations at scale 1, where an anchor centre falls on a half pixel by construction: a guide's column
floor(x) is fully covered (1.5 px wide guides also reach a quarter into each neighbour); a leg centred on a whole
row (row heights are even) covers the two pixel rows mid - 1 and mid by .75 (width 1.5) or .5 (width 1). A pixel
under a line of colour c at opacity a and coverage k over the background bg reads bg + a k (c - bg), each channel.
"""

import json
import math
from dataclasses import dataclass
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
SIDE_STYLES = ["graph", "quiet", "trace", "cards", "off"]
FILES_STYLES = ["graph", "quiet", "trace", "off"]
SIDE_STYLE_LABELS = ["Git graph", "Quiet", "Trace", "Cards", "Off"]
FILES_STYLE_LABELS = ["Git graph", "Quiet", "Trace", "Off"]
LEVEL_ANSI = (4, 5, 6, 3)
OPACITY = {
    "graph": {"dark": 0.78, "light": 0.78},
    "quiet": {"dark": 0.18, "light": 0.30},
    "trace": {"dark": 0.14, "light": 0.24},
}
WIDTH = {"graph": 1.5, "quiet": 1.0, "trace": 1.0}
ROUTE_ANSI = {"dark": 12, "light": 4}
ROUTE_OPACITY, ROUTE_WIDTH = 0.9, 1.5
TURN = 8.0


def rgb(text):
    text = text.lstrip("#")
    return tuple(int(text[i : i + 2], 16) for i in (0, 2, 4))


@dataclass
class Theme:
    mode: str
    foreground: tuple
    ansi: list

    def level(self, level):
        return self.ansi[LEVEL_ANSI[level % 4]]

    def route(self):
        return self.ansi[ROUTE_ANSI[self.mode]]


def graphite(mode):
    """The Graphite theme file's colours (assets/themes/graphite-<mode>.json), read straight from the file."""
    data = json.loads(
        (REPO / f"assets/themes/graphite-{mode}.json").read_text(encoding="utf-8")
    )
    return Theme(
        mode, rgb(data["colors"]["foreground"]), [rgb(c) for c in data["ansi"]]
    )


@dataclass
class Node:
    id: str
    parent: str
    level: int
    folder: bool
    anchor: list
    row: list
    line: dict  # the whole landmark line, for the gate's own fields (kind, project, tab, pane, path)


def nodes_from(lines):
    """{id: Node} in list order from {index: landmark line}, leaving out nodes written absent (box [0,0,0,0], or no
    anchor or row)."""
    found = {}
    for index in sorted(lines):
        line = lines[index]
        anchor, row = line.get("anchor"), line.get("row")
        if not anchor or not row or line.get("box") == [0, 0, 0, 0] or row[2] == 0:
            continue
        parent = line.get("parent")
        found[str(line.get("id"))] = Node(
            str(line.get("id")),
            None if parent is None else str(parent),
            int(line.get("level", 0)),
            bool(line.get("folder")),
            anchor,
            row,
            line,
        )
    return found


@dataclass
class Guide:
    parent: str
    level: int
    x: float  # logical px, on a half pixel
    y0: float
    y1: float


@dataclass
class Leg:
    node: str
    parent: str
    level: int
    x: float  # the guide's x: the turn starts here
    mid: float
    end: float
    folder: bool


def model(nodes, style, scale):
    """The guides and legs drawLines draws for `nodes` in `style`, in logical px."""
    s = scale
    guides, legs = {}, []
    for node in nodes.values():
        parent = nodes.get(node.parent) if node.parent is not None else None
        if parent is None:
            continue
        ax, ay, aw, ah = (v / s for v in parent.anchor)
        x = math.floor(ax + aw / 2) + 0.5
        _rx, ry, _rw, rh = (v / s for v in node.row)
        mid = ry + min(rh, 48) / 2
        cut = (3 if style == "graph" else 2) if node.folder else 5
        end = max(node.anchor[0] / s - cut, x + TURN)
        if parent.id not in guides:
            guides[parent.id] = Guide(
                parent.id, parent.level, x, ay + ah + 1, mid - TURN
            )
        guides[parent.id].y1 = mid - TURN
        legs.append(Leg(node.id, parent.id, parent.level, x, mid, end, node.folder))
    return list(guides.values()), legs


def route(nodes, guides, legs, current):
    """The guides (with their route end y) and legs on the way from the top to `current`; empty when it is no node or
    a top node."""
    by_guide = {g.parent: g for g in guides}
    by_leg = {leg.node: leg for leg in legs}
    on_guides, on_legs = [], []
    node = nodes.get(current)
    while node is not None and node.parent is not None and node.parent in nodes:
        leg = by_leg[node.id]
        on_guides.append((by_guide[node.parent], leg.mid - TURN))
        on_legs.append(leg)
        node = nodes.get(node.parent)
    return on_guides, on_legs


# ---------------------------------------------------------------- reading pixels


def mix(bg, c, a):
    return tuple(b + a * (cc - b) for b, cc in zip(bg, c))


def near(pixel, want, tolerance):
    return all(abs(int(p) - w) <= tolerance for p, w in zip(pixel, want))


def ink(pixel, bg, full):
    """How far `pixel` is from bg towards `full`, along the channel where they differ most (0 none, 1 full)."""
    channel = max(range(3), key=lambda i: abs(full[i] - bg[i]))
    span = full[channel] - bg[channel]
    return 0.0 if span == 0 else (int(pixel[channel]) - bg[channel]) / span


def at(image, x, y):
    return tuple(int(v) for v in image[int(y), int(x)])


def describe(pixel):
    return "#{:02x}{:02x}{:02x}".format(*tuple(pixel))


class Look:
    """Checks one screenshot (device px) against the model; every check appends its problem to `problems`."""

    def __init__(self, image, theme, style, scale, problems, label):
        self.image, self.theme, self.style, self.s = image, theme, style, scale
        self.problems, self.label = problems, label

    def colour(self, level):
        return (
            self.theme.level(level) if self.style == "graph" else self.theme.foreground
        )

    def opacity(self):
        return OPACITY[self.style][self.theme.mode]

    def bg_beside(self, x, y):
        """The background beside a guide pixel: 3 device px to its left, or to its right when that differs less from
        the pixel 3 px further out."""
        left, right = (
            at(self.image, x - 3 * self.s, y),
            at(self.image, x + 3 * self.s, y),
        )
        return (
            left if near(left, right, 4) else min((left, right), key=lambda p: sum(p))
        )

    def guide(self, g, tolerance=10):
        """The guide's middle: column floor(x) fully covered at scale 1 (at scale 2 the two columns 2 floor(x) and
        2 floor(x) + 1)."""
        y = (
            round((g.y0 + 2 * TURN + g.y1) / 2 * self.s)
            if g.y1 - g.y0 > 3 * TURN
            else round((g.y0 + g.y1) / 2 * self.s)
        )
        columns = (
            [math.floor(g.x)]
            if self.s == 1
            else [round(2 * math.floor(g.x)), round(2 * math.floor(g.x)) + 1]
        )
        for column in columns:
            bg = self.bg_beside(column, y)
            want = mix(bg, self.colour(g.level), self.opacity())
            got = at(self.image, column, y)
            if not near(got, want, tolerance):
                self.problems.append(
                    f"{self.label}: guide under {g.parent} at ({column}, {y}) is {describe(got)}, want "
                    f"{describe(tuple(round(v) for v in want))} ±{tolerance} ({self.style} level {g.level} over "
                    f"{describe(bg)})"
                )

    def leg(self, leg, tolerance=12):
        """The leg's two pixel rows mid - 1 and mid, halfway along its straight part (legs shorter than 4 px skip)."""
        if leg.end - (leg.x + TURN) < 4 or self.s != 1:
            return
        x = math.floor((leg.x + TURN + leg.end) / 2)
        cover = 0.75 if WIDTH[self.style] == 1.5 else 0.5
        bg = at(self.image, x, leg.mid - 4)
        want = mix(bg, self.colour(leg.level), self.opacity() * cover)
        for y in (leg.mid - 1, leg.mid):
            got = at(self.image, x, y)
            if not near(got, want, tolerance):
                self.problems.append(
                    f"{self.label}: leg into {leg.node} at ({x}, {y:g}) is {describe(got)}, want "
                    f"{describe(tuple(round(v) for v in want))} ±{tolerance}"
                )

    def turn(self, leg):
        """The turn's 45 degree point (x + 8 - 8/√2, mid - 8 + 8/√2) holds at least .35 of the line's ink: an
        8 px quarter circle, not a sharper or rounder one."""
        if self.s != 1:
            return
        px, py = (
            leg.x + TURN - TURN / math.sqrt(2),
            leg.mid - TURN + TURN / math.sqrt(2),
        )
        bg = at(self.image, leg.x + TURN + 2, leg.mid - TURN)
        full = mix(bg, self.colour(leg.level), self.opacity())
        got = at(self.image, math.floor(px), math.floor(py))
        if ink(got, bg, full) < 0.35:
            self.problems.append(
                f"{self.label}: the turn into {leg.node} has no ink at its 45 degree point ({math.floor(px)}, "
                f"{math.floor(py)}): {describe(got)} (an 8 px quarter circle passes there)"
            )

    def start_dot(self, g):
        """Git graph: a 2 px dot at (x, anchor bottom + 3.5): its centre row has 3 to 5 columns of at least half ink."""
        y = math.floor(g.y0 + 2.5)
        x = math.floor(g.x)
        bg = self.bg_beside(x, y)
        full = mix(bg, self.colour(g.level), self.opacity())
        width = sum(
            1 for dx in range(-4, 5) if ink(at(self.image, x + dx, y), bg, full) >= 0.5
        )
        if not 3 <= width <= 5:
            self.problems.append(
                f"{self.label}: the dot where the guide under {g.parent} starts is {width} px wide at y {y}, want 3-5 "
                f"(radius 2)"
            )

    def folder_dot(self, leg):
        """Git graph: a 2.5 px dot at (end, mid) of a folder child: column floor(end) has 4 to 6 rows of at least
        half ink."""
        x = math.floor(leg.end)
        bg = at(self.image, x, leg.mid - 6)
        full = mix(bg, self.colour(leg.level), self.opacity())
        height = sum(
            1
            for dy in range(-5, 5)
            if ink(at(self.image, x, leg.mid + dy), bg, full) >= 0.5
        )
        if not 4 <= height <= 6:
            self.problems.append(
                f"{self.label}: the dot where the line meets {leg.node} is {height} px high at x {x}, want 4-6 "
                f"(radius 2.5)"
            )

    def none(self, guides, legs, tolerance=4):
        """No line: every guide middle and leg middle is the background beside it."""
        for g in guides:
            y = round((g.y0 + g.y1) / 2 * self.s)
            x = math.floor(g.x * self.s)
            bg = self.bg_beside(x, y)
            got = at(self.image, x, y)
            if not near(got, bg, tolerance):
                self.problems.append(
                    f"{self.label}: a line under {g.parent} at ({x}, {y}): {describe(got)} over {describe(bg)}"
                )
        for leg in legs:
            if leg.end - (leg.x + TURN) < 4:
                continue
            x, y = (
                math.floor((leg.x + TURN + leg.end) / 2 * self.s),
                round(leg.mid * self.s),
            )
            bg = at(self.image, x, y - 4 * self.s)
            got = at(self.image, x, y)
            if not near(got, bg, tolerance):
                self.problems.append(
                    f"{self.label}: a line into {leg.node} at ({x}, {y}): {describe(got)} over {describe(bg)}"
                )

    def route(self, on_guides, on_legs, off_legs, tolerance=14):
        """Trace: the route's guide parts and legs in the route colour over the quiet base, the end dot, and the
        other legs in the base colour only."""
        base_a = self.opacity()
        route_c = self.theme.route()
        for g, y_end in on_guides:
            y = (
                math.floor((g.y0 + 2 * TURN + y_end) / 2)
                if y_end - g.y0 > 3 * TURN
                else math.floor((g.y0 + y_end) / 2)
            )
            x = math.floor(g.x)
            bg = self.bg_beside(x, y)
            want = mix(mix(bg, self.theme.foreground, base_a), route_c, ROUTE_OPACITY)
            got = at(self.image, x, y)
            if not near(got, want, tolerance):
                self.problems.append(
                    f"{self.label}: the route on the guide under {g.parent} at ({x}, {y}) is {describe(got)}, want "
                    f"{describe(tuple(round(v) for v in want))} ±{tolerance}"
                )
        for leg in on_legs:
            if leg.end - (leg.x + TURN) < 4:
                continue
            x = math.floor((leg.x + TURN + leg.end) / 2)
            bg = at(self.image, x, leg.mid - 4)
            want = mix(
                mix(bg, self.theme.foreground, base_a * 0.5),
                route_c,
                ROUTE_OPACITY * 0.75,
            )
            got = at(self.image, x, leg.mid)
            if not near(got, want, tolerance):
                self.problems.append(
                    f"{self.label}: the route's leg into {leg.node} at ({x}, {leg.mid:g}) is {describe(got)}, want "
                    f"{describe(tuple(round(v) for v in want))} ±{tolerance}"
                )
        if on_legs:
            end = on_legs[0]
            x = math.floor(end.end)
            bg = at(self.image, x, end.mid - 6)
            full = mix(bg, route_c, ROUTE_OPACITY)
            height = sum(
                1
                for dy in range(-5, 5)
                if ink(at(self.image, x, end.mid + dy), bg, full) >= 0.5
            )
            if not 4 <= height <= 6:
                self.problems.append(
                    f"{self.label}: the route's end dot at {end.node} is {height} px high at x {x}, want 4-6 (radius 2.5)"
                )
        for leg in off_legs:
            if leg.end - (leg.x + TURN) < 4:
                continue
            x = math.floor((leg.x + TURN + leg.end) / 2)
            bg = at(self.image, x, leg.mid - 4)
            want = mix(bg, self.theme.foreground, base_a * 0.5)
            got = at(self.image, x, leg.mid)
            if not near(got, want, 8):
                self.problems.append(
                    f"{self.label}: the leg into {leg.node}, off the route, is {describe(got)}, want the base "
                    f"{describe(tuple(round(v) for v in want))} ±8"
                )

    def chromatic(self, box, bg):
        """How many pixels in `box` read as a Git graph or route line over bg (within 12 of any level colour or the
        route colour at its opacity)."""
        x, y, w, h = box
        wants = [
            mix(bg, self.theme.level(level), OPACITY["graph"][self.theme.mode])
            for level in range(4)
        ]
        wants.append(mix(bg, self.theme.route(), ROUTE_OPACITY))
        count = 0
        for yy in range(int(y), int(y + h)):
            for xx in range(int(x), int(x + w)):
                pixel = at(self.image, xx, yy)
                if any(near(pixel, want, 12) for want in wants):
                    count += 1
        return count


def draw(image, guides, legs, nodes, theme, style, current=None):
    """Checks a whole drawing in `style` at scale 1 and returns its problems (the Look methods, each once per part)."""
    problems = []
    look = Look(image, theme, style, 1, problems, style)
    if style in ("cards", "off"):
        look.none(guides, legs)
        return problems
    if style != "trace":
        # Trace's guides and turns are partly route and partly base, so it is judged by the route check below.
        for g in guides:
            look.guide(g)
            if style == "graph":
                look.start_dot(g)
        for leg in legs:
            look.leg(leg)
            look.turn(leg)
            if style == "graph" and leg.folder:
                look.folder_dot(leg)
    else:
        on_guides, on_legs = route(nodes, guides, legs, current)
        on = {leg.node for leg in on_legs}
        look.route(on_guides, on_legs, [leg for leg in legs if leg.node not in on])
    return problems
