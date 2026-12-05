//! The project switcher (grouping per project): Ctrl+Alt+P, or the title bar's project button, opens a list of the
//! window's projects in the side column's order with a filter above it. The arrows move, Enter or a click brings the
//! chosen project's last-focused tab forward and unfolds its header; each row shows how many tabs the project has and
//! how many need you. With grouping off there are no projects, so there is no button and the key opens nothing.

use std::path::PathBuf;

use boltty_state::{
    keys::{Action, Chord, Key, action_for},
    list_selection::ListKey,
};
use gpui::{
    AnyElement, App, Context, InteractiveElement, IntoElement, KeyDownEvent, MouseButton,
    ParentElement, Styled, Window, div, point, px,
};
use serde_json::{Map, json};

use super::{
    MainWindow, SCREEN, chord_of,
    side_tabs::{Section, needs_you_words},
};
use crate::{
    control_look::paint,
    controls::{Control, Group, Kind},
    icons::Icon,
    popover::{Opener, Placement},
    tokens as t,
};

/// The switcher's screen name in the control record.
pub(super) const SCREEN_NAME: &str = "project-switcher";
/// The title bar's project button, on the main window's screen.
pub(super) const BUTTON_ID: u32 = 5;
const BUTTON_GROUP: Group = Group::horizontal("project-switcher");
/// Control ids inside the switcher: the filter field, then one row per shown project.
const FIELD_ID: u32 = 1;
const FIRST_ROW_ID: u32 = 10;
const ROWS: Group = Group::vertical("project-switcher-rows");
const FIELD_LABEL: &str = "Filter projects";

impl MainWindow {
    /// Ctrl+Alt+P opens the switcher, or closes it when it is open; with grouping off the key is not the window's.
    /// True when it was taken.
    pub(super) fn project_switcher_key(
        &mut self,
        chord: Chord,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if action_for(chord) != Some(Action::SwitchProject) || !self.switcher_offered() {
            return false;
        }
        if self.popover.screen() == Some(SCREEN_NAME) {
            self.close_popover(window, cx);
        } else {
            self.open_project_switcher(window, cx);
        }
        true
    }

    /// Whether the window has a project switcher: side tabs grouped per project.
    pub(super) fn switcher_offered(&self) -> bool {
        self.vertical() && self.grouped()
    }

    /// The title bar's project button, labelled with the active tab's project; None when there is no switcher.
    pub(super) fn project_button(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.switcher_offered() {
            return None;
        }
        let active = self.tab_project(self.workspace.active);
        let label = self
            .project_sections(cx)
            .into_iter()
            .find(|section| section.key == active)
            .map_or_else(
                || super::side_tabs::OTHER_GROUP.to_owned(),
                |section| section.label,
            );
        let opener = cx.entity();
        let button = Control::new(Kind::Button, BUTTON_ID, label)
            .group(BUTTON_GROUP)
            .icon(Icon::Folder)
            .on_click(move |window, cx| {
                opener.update(cx, |this, cx| this.open_project_switcher(window, cx));
            });
        Some(self.kit.build(SCREEN, button, window, cx))
    }

