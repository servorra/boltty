//! Moving the focus between the splits of a tab with Ctrl+Alt+arrows (`boltty_state::keys::FOCUS_MODS`), and
//! keeping the session server's idea of the focused pane in step with the window's.
//!
//! The pane to move to is the nearest one beside the focused pane in that direction that shares some of its height
//! (left and right) or width (up and down); several at the same distance go to the one that shares the most, to a
//! hundredth of the tab (so the one cell a divider's rounding gives one half of a split never decides), then to the
//! first in the tab's order. At the tab's edge nothing moves: the focus does not wrap round.

use boltty_core::layout::{Layout, Rect};
use gpui::{Context, Window};

use super::MainWindow;

/// The grid the split tree is laid out on to find neighbours: large enough that every pane of a real tab gets
/// cells of its own whatever its ratio.
const PLAN_CELLS: usize = 10_000;
/// How much two panes share is compared in hundredths of the tab.
const SHARE_STEP: usize = PLAN_CELLS / 100;
const PLAN: Rect = Rect {
    col: 0,
    row: 0,
    cols: PLAN_CELLS,
    rows: PLAN_CELLS,
};

/// A direction to move the focus in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Direction {
    Left,
    Right,
    Up,
    Down,
}

impl Direction {
    /// Left for right and right for left: the `pane-focus-swapped` planted fault.
    fn mirrored(self) -> Self {
        match self {
            Direction::Left => Direction::Right,
            Direction::Right => Direction::Left,
            other => other,
        }
    }
}

/// How much two spans `[a, a + a_len)` and `[b, b + b_len)` share.
fn shared(a: usize, a_len: usize, b: usize, b_len: usize) -> usize {
    (a + a_len).min(b + b_len).saturating_sub(a.max(b))
}

/// The pane beside `from` in `direction`, if the tab has one there.
pub(super) fn neighbour(layout: &Layout, from: &str, direction: Direction) -> Option<String> {
    let panes = layout.rectangles(PLAN);
    let (_, at) = panes.iter().find(|(id, _)| id == from)?;
    panes
        .iter()
        .filter(|(id, _)| id != from)
        .filter_map(|(id, rect)| {
            // The gap between the two panes along the direction, and how much they share across it.
            let (gap, along) = match direction {
                Direction::Left => (
                    at.col.checked_sub(rect.col + rect.cols)?,
                    shared(at.row, at.rows, rect.row, rect.rows),
                ),
                Direction::Right => (
                    rect.col.checked_sub(at.col + at.cols)?,
                    shared(at.row, at.rows, rect.row, rect.rows),
                ),
                Direction::Up => (
                    at.row.checked_sub(rect.row + rect.rows)?,
                    shared(at.col, at.cols, rect.col, rect.cols),
                ),
                Direction::Down => (
                    rect.row.checked_sub(at.row + at.rows)?,
                    shared(at.col, at.cols, rect.col, rect.cols),
                ),
            };
            (along > 0).then_some((gap, along.div_ceil(SHARE_STEP), id))
        })
        // Nearest first, then the one sharing most; `min_by_key` keeps the first of equals, the tab's order.
        .min_by_key(|(gap, along, _)| (*gap, std::cmp::Reverse(*along)))
        .map(|(_, _, id)| id.clone())
}

impl MainWindow {
    /// Ctrl+Alt+arrow: the focus moves to the split beside the focused pane, and the server learns it.
    pub(super) fn move_focus(
        &mut self,
        direction: Direction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let direction = if self.kit.record().faults().pane_focus_swapped() {
            direction.mirrored()
        } else {
            direction
        };
        let Some(from) = self.focused_pane(window, cx) else {
            return;
        };
        let Some(group) = self.workspace.groups.get(self.workspace.active) else {
            return;
        };
        if let Some(to) = neighbour(&group.layout, &from, direction) {
            self.act(window, cx, move |this, _, _| this.show_pane(&to));
        }
    }

    /// A pane took the keyboard (a click, a key, the window itself): the server's workspace names it as its tab's
    /// focused pane too, so a saved layout, a restore and the agents see the pane the person is in.
    pub(super) fn pane_focused(&mut self, id: &str) {
        // The planted fault keeps the focus to the window, as before this was sent.
        if self.kit.record().faults().click_focus_unsaved() {
            return;
        }
        let known = self
            .workspace
            .groups
            .iter()
            .any(|group| group.layout.contains(id) && group.focus != id);
        if !known {
            return;
        }
        for group in &mut self.workspace.groups {
            if group.layout.contains(id) {
                id.clone_into(&mut group.focus);
            }
        }
        if let Err(message) = self.save() {
            self.notice = Some(message);
        }
    }

    /// A pane took the keyboard: it becomes the pane that names its blocks in the control record, and every other
    /// pane stops.
    pub(super) fn mark_primary(&self, id: &str, cx: &mut gpui::App) {
        for (pane_id, (pane, _)) in &self.panes {
            let primary = pane_id == id;
            pane.update(cx, |pane, cx| pane.set_primary(primary, cx));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leaf(id: &str) -> Layout {
        Layout::Leaf(id.into())
    }

    fn split(axis: boltty_core::layout::Axis, first: Layout, second: Layout) -> Layout {
        Layout::Split {
            axis,
            ratio: 0.5,
            first: Box::new(first),
            second: Box::new(second),
        }
    }

    /// The gate's tab: A, then B to its right with C below B.
    fn a_beside_b_over_c() -> Layout {
        use boltty_core::layout::Axis::{Columns, Rows};
        split(Columns, leaf("a"), split(Rows, leaf("b"), leaf("c")))
    }

    #[test]
    fn each_arrow_finds_the_pane_beside() {
        let layout = a_beside_b_over_c();
        assert_eq!(neighbour(&layout, "c", Direction::Up).as_deref(), Some("b"));
        assert_eq!(
            neighbour(&layout, "b", Direction::Down).as_deref(),
            Some("c")
        );
        assert_eq!(
            neighbour(&layout, "c", Direction::Left).as_deref(),
            Some("a")
        );
        assert_eq!(
            neighbour(&layout, "b", Direction::Left).as_deref(),
            Some("a")
        );
        // B and C are both to A's right and share as much of its height: the first in the tab's order.
        assert_eq!(
            neighbour(&layout, "a", Direction::Right).as_deref(),
            Some("b")
        );
    }

    #[test]
    fn the_edges_do_not_wrap() {
        let layout = a_beside_b_over_c();
        assert_eq!(neighbour(&layout, "a", Direction::Left), None);
        assert_eq!(neighbour(&layout, "a", Direction::Up), None);
        assert_eq!(neighbour(&layout, "b", Direction::Up), None);
        assert_eq!(neighbour(&layout, "c", Direction::Right), None);
        assert_eq!(neighbour(&layout, "c", Direction::Down), None);
        assert_eq!(neighbour(&leaf("a"), "a", Direction::Right), None);
    }
}
