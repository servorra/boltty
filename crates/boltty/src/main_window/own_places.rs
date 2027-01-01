//! Tabs in the project or group the user chose, whatever folder they work in.
//!
//! A tab belongs to its folder's project until the user puts it elsewhere: into another project of the window, or into a
//! group of their own, which is nothing but a name its tabs share. The session server keeps the choice with the tab
//! (`tab_place`), so it stays through an update and a restart, and what is opened from the tab joins it there. Only the
//! place in the list changes: files, branch and changes stay those of the folder the tab works in, which its second line
//! names.
//!
//! A project's key is its top folder's path; a group's is its name after [`OWN_GROUP`], which no absolute path starts
//! with. A group is there as long as it has a tab.

use std::path::{Path, PathBuf};

use boltty_core::{OWN_GROUP, tab_name};
use boltty_state::{keys::Chord, list_selection::ListKey};
use gpui::{
    AnyElement, Bounds, Context, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, MouseButton,
    ParentElement, Pixels, Point, Styled, Window, div, point, px, size,
};
use serde_json::{Map, json};

use super::{MainWindow, chord_of, side_tabs::escape, tab_rename::TabRef};
use crate::{
    controls::{Control, Group, Kind},
    icons::Icon,
    popover::{Opener, Placement},
    request_log,
    text_field::{Look, TextField},
    tokens as t,
};

/// The list of places a tab can be moved to, in the window's popover.
pub(super) const SCREEN: &str = "move-to-project";
const ROWS: Group = Group::vertical("move-to-project");
const FIRST_ID: u32 = 1;
/// The control id of the field a group's name is typed in; tab names have the one before it.
const FIELD_ID: u32 = 7902;
/// What the menus and the palette call the two moves.
pub(super) const MOVE: &str = "Move to project\u{2026}";
pub(super) const BACK: &str = "Back to its folder's project";
const NEW_GROUP: &str = "New group\u{2026}";
/// Why the moves are greyed on a server that does not keep places.
pub(super) const OLD_SERVER: &str = "The session server is older; update it from the Boltty menu.";
/// The place for a new group below the list, while a tab is dragged: its height, and the gap above it.
const ZONE_HEIGHT: f32 = 38.0;
const ZONE_GAP: f32 = 8.0;
/// The longest folder a row shows whole; of a longer one it shows the last part.
const FOLDER_SHOWN: usize = 16;

/// A group's name being typed in its header.
struct Naming {
    /// The group's key while the name is typed.
    key: String,
    /// For a group just made: the tab it was made for, by a pane, and where that tab was.
    fresh: Option<(String, Option<String>)>,
    text: TextField,
    /// The field has had the keyboard once; losing it afterwards ends the naming.
    settled: bool,
}

/// One row of the list of places.
#[derive(Clone)]
enum Choice {
    Place { key: PathBuf, label: String },
    New,
}

struct List {
    tab: TabRef,
    rows: Vec<Choice>,
}

/// Where a dragged tab lands other than among its own project's tabs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Landing {
    /// In this project or group; with `on_head` on its header, so at its end.
    In { key: PathBuf, on_head: bool },
    NewGroup,
}

/// What the window keeps of the places between frames.
pub(super) struct OwnPlaces {
    /// The server keeps places.
    supported: bool,
    pub(super) field: FocusHandle,
    naming: Option<Naming>,
    list: Option<List>,
}

/// Whether `hello` comes from a server that keeps places.
fn keeps_places(hello: &serde_json::Value) -> bool {
    hello["capabilities"].as_array().is_some_and(|all| all.iter().any(|name| name == "tab_place"))
}

impl OwnPlaces {
    pub(super) fn new(hello: &serde_json::Value, field: FocusHandle) -> Self {
        Self { supported: keeps_places(hello), field, naming: None, list: None }
    }
}

/// The name of the group `key` stands for; None for a project's folder.
pub(super) fn group_name(key: &Path) -> Option<&str> {
    key.to_str()?.strip_prefix(OWN_GROUP)
}

/// What `key` is called: a group by its name, a project by its folder's.
pub(super) fn place_name(key: &Path) -> String {
    match group_name(key) {
        Some(name) => name.to_owned(),
        None => key.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default(),
    }
}

