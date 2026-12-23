//! The hierarchy lines of a list drawn as a tree (the tools panel's Files tree and the side tabs), after the approved
//! mockup's drawing: a guide runs down under each open parent and turns with an 8 px quarter circle into each child.
//!
//! The list measures its own rows: each row hands two [`Slot`]s to [`measure`] children, one around the row and one
//! around its anchor (the element a guide starts under or a line ends at), and [`lines`] is the list's last child, so
//! the slots are filled when it paints. Lines, turns and dots of one colour are merged into one filled shape (the
//! non-zero fill rule), so where they meet they are drawn once, never darker. The lines take no clicks; a state is
//! always also a badge and a word, so nothing depends on a line's colour.

use std::{
    cell::Cell,
    f32::consts::{FRAC_PI_2, PI},
    rc::Rc,
};

use boltty_state::config::LineStyle;
use boltty_state::themes::{Appearance, Color, Theme};
use gpui::{
    AnyElement, Bounds, FillOptions, FillRule, IntoElement, ParentElement, PathBuilder, PathStyle,
    Pixels, Point, Styled, Window, canvas, div, point, px,
};
use serde_json::{Map, Value, json};

use crate::{
    control_look::paint,
    control_record::{ControlRecord, device_box_of},
    tokens as t,
};

/// Where an element was drawn in the frame being painted, in the window's logical pixels.
pub type Slot = Rc<Cell<Option<Bounds<Pixels>>>>;

/// A measuring child: placed absolute and full size inside an element, it leaves that element's bounds in `slot`
/// while the frame is laid out.
pub fn measure(slot: Slot) -> AnyElement {
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .child(canvas(move |bounds, _, _| slot.set(Some(bounds)), |_, (), _, _| {}).size_full())
        .into_any_element()
}

/// The theme's colours the lines use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Colours {
    /// Git graph's colour for each level, round and round: the theme's ANSI blue, magenta, cyan and yellow.
    level: [Color; 4],
    foreground: Color,
    /// Trace's route: the theme's bright blue in a dark theme, its blue in a light one.
    route: Color,
    dark: bool,
}

impl Colours {
    pub fn of(theme: &Theme) -> Self {
        let dark = theme.appearance == Appearance::Dark;
        Colours {
            level: [4, 5, 6, 3].map(|place| theme.ansi[place]),
            foreground: theme.colors.foreground,
            route: theme.ansi[if dark { 12 } else { 4 }],
            dark,
        }
    }

    /// Trace's route colour, which the side tabs' drop line takes too.
    pub fn route(&self) -> Color {
        self.route
    }
}

/// What the window draws lines with: both lists' styles and the theme's colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Looks {
    pub side_tabs: LineStyle,
    pub files_tree: LineStyle,
    pub colours: Colours,
}

/// One row of a drawn list.
pub struct Node {
    /// The index of the parent's node in the same list; None at the top.
    pub parent: Option<usize>,
    /// The depth, 0 at the top: Git graph colours a line by its parent's.
    pub level: usize,
    /// A folder, a project or a split tab: its line stops short of its anchor, and in Git graph ends in a dot.
    pub branch: bool,
    /// The row's box.
    pub row: Slot,
    /// The element a guide starts under or a line ends at.
    pub anchor: Slot,
    /// The node's own fields for its landmark line, beside `parent`, `level`, `folder`, `anchor` and `row`.
    pub fields: Map<String, Value>,
}

/// Planted faults of the drawing, for the gates.
#[derive(Clone, Copy, Debug, Default)]
pub struct Faults {
    /// A line runs on under its child's name.
    pub under_anchor: bool,
    /// Git graph colours each line by its child's level.
    pub colour_off_by_level: bool,
    /// Trace's route runs on past the folder that hides the current row.
    pub route_past_closed: bool,
    pub full_opacity: bool,
    /// A guide on a whole pixel, not half way between two.
    pub guide_whole_pixel: bool,
    /// Turns of radius 4.
    pub turn_radius_4: bool,
}

impl Faults {
    /// The turn's radius.
    fn turn(self) -> f32 {
        if self.turn_radius_4 {
            t::TREE_LINE_TURN / 2.0
        } else if t::corners().faults == crate::control_record::Faults::CornerScalesTreeLines {
            // The planted fault: the turns follow the corner step, which they never should.
            t::radius_now(t::TREE_LINE_TURN)
        } else {
            t::TREE_LINE_TURN
        }
    }
}

