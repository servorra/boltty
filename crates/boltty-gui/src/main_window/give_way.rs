//! Narrow windows: the side tabs and the tools panel give way so that every pane of the active tab keeps
//! `MIN_COLUMNS` columns while the window can give it that.
//!
//! When the panes would get fewer, the tools panel hides first; if that is still not enough, the side tabs fold to
//! their icon column, which still lists every tab. Neither gives way further than needed, both come back as soon
//! as the window is wide enough again, and none of it is a setting: the config's `tools_panel` and the side
//! column's own fold button are left as they are. It is worked out again for every frame from the window's width.

use boltty_core::layout::{Axis, Layout};

use super::MainWindow;
use crate::{grid_element::PANE_PADDING, tokens as t};

/// The fewest columns a pane keeps while the panels can give way for it. 60 rather than 80 keeps today's default
/// window (side tabs and the tools panel, 73 columns) as it is. Proposed, waiting for the owner's confirmation; a
/// change is this one line.
pub(super) const MIN_COLUMNS: f32 = 60.0;

/// What gives way in the window now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct GiveWay {
    pub(super) tools_hidden: bool,
    pub(super) side_folded: bool,
}

/// The window's room and panels, in logical px, for [`give_way`].
pub(super) struct Room {
    /// The window's width.
    pub(super) width: f32,
    /// The side column's width with the divider after it, unfolded; 0 with top tabs or a column folded by hand.
    pub(super) side: f32,
    /// The tools panel's width with its divider; 0 while it is put away.
    pub(super) tools: f32,
    /// The help panel's width with its divider, which never gives way; 0 while it is closed.
    pub(super) help: f32,
    /// A divider between two panes.
    pub(super) hairline: f32,
    /// One cell's width.
    pub(super) cell: f32,
}

/// The narrowest pane's width when the tab's panes share `width` px across.
fn narrowest(layout: &Layout, width: f32, hairline: f32) -> f32 {
    match layout {
        Layout::Leaf(_) => width,
        Layout::Split {
            axis: Axis::Columns,
            ratio,
            first,
            second,
        } => {
            // Each side is a flex share of the room left once the divider has its pixel.
            let room = width - hairline;
            let ratio = *ratio as f32;
            narrowest(first, room * ratio, hairline).min(narrowest(
                second,
                room * (1.0 - ratio),
                hairline,
            ))
        }
        Layout::Split { first, second, .. } => {
            narrowest(first, width, hairline).min(narrowest(second, width, hairline))
        }
    }
}

/// What has to give way so the tab's narrowest pane keeps `MIN_COLUMNS` columns: nothing, the tools panel, or the
/// tools panel and the side tabs. When even both together are not enough, both give way.
pub(super) fn give_way(layout: &Layout, room: &Room) -> GiveWay {
    let needed = MIN_COLUMNS * room.cell + 2.0 * PANE_PADDING;
    let fits =
        |panels: f32| narrowest(layout, room.width - room.help - panels, room.hairline) >= needed;
    if fits(room.side + room.tools) {
        GiveWay::default()
    } else if room.tools > 0.0 && fits(room.side) {
        GiveWay {
            tools_hidden: true,
            side_folded: false,
        }
    } else {
        GiveWay {
            tools_hidden: room.tools > 0.0,
            side_folded: room.side > 0.0,
        }
    }
}

impl MainWindow {
    /// Works out what gives way at this window width, for the frame being drawn. Under the
    /// `panels-never-give-way` planted fault nothing does.
    pub(super) fn update_give_way(&mut self, width: f32, scale: f32, cx: &gpui::App) {
        let Some(group) = self.workspace.groups.get(self.workspace.active) else {
            self.give_way = GiveWay::default();
            return;
        };
        if self.kit.record().faults().panels_never_give_way() {
            self.give_way = GiveWay::default();
            return;
        }
        let hairline = t::hairline(scale);
        let cell = group
            .layout
            .leaves()
            .iter()
            .find_map(|id| self.panes.get(id)?.0.read(cx).cell_size())
            .map_or(super::FALLBACK_CELL.0, |(width, _)| width);
        let unfolded = if self.side.folded {
            0.0
        } else {
            self.side_width_unfolded()
        };
        let room = Room {
            width,
            side: if self.vertical() {
                unfolded + hairline
            } else {
                0.0
            },
            tools: if self.tools.open {
                t::SIDE_COLUMN_WIDTH + hairline
            } else {
                0.0
            },
            help: match self.help_width() {
                0.0 => 0.0,
                help => help + hairline,
            },
            hairline,
            cell,
        };
        self.give_way = give_way(&group.layout, &room);
        // The planted fault `give-way-by-side` lets only the panels on the left give way.
        if self.kit.record().faults().give_way_by_side() {
            let right = Some(boltty_state::config::PanelSide::Right);
            if self.side_of(super::side_panels::Panel::Tools) == right {
                self.give_way.tools_hidden = false;
            }
            if self.side_of(super::side_panels::Panel::Tabs) == right {
                self.give_way.side_folded = false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The window as measured on 2026-11-25: side tabs and tools panel 236 px with a 1 px divider each, a cell
    /// 9.6 px wide, 12 px of padding each side of a pane.
    fn room(width: f32) -> Room {
        Room {
            width,
            side: 237.0,
            help: 0.0,
            tools: 237.0,
            hairline: 1.0,
            cell: 9.6,
        }
    }

    fn one() -> Layout {
        Layout::Leaf("a".into())
    }

    fn two_side_by_side() -> Layout {
        Layout::Split {
            axis: Axis::Columns,
            ratio: 0.5,
            first: Box::new(Layout::Leaf("a".into())),
            second: Box::new(Layout::Leaf("b".into())),
        }
    }

    const NOTHING: GiveWay = GiveWay {
        tools_hidden: false,
        side_folded: false,
    };
    const TOOLS: GiveWay = GiveWay {
        tools_hidden: true,
        side_folded: false,
    };
    const BOTH: GiveWay = GiveWay {
        tools_hidden: true,
        side_folded: true,
    };

    #[test]
    fn the_gates_steps() {
        // W1 1400: 926 px, 94 columns. W2 1200: 726 px, 73 columns.
        assert_eq!(give_way(&one(), &room(1400.0)), NOTHING);
        assert_eq!(give_way(&one(), &room(1200.0)), NOTHING);
        // W3 1000: 526 px with the tools panel (52 columns), 763 without (77).
        assert_eq!(give_way(&one(), &room(1000.0)), TOOLS);
        // W4 800: 563 px with the side tabs (56 columns).
        assert_eq!(give_way(&one(), &room(800.0)), BOTH);
        // W5 1400, two side by side: 581 px each without the tools panel (58 columns).
        assert_eq!(give_way(&two_side_by_side(), &room(1400.0)), BOTH);
        // W6 1000, two side by side: under 60 columns even with both given way.
        assert_eq!(give_way(&two_side_by_side(), &room(1000.0)), BOTH);
    }

    #[test]
    fn a_panel_already_away_never_counts() {
        let tools_away = Room {
            tools: 0.0,
            ..room(800.0)
        };
        assert_eq!(
            give_way(&one(), &tools_away),
            GiveWay {
                tools_hidden: false,
                side_folded: true,
            }
        );
        let top_tabs = Room {
            side: 0.0,
            ..room(1000.0)
        };
        assert_eq!(give_way(&one(), &top_tabs), NOTHING);
    }
}