/// The key of the group called `name`.
fn group_key(name: &str) -> String {
    format!("{OWN_GROUP}{name}")
}

/// `folder` as a row shows it: whole, or a long one from its last part on.
pub(super) fn short_folder(folder: &str) -> String {
    match folder.trim_end_matches('/').rsplit_once('/') {
        Some((_, last)) if folder.chars().count() > FOLDER_SHOWN && !last.is_empty() => format!("\u{2026}/{last}"),
        _ => folder.to_owned(),
    }
}

/// "New group", or with the first number that makes it a name of its own among `taken` keys.
fn free_name(taken: &[PathBuf]) -> String {
    let free = |name: &String| !taken.iter().any(|key| group_name(key) == Some(name));
    std::iter::once("New group".to_owned())
        .chain((2..).map(|number| format!("New group {number}")))
        .find(free)
        .unwrap_or_default()
}

impl MainWindow {
    /// Whether tabs can be put elsewhere here: grouping is on and the server keeps places. A server may have been updated
    /// since the window last asked, so a no is asked again.
    pub(super) fn places_ready(&mut self) -> bool {
        if !self.grouped() {
            return false;
        }
        if !self.own_places.supported {
            let hello = request_log::exchange(&self.client, 3, "hello", &json!({})).unwrap_or_default();
            self.own_places.supported = keeps_places(&hello);
        }
        self.own_places.supported
    }

    /// [`Self::places_ready`] as last asked.
    pub(super) fn places_known(&self) -> bool {
        self.grouped() && self.own_places.supported
    }

    /// Whether the user put tab `index` where it is.
    pub(super) fn tab_placed(&self, index: usize) -> bool {
        self.workspace.groups.get(index).is_some_and(|group| group.place.is_some())
    }

    /// Asks the server to put the tab of `pane` in `place`, or back in its folder's project, and reads the tabs again.
    fn set_place(&mut self, pane: &str, place: Option<&str>, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        request_log::exchange(&self.client, 3, "tab_place", &json!({"tab_id": pane, "place": place}))
            .map_err(|error| format!("moving the tab: {}", error.message))?;
        self.sync(window, cx)
    }