/// What [`lines`] draws.
pub struct Lines {
    pub nodes: Vec<Node>,
    pub style: LineStyle,
    /// The node Trace draws its route to: the current row, or the closed folder that hides it.
    pub current: Option<usize>,
    /// The current row is not among the nodes: `current` is the folder that hides it.
    pub current_hidden: bool,
    pub colours: Colours,
    /// The landmark each node is recorded as, one line per node in list order.
    pub landmark: &'static str,
    /// The starting landmark index for the first node in this list (0 for a whole list, or the section's offset).
    pub index_offset: u32,
    pub record: ControlRecord,
    pub faults: Faults,
}

/// The lines layer: an absolute element of the list's size, to be its last child. It draws the lines and records
/// each node's row and anchor boxes.
pub fn lines(drawn: Lines) -> AnyElement {
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .child(
            canvas(
                |_, _, _| (),
                move |_, (), window, _| paint_lines(&drawn, window),
            )
            .size_full(),
        )
        .into_any_element()
}

/// A node's boxes as plain numbers, in logical pixels.
#[derive(Clone, Copy)]
struct Placed {
    anchor_left: f32,
    anchor_centre: f32,
    anchor_bottom: f32,
    mid: f32,
}

/// The line into one child: down its parent's guide at `x`, a quarter circle, then level at `mid` to `end`.
#[derive(Clone, Copy)]
struct Leg {
    child: usize,
    parent: usize,
    x: f32,
    mid: f32,
    end: f32,
}

type Polygon = Vec<(f32, f32)>;

