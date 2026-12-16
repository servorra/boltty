//! The side panels' places (editor-plan 13.3): the side tabs (with `tab_style` vertical) and the tools panel each sit on
//! the window's left or right edge, `side_tabs_side` and `tools_panel_side` (Auto: right with side tabs, left with top
//! tabs). When both share a side, `side_panel_order` names the one at the window's edge. Each panel keeps its divider
//! on its inner edge, the panes take the room between, and each panel's toggle in the title bar sits on that panel's
//! side. Which panel gives way in a narrow window does not depend on its side (`give_way.rs`).

use boltty_state::config::{Config, PanelOrder, PanelSide, ToolsSide};
use gpui::{
    AnyElement, Context, Hsla, IntoElement, ParentElement, Styled, Window, deferred, div, px,
};

use super::{MainWindow, SCREEN, TOOLS_TOGGLE_ID};
use crate::{
    controls::{Control, Kind},
    icons::Icon,
    tokens as t,
};
use boltty_core::layout::Axis;

/// The title bar's tools panel toggle while the side tabs' toggle holds `TOOLS_TOGGLE_ID`.
const TOOLS_PANEL_ID: u32 = 6;

/// Where the config puts the side panels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Sides {
    pub(super) tabs: PanelSide,
    pub(super) tools: ToolsSide,
    pub(super) order: PanelOrder,
}

impl Sides {
    pub(super) fn of(config: &Config) -> Self {
        Sides {
            tabs: config.side_tabs_side,
            tools: config.tools_panel_side,
            order: config.side_panel_order,
        }
    }
}

/// A side panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Panel {
    Tabs,
    Tools,
}

/// The panels on the left and on the right, each list from the window's edge inwards. The side tabs count only with
/// `vertical`. The planted fault `tools-left-default` reads Auto as left also with side tabs, `order-ignored` keeps
/// the side tabs at the edge whatever the order says.
pub(super) fn arrange(
    sides: Sides,
    vertical: bool,
    tools_left_default: bool,
    order_ignored: bool,
) -> (Vec<Panel>, Vec<Panel>) {
    let tools = match sides.tools {
        ToolsSide::Auto if vertical && !tools_left_default => PanelSide::Right,
        ToolsSide::Auto | ToolsSide::Left => PanelSide::Left,
        ToolsSide::Right => PanelSide::Right,
    };
    let outside = if order_ignored || sides.order == PanelOrder::TabsOutside {
        [Panel::Tabs, Panel::Tools]
    } else {
        [Panel::Tools, Panel::Tabs]
    };
    let (mut left, mut right) = (Vec::new(), Vec::new());
    for panel in outside {
        let side = match panel {
            Panel::Tabs if !vertical => continue,
            Panel::Tabs => sides.tabs,
            Panel::Tools => tools,
        };
        if side == PanelSide::Left {
            left.push(panel);
        } else {
            right.push(panel);
        }
    }
    (left, right)
}

impl MainWindow {
    /// The panels on each side, as this window draws them.
    pub(super) fn panel_sides(&self) -> (Vec<Panel>, Vec<Panel>) {
        let faults = self.kit.record().faults();
        arrange(
            self.sides,
            self.vertical(),
            faults.tools_left_default(),
            faults.order_ignored(),
        )
    }

    /// The side panel `panel` is on.
    pub(super) fn side_of(&self, panel: Panel) -> Option<PanelSide> {
        let (left, right) = self.panel_sides();
        if left.contains(&panel) {
            Some(PanelSide::Left)
        } else if right.contains(&panel) {
            Some(PanelSide::Right)
        } else {
            None
        }
    }