    /// Puts tab `tab` in the project or group `key`: before its `at`-th tab, or at its end. Its own folder's project is no
    /// choice to remember: there it only goes back.
    pub(super) fn put_tab(&mut self, tab: usize, key: &Path, at: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pane) = self.tab_key(tab) else {
            return;
        };
        let place = key.to_string_lossy().into_owned();
        let home = self.tab_home(tab).as_deref() == Some(key);
        if let Err(why) = self.set_place(&pane, (!home).then_some(place.as_str()), window, cx) {
            self.notice = Some(why);
            cx.notify();
            return;
        }
        let key = Some(key.to_path_buf());
        self.unfold_project(key.clone());
        let mut sections: Vec<(Option<PathBuf>, Vec<usize>)> =
            self.project_sections(cx).into_iter().map(|section| (section.key, section.tabs)).collect();
        if let Some(tab) = self.tab_by_first_pane(&pane)
            && let Some((_, tabs)) = sections.iter_mut().find(|(other, _)| *other == key)
        {
            // `at` counted the project's tabs without this one.
            tabs.retain(|other| *other != tab);
            tabs.insert(at.unwrap_or(tabs.len()).min(tabs.len()), tab);
            let order: Vec<usize> = sections.into_iter().flat_map(|(_, tabs)| tabs).collect();
            self.apply_side_order(&order, window, cx);
        }
        cx.notify();
    }

    /// Puts tab `tab` back in its folder's project.
    pub(super) fn put_tab_back(&mut self, tab: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pane) = self.tab_key(tab)
            && let Err(why) = self.set_place(&pane, None, window, cx)
        {
            self.notice = Some(why);
        }
        let project = self.tab_project(tab);
        self.unfold_project(project);
        cx.notify();
    }

    // ---------------------------------------------------------------- a group's name

    /// Makes a group for tab `tab` and asks for its name in its header.
    pub(super) fn new_group_for(&mut self, tab: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pane) = self.tab_key(tab) else {
            return;
        };
        let before = self.workspace.groups[tab].place.clone();
        let key = group_key(&free_name(&self.places_here(cx)));
        if let Err(why) = self.set_place(&pane, Some(&key), window, cx) {
            self.notice = Some(why);
            cx.notify();
            return;
        }
        self.unfold_project(Some(PathBuf::from(&key)));
        self.name_group(key, Some((pane, before)), window, cx);
    }

    /// Opens the name field in the header of group `key`.
    pub(super) fn name_group(
        &mut self,
        key: String,
        fresh: Option<(String, Option<String>)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_popover(window, cx);
        let text = TextField::default();
        if fresh.is_none() {
            text.set(group_name(Path::new(&key)).unwrap_or_default());
            text.select_all();
        }
        self.own_places.naming = Some(Naming { key, fresh, text, settled: false });
        window.focus(&self.own_places.field, cx);
        cx.notify();
    }

    /// Ends the naming. Saved, every tab of the group goes to the new name; else a group just made goes away again.
    /// An empty name, or one another group has, is not taken: Enter (`stay`) leaves the field open.
    fn finish_naming(&mut self, save: bool, stay: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(naming) = self.own_places.naming.take() else {
            return;
        };
        let name = tab_name::clean(&naming.text.text()).filter(|_| save);
        let old = PathBuf::from(&naming.key);
        let new = name.as_deref().map(group_key);
        let taken = new
            .as_deref()
            .is_some_and(|new| new != naming.key && self.places_here(cx).iter().any(|key| key == Path::new(new)));
        if taken {
            self.notice = Some(format!("There is a group {} already.", escape(name.as_deref().unwrap_or_default())));
        }
        if save && stay && (new.is_none() || taken) {
            self.own_places.naming = Some(naming);
            cx.notify();
            return;
        }
        let done = match (new.filter(|_| !taken), naming.fresh) {
            (Some(new), _) if new == naming.key => Ok(()),
            (Some(new), _) => {
                self.unfold_project(Some(PathBuf::from(&new)));
                self.move_all(&old, Some(&new), window, cx)
            }
            (None, Some((pane, before))) => self.set_place(&pane, before.as_deref(), window, cx),
            (None, None) => Ok(()),
        };
        if let Err(why) = done {
            self.notice = Some(why);
        }
        if stay {
            self.focus_active_pane(window, cx);
        }
        cx.notify();
    }

    /// Puts every tab of `key` in `place`, or back in its folder's project.
    fn move_all(&mut self, key: &Path, place: Option<&str>, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let panes: Vec<String> = (0..self.workspace.groups.len())
            .filter(|&tab| self.tab_project(tab).as_deref() == Some(key))
            .filter_map(|tab| self.tab_key(tab))
            .collect();
        panes.iter().try_for_each(|pane| self.set_place(pane, place, window, cx))
    }

    /// Breaks group `key` up: its tabs go back to their folders' projects.
    pub(super) fn break_up_group(&mut self, key: &Path, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(why) = self.move_all(key, None, window, cx) {
            self.notice = Some(why);
        }
        cx.notify();
    }

    /// The projects and groups the window shows, in their order.
    fn places_here(&self, cx: &gpui::App) -> Vec<PathBuf> {
        self.project_sections(cx).into_iter().filter_map(|section| section.key).collect()
    }

    /// Keys while the name field has the keyboard. True when taken.
    pub(super) fn group_name_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.own_places.naming.is_none() || !self.own_places.field.is_focused(window) {
            return false;
        }
        match event.keystroke.key.as_str() {
            "enter" => self.finish_naming(true, true, window, cx),
            "escape" => self.finish_naming(false, true, window, cx),
            "tab" => {}
            _ => {
                let field = self.own_places.naming.as_ref().map(|naming| naming.text.clone());
                if let Some(told) = field.and_then(|field| field.key(event, cx)) {
                    self.field_told(told, cx);
                }
                cx.notify();
            }
        }
        true
    }

    /// Called before each frame: a field that lost the keyboard (a click elsewhere) keeps a name that can be kept.
    pub(super) fn settle_group_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focused = self.own_places.field.is_focused(window);
        let Some(naming) = self.own_places.naming.as_mut() else {
            return;
        };
        if focused {
            naming.settled = true;
        } else if naming.settled {
            self.finish_naming(true, false, window, cx);
        }
    }

    /// What of the naming the side tabs draw, for their cache.
    pub(super) fn hash_group_name(&self, hasher: &mut impl std::hash::Hasher) {
        use std::hash::Hash as _;
        let naming = self.own_places.naming.as_ref();
        naming.map(|naming| (&naming.key, naming.text.seen(), naming.settled)).hash(hasher);
    }

    /// The name field in the header of `key`, `width` wide, while that group is being named.
    pub(super) fn group_name_field(
        &self,
        key: Option<&Path>,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let naming = self.own_places.naming.as_ref().filter(|naming| key == Some(Path::new(&naming.key)))?;
        let (colors, record) = (&self.colors, self.kit.record());
        let look = Look {
            selected: colors.muted,
            caret: (t::hairline(window.scale_factor()), t::CARET_HEIGHT),
            placeholder: Some(("Name of the group".into(), colors.muted_foreground)),
            ..Look::new("group-name", super::SCREEN, Some(FIELD_ID), colors, record)
        }
        .typed_with(Some(self.own_places.field.clone()));
        let mut fields = Map::new();
        fields.insert("text".into(), json!(escape(&naming.text.text())));
        let field = Control::new(Kind::Field, FIELD_ID, "Group name")
            .focus(self.own_places.field.clone())
            .height(t::SIDE_FILTER_HEIGHT)
            .width(width);
        let tell = Self::field_tell(cx, |_, _, _| ());
        let field = naming.text.clone().into_control_with(field, look, tell, |line| {
            div()
                .relative()
                .w_full()
                .child(line)
                .child(record.landmark_with_fields("group-name-field", 0, fields))
                .into_any_element()
        });
        // A press on the field is not one on the header, which would fold the group or drag it.
        Some(
            div()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(self.kit.build(super::SCREEN, field, window, cx))
                .into_any_element(),
        )
    }

    // ---------------------------------------------------------------- dragging a tab there

    /// The place for a new group while a tab is dragged: below the list, or at its foot when the list is longer.
    pub(super) fn new_group_zone(&self) -> Option<Bounds<Pixels>> {
        if !self.grouped() || !self.own_places.supported {
            return None;
        }
        let list = self.side.scroll.bounds();
        let end = self.side.laid.iter().filter_map(|laid| self.laid_box(laid)).map(|span| span.origin.y + span.size.height);
        let below = end.fold(list.origin.y, Pixels::max) + px(ZONE_GAP);
        let lowest = list.origin.y + list.size.height - px(ZONE_HEIGHT + t::SPACE_4);
        Some(Bounds::new(
            point(list.origin.x + px(t::SPACE_4), below.min(lowest)),
            size(list.size.width - px(2.0 * t::SPACE_4), px(ZONE_HEIGHT)),
        ))
    }

    // ---------------------------------------------------------------- the list of places

    /// Opens the list of the window's other projects and groups at `at`, for tab `tab`.
    pub(super) fn open_places(&mut self, tab: usize, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if !self.places_ready() {
            return;
        }
        let Some(held) = self.tab_ref(tab) else {
            return;
        };
        let here = self.tab_project(tab);
        let mut rows: Vec<Choice> = self
            .project_sections(cx)
            .into_iter()
            .filter(|section| section.key != here)
            .filter_map(|section| Some(Choice::Place { key: section.key?, label: section.label }))
            .collect();
        rows.push(Choice::New);
        let pane = self.workspace.groups[tab].focus.clone();
        // The keyboard goes to the pane first, so Escape gives it back there.
        let focus = self.focus_menu_pane(tab, &pane, window, cx);
        self.popover.open(SCREEN, Opener::point(at, focus), Placement::Beside, window, cx);
        self.popover.restart_list(rows.len());
        self.own_places.list = Some(List { tab: held, rows });
        cx.notify();
    }

    /// The palette's Move tab to project…: the list opens over the middle of the window.
    pub(super) fn open_places_for_shown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = window.viewport_size();
        let at = point((view.width - px(t::MENU_WIDTH)) / 2.0, view.height / 4.0);
        self.open_places(self.workspace.active, at, window, cx);
    }

    /// The list's rows in the popover, over a backdrop that closes it on a press outside.
    pub(super) fn places_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Some(list) = self.own_places.list.as_ref() else {
            self.close_popover(window, cx);
            return None;
        };
        let selected = self.popover.selected_row().filter(|_| self.popover.holds_keyboard(window));
        let mut rows = div().flex().flex_col().w(px(t::MENU_WIDTH)).p(px(t::POPOVER_PADDING)).text_size(px(t::TEXT_UI));
        for (index, choice) in list.rows.clone().into_iter().enumerate() {
            let this = cx.entity();
            let (label, icon) = match choice {
                Choice::Place { key, label } => {
                    (label, if group_name(&key).is_some() { Icon::OwnGroup } else { Icon::Folder })
                }
                Choice::New => (NEW_GROUP.to_owned(), Icon::Plus),
            };
            let control = Control::new(Kind::MenuItem, FIRST_ID + index as u32, label)
                .icon(icon)
                .group(ROWS)
                .checked(selected == Some(index))
                .on_click(move |window, cx| this.update(cx, |this, cx| this.pick_place(index, window, cx)));
            rows = rows.child(self.kit.build(SCREEN, control, window, cx));
        }
        let (keys, closer, backdrop) = (cx.entity(), cx.entity(), cx.entity());
        let card = self.popover.element(
            &self.kit,
            &self.colors,
            rows.into_any_element(),
            move |event, window, cx| {
                if let Some(chord) = chord_of(&event.keystroke) {
                    keys.update(cx, |this, cx| this.places_key(chord, window, cx));
                }
            },
            move |window, cx| closer.update(cx, |this, cx| this.close_places(window, cx)),
            window,
        )?;
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .occlude()
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    backdrop.update(cx, |this, cx| this.close_places(window, cx));
                })
                .child(card)
                .into_any_element(),
        )
    }

    fn places_key(&mut self, chord: Chord, window: &mut Window, cx: &mut Context<Self>) {
        // A row with the keyboard takes its own Enter and Space.
        if !self.popover.holds_keyboard(window) {
            return;
        }
        match self.popover.list_key(chord) {
            ListKey::Moved => {
                cx.stop_propagation();
                cx.notify();
            }
            ListKey::Pick(index) => {
                cx.stop_propagation();
                self.pick_place(index, window, cx);
            }
            ListKey::Ignored => {}
        }
    }

    fn close_places(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.own_places.list = None;
        if self.popover.screen() == Some(SCREEN) {
            self.close_popover(window, cx);
        }
    }

    fn pick_place(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let list = self.own_places.list.take();
        self.close_places(window, cx);
        let Some(list) = list else {
            return;
        };
        let Some(tab) = self.tab_of(&list.tab) else {
            return;
        };
        match list.rows.get(index) {
            Some(Choice::Place { key, .. }) => self.put_tab(tab, key, None, window, cx),
            Some(Choice::New) => self.new_group_for(tab, window, cx),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_folder_shows_its_last_part() {
        assert_eq!(short_folder("~/git/boltty"), "~/git/boltty");
        assert_eq!(short_folder("~/work/of/last/year/gate-tools"), "\u{2026}/gate-tools");
        assert_eq!(short_folder("/a-single-very-long-folder-name/"), "\u{2026}/a-single-very-long-folder-name");
        assert_eq!(short_folder(""), "");
    }

    #[test]
    fn a_new_group_gets_a_name_no_other_has() {
        let keys = |names: &[&str]| names.iter().map(PathBuf::from).collect::<Vec<_>>();
        assert_eq!(free_name(&keys(&["/git/alpha"])), "New group");
        assert_eq!(free_name(&keys(&[":New group", ":New group 3"])), "New group 2");
        assert_eq!((group_name(Path::new(":x")), group_name(Path::new("/x"))), (Some("x"), None));
    }
}