fn paint_lines(drawn: &Lines, window: &mut Window) {
    let scale = window.scale_factor();
    let recording = drawn.record.enabled();
    let placed: Vec<Option<Placed>> = drawn
        .nodes
        .iter()
        .enumerate()
        .map(|(index, node)| {
            let (row, anchor) = (node.row.get()?, node.anchor.get()?);
            if recording {
                let mut fields = node.fields.clone();
                let parent = node.parent.and_then(|parent| drawn.nodes.get(parent));
                fields.insert(
                    "parent".into(),
                    parent
                        .and_then(|parent| parent.fields.get("id").cloned())
                        .unwrap_or(Value::Null),
                );
                fields.insert("level".into(), json!(node.level));
                fields.insert("folder".into(), json!(node.branch));
                fields.insert("anchor".into(), json!(device_box_of(anchor, scale)));
                fields.insert("row".into(), json!(device_box_of(row, scale)));
                drawn.record.measured_landmark(
                    drawn.landmark,
                    drawn.index_offset + index as u32,
                    row,
                    scale,
                    fields,
                );
            }
            let height = f32::from(row.size.height);
            Some(Placed {
                anchor_left: f32::from(anchor.origin.x),
                anchor_centre: f32::from(anchor.origin.x) + f32::from(anchor.size.width) / 2.0,
                anchor_bottom: f32::from(anchor.origin.y) + f32::from(anchor.size.height),
                mid: f32::from(row.origin.y) + height.min(t::TREE_LINE_ROW_REACH) / 2.0,
            })
        })
        .collect();
    let style = drawn.style;
    if matches!(style, LineStyle::Cards | LineStyle::Off) {
        return;
    }
    let graph = style == LineStyle::Graph;
    let legs: Vec<Leg> = drawn
        .nodes
        .iter()
        .enumerate()
        .filter_map(|(child, node)| {
            let parent = node.parent?;
            let (of_parent, own) = (placed.get(parent).copied()??, placed.get(child).copied()??);
            // The guide's centre sits on half a pixel, so a 1 px line covers one column of pixels.
            let half = if drawn.faults.guide_whole_pixel {
                0.0
            } else {
                0.5
            };
            let x = of_parent.anchor_centre.floor() + half;
            let short = if drawn.faults.under_anchor {
                -t::TREE_LINE_UNDER_ANCHOR
            } else if !node.branch {
                t::TREE_LINE_LEAF_GAP
            } else if graph {
                t::TREE_LINE_BRANCH_GAP_GRAPH
            } else {
                t::TREE_LINE_BRANCH_GAP
            };
            Some(Leg {
                child,
                parent,
                x,
                mid: own.mid,
                end: (own.anchor_left - short).max(x + drawn.faults.turn()),
            })
        })
        .collect();
    // Each parent's guide: from just under its anchor down to where the turn into its last child starts.
    let radius = drawn.faults.turn();
    let guide_top = |parent: usize| {
        placed
            .get(parent)
            .copied()
            .flatten()
            .map(|p| p.anchor_bottom + 1.0)
    };
    let width = if graph {
        t::TREE_LINE_GRAPH_WIDTH
    } else {
        t::TREE_LINE_WIDTH
    };
    // Git graph merges each level's shapes apart, to colour them; the other styles have one colour.
    let mut shapes: [Vec<Polygon>; 4] = Default::default();
    let mut parents: Vec<usize> = legs.iter().map(|leg| leg.parent).collect();
    parents.sort_unstable();
    parents.dedup();
    let colour_of = |parent: usize| {
        let level = drawn.nodes.get(parent).map_or(0, |node| node.level);
        match (graph, drawn.faults.colour_off_by_level) {
            (false, _) => 0,
            (true, false) => level % 4,
            (true, true) => (level + 1) % 4,
        }
    };
    for &parent in &parents {
        let Some(top) = guide_top(parent) else {
            continue;
        };
        let Some(last) = legs.iter().rfind(|leg| leg.parent == parent) else {
            continue;
        };
        let group = &mut shapes[colour_of(parent)];
        group.push(rectangle(
            last.x - width / 2.0,
            top,
            last.x + width / 2.0,
            last.mid - radius,
        ));
        if graph {
            group.push(disc(
                last.x,
                top + t::TREE_LINE_START_DOT_DROP,
                t::TREE_LINE_START_DOT,
            ));
        }
    }
    for leg in &legs {
        let group = &mut shapes[colour_of(leg.parent)];
        group.push(turn_and_leg(leg, width, radius));
        if graph && drawn.nodes.get(leg.child).is_some_and(|node| node.branch) {
            group.push(disc(leg.end, leg.mid, t::TREE_LINE_BRANCH_DOT));
        }
    }
    let colours = &drawn.colours;
    let opacity = if drawn.faults.full_opacity {
        1.0
    } else {
        match (style, colours.dark) {
            (LineStyle::Graph, _) => t::TREE_LINE_GRAPH_OPACITY,
            (LineStyle::Trace, true) => t::TREE_LINE_TRACE_OPACITY_DARK,
            (LineStyle::Trace, false) => t::TREE_LINE_TRACE_OPACITY_LIGHT,
            (_, true) => t::TREE_LINE_QUIET_OPACITY_DARK,
            (_, false) => t::TREE_LINE_QUIET_OPACITY_LIGHT,
        }
    };
    for (place, group) in shapes.iter().enumerate() {
        let colour = if graph {
            colours.level[place]
        } else {
            colours.foreground
        };
        fill(group, colour, opacity, window);
    }
    if style == LineStyle::Trace {
        let route = route(drawn, &legs, &guide_top);
        fill(&route, colours.route, t::TREE_LINE_ROUTE_OPACITY, window);
    }
}

/// Trace's route, from the top down to the current node: each guide on the way from its top to the turn into the
/// next node, that turn and leg, and a dot at the route's end.
fn route(drawn: &Lines, legs: &[Leg], guide_top: &dyn Fn(usize) -> Option<f32>) -> Vec<Polygon> {
    let width = t::TREE_LINE_ROUTE_WIDTH;
    let mut shapes = Vec::new();
    let mut node = drawn.current;
    let mut end = None;
    while let Some(leg) = node.and_then(|child| legs.iter().find(|leg| leg.child == child)) {
        if let Some(top) = guide_top(leg.parent) {
            shapes.push(rectangle(
                leg.x - width / 2.0,
                top,
                leg.x + width / 2.0,
                leg.mid - drawn.faults.turn(),
            ));
        }
        shapes.push(turn_and_leg(leg, width, drawn.faults.turn()));
        end.get_or_insert(*leg);
        node = Some(leg.parent);
    }
    if let Some(end) = end {
        shapes.push(disc(end.end, end.mid, t::TREE_LINE_BRANCH_DOT));
        if drawn.faults.route_past_closed && drawn.current_hidden {
            shapes.push(rectangle(
                end.x - width / 2.0,
                end.mid,
                end.x + width / 2.0,
                end.mid + 4.0 * t::ROW_HEIGHT,
            ));
        }
    }
    shapes
}