    /// The window's body: the panels on the left (edge first, each followed by its divider), the panes with the help
    /// column, and the panels on the right (each after its divider, the edge one last). Writes the `side-tabs` and
    /// `tools-panel` landmarks, absent for a panel not drawn; also whether a side tab's badge moves.
    pub(super) fn side_panels_body(
        &mut self,
        scale: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (AnyElement, bool) {
        let record = self.kit.record().clone();
        let (left, right) = self.panel_sides();
        let mut animate = false;
        let column = if self.vertical() {
            let (column, moving) = self.side_column(window, cx);
            animate = moving;
            Some(column)
        } else {
            record.landmark_absent("side-tabs", 0);
            None
        };
        // The tools panel slides open and shut over the panes, which take their new room once, when it ends.
        let tools_shown = self.tools_shown();
        let ground = crate::control_look::paint(t::frame(&self.colors), 1.0);
        let slide = self.panel_motion(
            "tools-panel",
            tools_shown,
            t::SIDE_COLUMN_WIDTH,
            true,
            window,
        );
        let sliding = slide.filter(|slide| !slide.done);
        let tools = self
            .tools_panel(sliding.is_some(), window, cx)
            .map(|panel| {
                div()
                    .relative()
                    .flex()
                    .flex_none()
                    .child(panel)
                    .child(record.landmark("tools-panel", 0))
                    .into_any_element()
            });
        if tools.is_none() {
            record.landmark_absent("tools-panel", 0);
        }
        let reflows = self.kit.record().faults().is("pane-reflows-each-frame");
        let tools_left = left.contains(&Panel::Tools);
        // A panel sliding in lies over the panes with no room of its own; one sliding away keeps its room and its
        // divider until it has gone (the planted `pane-reflows-each-frame` gives the panes the room it leaves in every
        // frame).
        let tools = match (tools, sliding) {
            (Some(panel), Some(slide)) => {
                let width = slide.value * t::SIDE_COLUMN_WIDTH;
                let room = if reflows {
                    width
                } else if tools_shown {
                    0.0
                } else {
                    t::SIDE_COLUMN_WIDTH
                };
                let panel =
                    sliding_panel(panel, width, t::SIDE_COLUMN_WIDTH, room, tools_left, ground);
                Some((panel, reflows || !tools_shown))
            }
            (tools, _) => tools.map(|panel| (panel, true)),
        };
        let (mut column, mut tools) = (column.map(|column| (column, true)), tools);
        let mut take = |panel: Panel| match panel {
            Panel::Tabs => column.take(),
            Panel::Tools => tools.take(),
        };
        let left: Vec<(AnyElement, bool)> = left.into_iter().filter_map(&mut take).collect();
        let right: Vec<(AnyElement, bool)> = right.into_iter().filter_map(&mut take).collect();
        // The help panel: a column of its own right of the panes, before any panel on the right. It slides in over
        // the panes, which take their new room once, when it ends.
        let help_full = self.help_width();
        let help_slide = self.panel_motion(
            "help-panel",
            help_full > 0.0,
            if help_full > 0.0 {
                help_full
            } else {
                t::HELP_PANEL_WIDTH
            },
            // The help panel's column goes at once when it closes; only its opening slides.
            false,
            window,
        );
        let help = self.help_column(window, cx).map(|panel| {
            let line = self.hairline(Axis::Columns, scale);
            let column = div()
                .flex()
                .flex_none()
                .h_full()
                .child(line)
                .child(panel)
                .into_any_element();
            match help_slide.filter(|slide| !slide.done) {
                Some(slide) => {
                    let width = slide.value * help_full;
                    let room = if reflows { width } else { 0.0 };
                    sliding_panel(column, width, help_full, room, false, ground)
                }
                None => column,
            }
        });
        let panes = self.panes_area(scale, window, cx);
        let panes = div()
            .flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(panes)
            .children(help);
        let mut body = div().flex().flex_1().min_h_0();
        for (panel, divided) in left {
            body = body.child(panel);
            if divided {
                body = body.child(self.hairline(Axis::Columns, scale));
            }
        }
        body = body.child(panes);
        for (panel, divided) in right.into_iter().rev() {
            if divided {
                body = body.child(self.hairline(Axis::Columns, scale));
            }
            body = body.child(panel);
        }
        (body.into_any_element(), animate)
    }

    /// The title bar's toggles of the panels on `side`, in the order of the panels on that side: the side tabs'
    /// "Side tabs" (folds the column; `TOOLS_TOGGLE_ID`) and the tools panel's "Tools panel" (shows or puts it away;
    /// `TOOLS_TOGGLE_ID` with top tabs, where it is the only toggle).
    pub(super) fn panel_toggles(
        &self,
        side: PanelSide,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let (left, right) = self.panel_sides();
        let panels = if side == PanelSide::Left { left } else { right };
        let vertical = self.vertical();
        panels
            .into_iter()
            .map(|panel| {
                let this = cx.entity();
                let control = match panel {
                    Panel::Tabs => Control::new(Kind::IconButton, TOOLS_TOGGLE_ID, "Side tabs")
                        .icon(Icon::Sidebar)
                        .checked(!self.side.folded)
                        .on_click(move |_, cx| this.update(cx, Self::toggle_side_fold)),
                    Panel::Tools => {
                        let id = if vertical {
                            TOOLS_PANEL_ID
                        } else {
                            TOOLS_TOGGLE_ID
                        };
                        Control::new(Kind::IconButton, id, "Tools panel")
                            .icon(Icon::Sidebar)
                            .checked(self.tools.open)
                            .on_click(move |_, cx| this.update(cx, Self::toggle_tools))
                    }
                };
                self.kit.build(SCREEN, control, window, cx)
            })
            .collect()
    }
}

/// A side panel while it slides: in a box `room` wide in the row (0 while it slides in over the panes), its visible
/// part `width` wide at the window's edge on its side (`left`) on the window's `ground`, clipping the panel drawn at
/// its `full` width. Drawn after the rest of the window, so it lies over the panes it slides across.
fn sliding_panel(
    panel: AnyElement,
    width: f32,
    full: f32,
    room: f32,
    left: bool,
    ground: Hsla,
) -> AnyElement {
    let inner = div()
        .absolute()
        .top_0()
        .bottom_0()
        .w(px(full))
        .flex()
        .child(panel);
    let inner = if left {
        inner.left_0()
    } else {
        inner.right_0()
    };
    let clip = div()
        .absolute()
        .top_0()
        .bottom_0()
        .w(px(width))
        .overflow_hidden()
        .bg(ground)
        .child(inner);
    let clip = if left { clip.left_0() } else { clip.right_0() };
    div()
        .relative()
        .flex_none()
        .h_full()
        .w(px(room))
        .child(deferred(clip).priority(0))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sides(tabs: PanelSide, tools: ToolsSide, order: PanelOrder) -> Sides {
        Sides { tabs, tools, order }
    }

    #[test]
    fn panels_go_to_their_sides_edge_first() {
        use Panel::{Tabs, Tools};
        use PanelOrder::{TabsOutside, ToolsOutside};
        use PanelSide::{Left, Right};
        let auto = sides(Left, ToolsSide::Auto, TabsOutside);
        assert_eq!(arrange(auto, true, false, false), (vec![Tabs], vec![Tools]));
        assert_eq!(arrange(auto, false, false, false), (vec![Tools], vec![]));
        let both_left = sides(Left, ToolsSide::Left, ToolsOutside);
        assert_eq!(
            arrange(both_left, true, false, false),
            (vec![Tools, Tabs], vec![])
        );
        assert_eq!(
            arrange(both_left, true, false, true),
            (vec![Tabs, Tools], vec![])
        );
        let both_right = sides(Right, ToolsSide::Right, TabsOutside);
        assert_eq!(
            arrange(both_right, true, false, false),
            (vec![], vec![Tabs, Tools])
        );
        assert_eq!(
            arrange(auto, true, true, false),
            (vec![Tabs, Tools], vec![])
        );
    }
}