    /// Opens the switcher under the project button (or under the title bar's middle when the button is not drawn),
    /// the filter empty and the active project's row selected.
    fn open_project_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.side.switch_filter.clear();
        let pane = self
            .workspace
            .groups
            .get(self.workspace.active)
            .map(|group| group.focus.clone());
        let opener = Opener::control(&self.kit, SCREEN, BUTTON_ID)
            .or_else(|| pane.map(|pane| Opener::point(point(px(0.0), px(0.0)), pane)));
        let Some(opener) = opener else {
            return;
        };
        let placement = if opener.control.is_some() {
            Placement::Beside
        } else {
            Placement::Centred {
                top: t::TITLE_BAR_HEIGHT + t::SPACE_12,
            }
        };
        self.popover
            .open(SCREEN_NAME, opener, placement, window, cx);
        self.restart_project_list(cx);
        cx.notify();
    }

    /// The projects the switcher lists now: the side column's, narrowed to those whose label holds the filter.
    fn switcher_sections(&self, cx: &App) -> Vec<Section> {
        let filter = self.side.switch_filter.to_lowercase();
        self.project_sections(cx)
            .into_iter()
            .filter(|section| section.label.to_lowercase().contains(&filter))
            .collect()
    }

    /// After the list changed: its rows counted again, the active project's selected (else the first).
    fn restart_project_list(&mut self, cx: &App) {
        let shown = self.switcher_sections(cx);
        self.popover.restart_list(shown.len());
        let active = self.tab_project(self.workspace.active);
        if let Some(row) = shown.iter().position(|section| section.key == active) {
            self.popover.select_row(row);
        }
    }

    /// A key while the switcher has the keyboard: the list's keys, Backspace and typing. True when taken.
    fn project_switcher_typed(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(chord) = chord_of(&event.keystroke) else {
            return false;
        };
        let modified = chord.mods.ctrl || chord.mods.alt;
        match self.popover.list_key(chord) {
            ListKey::Moved => return true,
            ListKey::Pick(row) => {
                self.pick_project(row, window, cx);
                return true;
            }
            ListKey::Ignored => {}
        }
        if chord.key == Key::Backspace && !modified {
            if self.side.switch_filter.pop().is_none() {
                return true;
            }
        } else {
            let typed = event.keystroke.key_char.as_deref().filter(|_| !modified);
            let Some(text) = typed.filter(|text| !text.is_empty()) else {
                return false;
            };
            self.side
                .switch_filter
                .push_str(&super::side_tabs::escape(text));
        }
        self.restart_project_list(cx);
        true
    }

    /// Closes the switcher, brings shown row `row`'s project forward and unfolds its header.
    fn pick_project(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        let key: Option<Option<PathBuf>> = self
            .switcher_sections(cx)
            .into_iter()
            .nth(row)
            .map(|section| section.key);
        self.close_popover(window, cx);
        let Some((key, tab)) = key.and_then(|key| {
            let tab = self.project_tab(&key)?;
            Some((key, tab))
        }) else {
            return;
        };
        self.unfold_project(key);
        self.act(window, cx, move |this, _, _| this.select_tab(tab));
    }

    /// The switcher: the filter field over one row per project, over a backdrop that closes it on a press outside.
    pub(super) fn project_switcher(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let colors = self.colors.clone();
        let filter = self.side.switch_filter.clone();
        let (shown_text, ink) = if filter.is_empty() {
            (FIELD_LABEL.to_owned(), colors.muted_foreground)
        } else {
            (filter.clone(), colors.foreground)
        };
        let line = div()
            .flex()
            .items_center()
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .text_size(px(t::TEXT_UI))
            .text_color(paint(ink, 1.0))
            .child(shown_text);
        let field = Control::new(Kind::Field, FIELD_ID, FIELD_LABEL)
            .icon(Icon::Search)
            .field_text(filter)
            .content(line);
        let mut rows = div()
            .flex()
            .flex_col()
            .w(px(t::MENU_WIDTH))
            .p(px(t::POPOVER_PADDING))
            .gap(px(t::SPACE_4))
            .text_size(px(t::TEXT_UI))
            .child(self.kit.build(SCREEN_NAME, field, window, cx));
        let selected = self.popover.selected_row();
        let active = self.tab_project(self.workspace.active);
        let record = self.kit.record().clone();
        let shown = self.switcher_sections(cx);
        for (index, section) in shown.iter().enumerate() {
            let this = cx.entity();
            let tabs = section.tabs.len();
            let detail = if section.needs_you > 0 {
                let singular = record.faults().switcher_needs_singular();
                let needing = needs_you_words(section.needs_you, singular);
                format!("{tabs} \u{b7} {needing}")
            } else {
                tabs.to_string()
            };
            let control = Control::new(
                Kind::MenuItem,
                FIRST_ROW_ID + index as u32,
                section.label.clone(),
            )
            .group(ROWS)
            .keys(detail.clone())
            .checked(section.key == active)
            .on_click(move |window, cx| {
                this.update(cx, |this, cx| this.pick_project(index, window, cx));
            });
            let mut fields = Map::new();
            fields.insert("project".into(), json!(section.label));
            fields.insert("tabs".into(), json!(tabs));
            fields.insert("needs_you".into(), json!(section.needs_you));
            fields.insert("detail".into(), json!(detail));
            let row_radius = t::radius(t::RADIUS_ROW, window.scale_factor());
            let mut row = div()
                .relative()
                .rounded(px(t::painted(row_radius, t::RADIUS_ROW)))
                .child(self.kit.record().surface("project-switcher", row_radius))
                .child(self.kit.build(SCREEN_NAME, control, window, cx))
                .child(record.landmark_with_fields("project-switcher-row", index as u32, fields));
            if selected == Some(index) {
                row = row.bg(paint(colors.accent, 1.0));
            }
            rows = rows.child(row);
        }
        // A window has at most one project per tab, so rows past the shown ones up to that many are written empty.
        for index in shown.len()..=self.workspace.groups.len() {
            record.landmark_absent("project-switcher-row", index as u32);
        }
        let keys = cx.entity();
        let closer = cx.entity();
        let card = self.popover.element(
            &self.kit,
            &colors,
            rows.into_any_element(),
            move |event, window, cx: &mut App| {
                keys.update(cx, |this, cx| {
                    if this.popover.holds_keyboard(window)
                        && this.project_switcher_typed(event, window, cx)
                    {
                        cx.stop_propagation();
                        cx.notify();
                    }
                });
            },
            move |window, cx| closer.update(cx, |this, cx| this.close_popover(window, cx)),
            window,
        )?;
        let backdrop = cx.entity();
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .occlude()
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    backdrop.update(cx, |this, cx| this.close_popover(window, cx));
                })
                .child(card)
                .into_any_element(),
        )
    }
}
