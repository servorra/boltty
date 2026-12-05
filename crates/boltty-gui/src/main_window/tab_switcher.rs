//! The Ctrl+Tab switcher, with side tabs: while Ctrl is held, Tab steps through the tabs from the most recently used,
//! the first press already on the one before the shown tab, and releasing Ctrl goes to the selected one. So two quick
//! presses flip between the last two tabs. Ctrl+Shift+Tab as the first press starts from the least recently used.
//! Escape closes it and stays. Nothing in the side list changes before Ctrl is released.

use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, Window, div, point, px};
use serde_json::{Map, json};

use super::MainWindow;
use crate::{
    control_look::paint,
    controls::{Control, Group, Kind},
    popover::{Opener, Placement},
    tokens as t,
};

/// The switcher's screen name in the control record.
pub(super) const SCREEN: &str = "tab-switcher";
const ROWS: Group = Group::vertical("tab-switcher");
const FIRST_ROW_ID: u32 = 1;

/// The open switcher: the tabs in its order, and the selected place.
pub(super) struct TabSwitcher {
    order: Vec<usize>,
    selected: usize,
}

impl MainWindow {
    /// The tabs by recent use, the shown one first: a tab's last use is its panes' latest activation. The planted
    /// `switcher-in-list-order` lists them in tab order instead.
    fn recent_tabs(&self) -> Vec<usize> {
        let mut tabs: Vec<usize> = (0..self.workspace.groups.len()).collect();
        if self.kit.record().faults().switcher_in_list_order() {
            return tabs;
        }
        let used = |tab: usize| {
            self.workspace.groups[tab]
                .layout
                .leaves()
                .iter()
                .filter_map(|pane| self.side.activations.get(pane).copied())
                .max()
                .unwrap_or(0)
        };
        tabs.sort_by_key(|&tab| {
            (
                tab != self.workspace.active,
                std::cmp::Reverse(used(tab)),
                tab,
            )
        });
        tabs
    }

    /// Ctrl+Tab or Ctrl+Shift+Tab: opens the switcher on the next (or, backwards, the last) tab, or moves its
    /// selection while it shows. The planted `switch-before-release` shows each selected tab at once.
    pub(super) fn step_tab_switcher(
        &mut self,
        back: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let count = self.workspace.groups.len();
        if count < 2 {
            return;
        }
        match &mut self.side.switcher {
            Some(switcher) => {
                switcher.selected = if back {
                    (switcher.selected + count - 1) % count
                } else {
                    (switcher.selected + 1) % count
                };
            }
            None => {
                let order = self.recent_tabs();
                let selected = if back { order.len() - 1 } else { 1 };
                self.side.switcher = Some(TabSwitcher { order, selected });
                let pane = self
                    .workspace
                    .groups
                    .get(self.workspace.active)
                    .map(|group| group.focus.clone());
                if let Some(pane) = pane {
                    self.popover.open(
                        SCREEN,
                        Opener::point(point(px(0.0), px(0.0)), pane),
                        Placement::Centred {
                            top: t::TITLE_BAR_HEIGHT + t::SPACE_12,
                        },
                        window,
                        cx,
                    );
                }
            }
        }
        if self.kit.record().faults().switch_before_release()
            && let Some(tab) = self.switcher_choice()
        {
            self.act(window, cx, move |this, _, _| this.select_tab(tab));
        }
        cx.notify();
    }

    /// The tab the switcher has selected now.
    fn switcher_choice(&self) -> Option<usize> {
        let switcher = self.side.switcher.as_ref()?;
        switcher.order.get(switcher.selected).copied()
    }

    /// Ctrl released: the switcher goes to its selected tab and closes.
    pub(super) fn release_tab_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let choice = self.switcher_choice();
        if self.side.switcher.take().is_none() {
            return;
        }
        self.close_popover(window, cx);
        if let Some(tab) = choice {
            self.act(window, cx, move |this, _, _| this.select_tab(tab));
        }
    }

    /// Escape while the switcher shows: it closes and the shown tab stays. True when taken.
    pub(super) fn cancel_tab_switcher(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.side.switcher.take().is_none() {
            return false;
        }
        self.close_popover(window, cx);
        cx.notify();
        true
    }

    /// The switcher's rows in the popover: one per tab, its title and project, the selected one marked. Each row is
    /// recorded as `tab-switcher-row` with its tab, project and whether it is selected.
    pub(super) fn tab_switcher(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let switcher = self.side.switcher.as_ref()?;
        let (order, selected) = (switcher.order.clone(), switcher.selected);
        let sections = self.project_sections(cx);
        let record = self.kit.record().clone();
        let mut rows = div()
            .flex()
            .flex_col()
            .w(px(t::MENU_WIDTH))
            .p(px(t::POPOVER_PADDING))
            .text_size(px(t::TEXT_UI));
        for (place, &tab) in order.iter().enumerate() {
            let project = sections
                .iter()
                .find(|section| section.tabs.contains(&tab))
                .map(|section| section.label.clone());
            let title = self.tab_title(tab);
            let this = cx.entity();
            let control = Control::new(Kind::MenuItem, FIRST_ROW_ID + place as u32, title)
                .group(ROWS)
                .checked(place == selected)
                .on_click(move |window, cx| {
                    this.update(cx, |this, cx| {
                        if let Some(switcher) = &mut this.side.switcher {
                            switcher.selected = place;
                        }
                        this.release_tab_switcher(window, cx);
                    });
                });
            let mut texts = Map::new();
            texts.insert("tab".into(), json!(tab));
            texts.insert("text".into(), json!(self.tab_title(tab)));
            let mut fields = Map::new();
            fields.insert("tab".into(), json!(tab));
            fields.insert("project".into(), json!(project));
            fields.insert("selected".into(), json!(place == selected));
            let row_radius = t::radius(t::RADIUS_ROW, window.scale_factor());
            let mut row = div()
                .relative()
                .rounded(px(t::painted(row_radius, t::RADIUS_ROW)))
                .child(self.kit.record().surface("tab-switcher", row_radius))
                .child(self.kit.build(SCREEN, control, window, cx))
                .child(record.landmark_with_fields("tab-switcher-row", place as u32, fields))
                .child(record.landmark_with_fields("switcher-row", place as u32, texts));
            if place == selected {
                row = row.bg(paint(self.colors.accent, 1.0));
            }
            rows = rows.child(row);
        }
        for place in order.len()..order.len() + 16 {
            record.landmark_absent("tab-switcher-row", place as u32);
            record.landmark_absent("switcher-row", place as u32);
        }
        let closer = cx.entity();
        self.popover.element(
            &self.kit,
            &self.colors,
            rows.into_any_element(),
            |_, _, _| {},
            move |window, cx| {
                closer.update(cx, |this, cx| {
                    this.cancel_tab_switcher(window, cx);
                });
            },
            window,
        )
    }

    /// The switcher's rows are written absent while it is closed.
    pub(super) fn tab_switcher_closed(&self) {
        if self.side.switcher.is_none() {
            for place in 0..16 {
                self.kit.record().landmark_absent("tab-switcher-row", place);
                self.kit.record().landmark_absent("switcher-row", place);
            }
        }
    }
}
