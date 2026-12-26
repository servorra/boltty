//! The project switcher (grouping per project): Ctrl+Alt+P, or the title bar's project button, opens a list of the
//! window's projects in the side column's order with a filter above it. The arrows move, Enter or a click brings the
//! chosen project's last-focused tab forward and unfolds its header; each row shows how many tabs the project has and
//! how many need you. With grouping off there are no projects, so there is no button and the key opens nothing.
//!
//! Under "In other windows" follow the projects of the other open windows, each with its window's title; Enter on
//! one moves that project's tabs from there into this window, and its row says so ("Moves 3 tabs here"). The planted
//! fault `switcher-misses-other-windows` lists this window's projects only.

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;

use boltty_state::{
    field_paste::{LINE, paste},
    history_panel::HOST_FOLDER,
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
    clipboard_text::{self, is_paste},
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
const OTHER_HEADING: &str = "In other windows";

/// A project of another open window: what its row shows and the tabs Enter moves here.
pub(super) struct OtherProject {
    label: String,
    window_id: String,
    window_title: String,
    tabs: Vec<String>,
}

/// "Moves 1 tab here" or "Moves N tabs here".
fn moves_words(count: usize) -> String {
    if count == 1 { "Moves 1 tab here".to_owned() } else { format!("Moves {count} tabs here") }
}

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
        let label = self.cached_project_label(&active, cx);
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
        self.other_projects = self.read_other_projects();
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

    /// The other open windows' projects, read when the switcher opens: each window's tabs, their folders' projects,
    /// one row per project and window. None while the window offers no window entries.
    fn read_other_projects(&mut self) -> Vec<OtherProject> {
        if self.windows.entries() != super::windows::Entries::Shown
            || self.kit.record().faults().is("switcher-misses-other-windows")
        {
            return Vec::new();
        }
        self.windows.refresh(&self.client);
        let mut tabs: Vec<(&super::windows::WindowGroup, &String, String)> = Vec::new();
        for group in self.windows.others() {
            for tab in &group.tabs {
                let info = crate::request_log::exchange(&self.client, 3, "terminal_info", &json!({"tab_id": tab}))
                    .unwrap_or_default();
                tabs.push((group, tab, info["cwd"].as_str().unwrap_or_default().to_owned()));
            }
        }
        let projects = self.projects_of(tabs.iter().map(|(_, _, cwd)| cwd.as_str()).filter(|cwd| !cwd.is_empty()));
        let mut found: Vec<(Option<PathBuf>, String, String, Vec<String>)> = Vec::new();
        for (group, tab, cwd) in tabs {
            let key = projects.get(&cwd).cloned();
            match found.iter_mut().find(|(k, id, _, _)| *k == key && *id == group.id) {
                Some((_, _, _, tabs)) => tabs.push(tab.clone()),
                None => found.push((key, group.id.clone(), group.title.clone(), vec![tab.clone()])),
            }
        }
        let roots: Vec<PathBuf> = found.iter().filter_map(|(key, ..)| key.clone()).collect();
        let mut labels = boltty_state::project::labels(&roots).into_iter();
        found
            .into_iter()
            .map(|(key, window_id, window_title, tabs)| OtherProject {
                label: if key.is_some() {
                    labels.next().unwrap_or_default()
                } else {
                    super::side_tabs::OTHER_GROUP.to_owned()
                },
                window_id,
                window_title,
                tabs,
            })
            .collect()
    }

    /// The project each of `folders` belongs to, by folder; a folder outside any is left out. A host's folders are
    /// looked up by its own server, never on this computer's disk (the planted fault `remote-projects-on-this-disk` does);
    /// a server from before that operation names none, so its tabs are listed under Other.
    fn projects_of<'a>(&self, folders: impl Iterator<Item = &'a str>) -> HashMap<String, PathBuf> {
        let folders: BTreeSet<&str> = folders.collect();
        if self.reads_local_disk() || self.kit.record().faults().is("remote-projects-on-this-disk") {
            return folders
                .into_iter()
                .filter_map(|folder| {
                    Some((folder.to_owned(), boltty_state::project::project_of(std::path::Path::new(folder))?))
                })
                .collect();
        }
        if folders.is_empty() {
            return HashMap::new();
        }
        let reply = crate::request_log::exchange(&self.client, 3, "history_folders", &json!({"folders": folders}))
            .unwrap_or_default();
        // Only what was asked for is kept, and no path longer than one can be.
        folders
            .into_iter()
            .filter_map(|folder| {
                let main = reply["repositories"][folder].as_str().filter(|path| path.len() <= HOST_FOLDER)?;
                Some((folder.to_owned(), PathBuf::from(main)))
            })
            .collect()
    }

    /// The other windows' projects the switcher lists now, narrowed by the filter.
    fn switcher_others(&self) -> Vec<&OtherProject> {
        let filter = self.side.switch_filter.to_lowercase();
        self.other_projects.iter().filter(|project| project.label.to_lowercase().contains(&filter)).collect()
    }

    /// After the list changed: its rows counted again, the active project's selected (else the first).
    fn restart_project_list(&mut self, cx: &App) {
        let shown = self.switcher_sections(cx);
        self.popover.restart_list(shown.len() + self.switcher_others().len());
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
        if is_paste(chord) {
            let outcome = paste(&mut self.side.switch_filter, &mut false, &clipboard_text::read(cx), &LINE);
            if !self.paste_outcome(outcome, cx) {
                return true;
            }
        } else if chord.key == Key::Backspace && !modified {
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

    /// Closes the switcher, brings shown row `row`'s project forward and unfolds its header; a row under "In other
    /// windows" moves its tabs here first.
    fn pick_project(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        let own = self.switcher_sections(cx).len();
        if row >= own {
            let tabs = self.switcher_others().get(row - own).map(|project| project.tabs.clone());
            self.close_popover(window, cx);
            if let (Some(tabs), Some(here)) = (tabs, self.windows.own.clone()) {
                for tab in &tabs {
                    if let Err(why) = super::windows::move_tab(&self.client, tab, super::windows::Target::Window(&here)) {
                        self.notice = Some(format!("moving the project's tabs here: {why}"));
                        break;
                    }
                }
                self.after_window_change(window, cx);
                let first = tabs.first().cloned();
                if let Some(tab) = first.and_then(|id| self.workspace.groups.iter().position(|group| group.layout.contains(&id)))
                {
                    let key = self.tab_project(tab);
                    self.unfold_project(key);
                    self.act(window, cx, move |this, _, _| this.select_tab(tab));
                }
            }
            return;
        }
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
            fields.insert("other_window".into(), json!(false));
            fields.insert("window_id".into(), json!(null));
            fields.insert("window_title".into(), json!(null));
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
        let others = self.switcher_others();
        if !others.is_empty() {
            rows = rows.child(
                div()
                    .px(px(t::SPACE_8))
                    .pt(px(t::SPACE_4))
                    .text_color(paint(colors.muted_foreground, 1.0))
                    .child(OTHER_HEADING),
            );
        }
        let own = shown.len();
        for (offset, project) in others.iter().enumerate() {
            let index = own + offset;
            let this = cx.entity();
            let detail = moves_words(project.tabs.len());
            let control = Control::new(Kind::MenuItem, FIRST_ROW_ID + index as u32, project.label.clone())
                .group(ROWS)
                .detail(super::side_tabs::escape(&project.window_title))
                .keys(detail.clone())
                .on_click(move |window, cx| {
                    this.update(cx, |this, cx| this.pick_project(index, window, cx));
                });
            let mut fields = Map::new();
            fields.insert("project".into(), json!(project.label));
            fields.insert("tabs".into(), json!(project.tabs.len()));
            fields.insert("needs_you".into(), json!(0));
            fields.insert("detail".into(), json!(detail));
            fields.insert("other_window".into(), json!(true));
            fields.insert("window_id".into(), json!(project.window_id));
            fields.insert("window_title".into(), json!(project.window_title));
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
        for index in own + others.len()..=self.workspace.groups.len() + self.other_projects.len() {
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
                    if this.popover.takes_typing(&this.kit, FIELD_ID, window)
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