/// The quarter circle from a bend above the child's middle on the guide to a bend along it, then level to its end,
/// as one outline: pieces that only meet along an edge can leave the merged shape with a part missing.
fn turn_and_leg(leg: &Leg, width: f32, turn: f32) -> Polygon {
    const STEPS: u8 = 12;
    let (centre_x, centre_y) = (leg.x + turn, leg.mid - turn);
    // From the left of the centre (on the guide) to below it (on the leg), y growing downwards.
    let arc = |radius: f32| {
        (0..=STEPS).map(move |step| {
            let angle = PI - FRAC_PI_2 * f32::from(step) / f32::from(STEPS);
            (
                centre_x + radius * angle.cos(),
                centre_y + radius * angle.sin(),
            )
        })
    };
    // The outer edge down and along to the end, then back along the leg and up the inner edge.
    let mut outline: Polygon = arc(turn + width / 2.0).collect();
    let end = leg.end.max(centre_x);
    outline.push((end, leg.mid + width / 2.0));
    outline.push((end, leg.mid - width / 2.0));
    let mut inner: Polygon = arc(turn - width / 2.0).collect();
    inner.reverse();
    outline.append(&mut inner);
    outline
}

fn rectangle(left: f32, top: f32, right: f32, bottom: f32) -> Polygon {
    let (right, bottom) = (right.max(left), bottom.max(top));
    vec![(left, top), (right, top), (right, bottom), (left, bottom)]
}

fn disc(x: f32, y: f32, radius: f32) -> Polygon {
    const STEPS: u8 = 24;
    (0..STEPS)
        .map(|step| {
            let angle = 2.0 * PI * f32::from(step) / f32::from(STEPS);
            (x + radius * angle.cos(), y + radius * angle.sin())
        })
        .collect()
}

/// Twice the signed area: positive for a polygon that goes round one way, negative for the other.
fn doubled_area(polygon: &[(f32, f32)]) -> f32 {
    polygon
        .iter()
        .zip(polygon.iter().cycle().skip(1))
        .map(|(a, b)| a.0 * b.1 - b.0 * a.1)
        .sum()
}

/// Two specks too small to cover any sample, on whole pixels just outside the shapes' corners. gpui composites a
/// path over its bounds only and leaves out a pixel row or column whose centre lies on the far edge: a 1 px line
/// centred on a pixel boundary, the lowest of its shape, would lose its lower row.
fn bounds_pads(polygons: &[Polygon]) -> [Polygon; 2] {
    const SPECK: f32 = 0.001;
    let (mut left, mut top, mut right, mut bottom) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for &(x, y) in polygons.iter().flatten() {
        left = left.min(x);
        top = top.min(y);
        right = right.max(x);
        bottom = bottom.max(y);
    }
    let speck = |x: f32, y: f32| vec![(x, y), (x + SPECK, y), (x, y + SPECK)];
    [
        speck(left.floor() - 1.0, top.floor() - 1.0),
        speck(right.ceil() + 1.0, bottom.ceil() + 1.0),
    ]
}

/// Fills the union of `polygons` once. All are turned the same way round, so under the non-zero rule their overlaps
/// are inside once and a translucent colour is never laid twice.
fn fill(polygons: &[Polygon], colour: Color, opacity: f32, window: &mut Window) {
    if polygons.is_empty() {
        return;
    }
    let mut builder = PathBuilder::fill().with_style(PathStyle::Fill(
        FillOptions::default().with_fill_rule(FillRule::NonZero),
    ));
    for polygon in polygons.iter().chain(&bounds_pads(polygons)) {
        let mut points: Vec<Point<Pixels>> =
            polygon.iter().map(|&(x, y)| point(px(x), px(y))).collect();
        if doubled_area(polygon) < 0.0 {
            points.reverse();
        }
        builder.add_polygon(&points, true);
    }
    // A path that cannot be tessellated leaves this frame's lines out; the next frame tries again.
    if let Ok(path) = builder.build() {
        window.paint_path(path, paint(colour, opacity));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_polygon_either_way_round_has_the_opposite_area() {
        let square = rectangle(0.0, 0.0, 2.0, 2.0);
        let mut reversed = square.clone();
        reversed.reverse();
        assert!((doubled_area(&square) - 8.0).abs() < f32::EPSILON);
        assert!((doubled_area(&reversed) + 8.0).abs() < f32::EPSILON);
    }
}
