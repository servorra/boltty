//! Renaming tabs (the pane diff and rename mockup, "Rules: renaming tabs"): two clicks on a tab's title, F2 on a side
//! row, Ctrl+Shift+R anywhere, or "Rename tab" in the tab's menu or the palette put a field in the title's place. Enter
//! saves, Esc cancels, a click elsewhere saves only a changed text. The name is saved by the session server (the owner
//! request `tab_rename`), which cleans it, so the field and the socket API keep the same thing.

use std::collections::BTreeMap;

use boltty_state::keys::{Action, Chord, Key};
use boltty_state::list_selection::ListKey;
use gpui::{
    AnyElement, App, Context, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    MouseButton, ParentElement, Pixels, Point, Styled, Window, div, px,
};
use serde_json::{Map, json};

use super::{MainWindow, chord_of, side_tabs::escape};
use crate::{
    controls::{Control, Group, Kind},
    icons::Icon,
    popover::{Opener, Placement},
    text_field::{Look, TextField},
    tokens as t,
};

/// The tab menu's screen name in the control record.
pub(super) const MENU_SCREEN: &str = "tab-menu";
const MENU_ROWS: Group = Group::vertical("tab-menu-rows");
const MENU_FIRST_ID: u32 = 1;
/// The rename field's id on the main window's screen (the side filter's is 6990).
pub(super) const FIELD_ID: u32 = 6991;

/// A tab held across frames by its panes: another owner may close or move tabs while a field or a menu is open, or
/// before a row's button is clicked.
#[derive(Clone)]
pub(super) struct TabRef {
    /// The focused pane first, then the tab's panes.
    panes: Vec<String>,
    /// Where the tab was, for the planted fault `rename-follows-index`.
    place: usize,
}

/// Where the tab that held `panes` is now: the first of them still in a tab says it. None when all have closed.
fn place_of(groups: &[boltty_core::WorkspaceGroup], panes: &[String]) -> Option<usize> {
    panes
        .iter()
        .find_map(|pane| groups.iter().position(|group| group.layout.contains(pane)))
}

/// What the status line says where a folded side column leaves no title to put the name field in.
const TOO_NARROW: &str = "Side tabs are too narrow to rename here; widen them.";

/// A rename in progress.
struct Open {
    tab: TabRef,
    /// The name's field.
    text: TextField,
    /// What the title read when the field opened: saving the same text saves nothing, so the tab keeps updating.
    original: String,
    /// The field has had the keyboard once; losing it afterwards ends the rename.
    settled: bool,
}

/// What a menu row does.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Item {
    Rename,
    Automatic,
    /// Puts the command that attaches to the session from a terminal on the clipboard.
    CopyAttach,
    /// Detaches every other client showing the session.
    DetachOthers,
    /// Opens the list of projects and groups to put the tab in (own_places.rs).
    MoveToProject,
    /// Puts it back in its folder's project.
    BackToFolder,
    /// Moves the tab into a new window of its own (windows.rs).
    MoveToNewWindow,
    /// Opens the list of the other open windows to move the tab into.
    MoveToWindow,
    /// The same two for the tab's whole project (project_move.rs), with tabs on top, where no header has them.
    ProjectToNewWindow,
    ProjectToWindow,
}

impl Item {
    fn label(self) -> &'static str {
        match self {
            Self::Rename => "Rename tab",
            Self::Automatic => "Use automatic name",
            Self::CopyAttach => "Copy attach command",
            Self::DetachOthers => "Detach other clients",
            Self::MoveToProject => super::own_places::MOVE,
            Self::BackToFolder => super::own_places::BACK,
            Self::MoveToNewWindow => "Move tab to new window",
            Self::MoveToWindow => "Move tab to window",
            Self::ProjectToNewWindow => super::project_move::TO_NEW,
            Self::ProjectToWindow => super::project_move::TO_WINDOW,
        }
    }
}

/// The open tab menu.
struct Menu {
    tab: TabRef,
    rows: Vec<Item>,
    selected: usize,
    /// Where it opened, where Move tab to window's list opens too.
    at: Point<Pixels>,
}

/// What the window keeps of renaming between frames.
pub(super) struct State {
    pub(super) field: FocusHandle,
    open: Option<Open>,
    menu: Option<Menu>,
    /// The tab a title was last released on, with the place, for telling a second click on the same tab (a click on
    /// another tab is not one).
    last_click: Option<(usize, Point<Pixels>)>,
    /// The names the window found saved when it started, hidden by the planted fault `name-window-only`.
    startup: Option<BTreeMap<String, String>>,
    /// The title last given to the window, so it is set only when it changes.
    window_title: String,
}

impl State {
    pub(super) fn new(field: FocusHandle) -> Self {
        Self {
            field,
            open: None,
            menu: None,
            last_click: None,
            startup: None,
            window_title: String::new(),
        }
    }
}

impl MainWindow {
    /// Hashes the rename and tab-menu state without allocating, for cheap side-tab cache checks.
    pub(super) fn hash_rename_key(&self, hasher: &mut impl std::hash::Hasher) {
        use std::hash::Hash as _;
        self.hash_group_name(hasher);
        match &self.rename.open {
            Some(open) => {
                1u8.hash(hasher);
                self.tab_of(&open.tab).hash(hasher);
                open.text.seen().hash(hasher);
                open.settled.hash(hasher);
            }
            None => 0u8.hash(hasher),
        }
        match &self.rename.menu {
            Some(menu) => {
                1u8.hash(hasher);
                self.tab_of(&menu.tab).hash(hasher);
                menu.selected.hash(hasher);
            }
            None => 0u8.hash(hasher),
        }
    }

    /// Hashes rename state affecting only tab `index`, so typing a rename invalidates only that tab's row.
    pub(super) fn hash_rename_for_tab(&self, index: usize, hasher: &mut impl std::hash::Hasher) {
        use std::hash::Hash as _;
        match &self.rename.open {
            Some(open) if self.tab_of(&open.tab) == Some(index) => {
                1u8.hash(hasher);
                open.text.seen().hash(hasher);
                open.settled.hash(hasher);
            }
            _ => 0u8.hash(hasher),
        }
    }

    /// The rename as a side tab's row draws it, for the side tabs' cache key: the tab, the text typed so far and
    /// whether it is all selected; and which tab's menu is open, at which row.
    pub(super) fn rename_cache_key(&self) -> String {
        let open = self.rename.open.as_ref().map(|open| {
            (
                self.tab_of(&open.tab),
                open.text.seen(),
                open.settled,
            )
        });
        let menu = self
            .rename
            .menu
            .as_ref()
            .map(|menu| (self.tab_of(&menu.tab), menu.selected));
        format!("{open:?} {menu:?}")
    }

    /// The tab whose title is being renamed.
    pub(super) fn renaming(&self) -> Option<usize> {
        self.rename.open.as_ref().and_then(|open| self.tab_of(&open.tab))
    }

    /// Holds tab `index` for later; None without such a tab.
    pub(super) fn tab_ref(&self, index: usize) -> Option<TabRef> {
        let group = self.workspace.groups.get(index)?;
        let mut panes = vec![group.focus.clone()];
        panes.extend(group.layout.leaves());
        Some(TabRef { panes, place: index })
    }

    /// Where the held tab is now; None when it was closed.
    pub(super) fn tab_of(&self, tab: &TabRef) -> Option<usize> {
        let groups = &self.workspace.groups;
        if self.kit.record().faults().is("rename-follows-index") {
            return (tab.place < groups.len()).then_some(tab.place);
        }
        place_of(groups, &tab.panes)
    }

    /// The held tab as it is now, with the panes it has now; None when it was closed.
    pub(super) fn held_tab(&self, tab: &TabRef) -> Option<&boltty_core::WorkspaceGroup> {
        self.workspace.groups.get(self.tab_of(tab)?)
    }

    /// Whether tab `index` has a saved name.
    pub(super) fn tab_named(&self, index: usize) -> bool {
        self.workspace
            .groups
            .get(index)
            .is_some_and(|group| group.name.is_some())
            && !self.name_hidden(index)
            && !self.os_title_wins(index)
    }

    /// The planted `name-window-only` hides the names that were saved before this window started.
    fn name_hidden(&self, index: usize) -> bool {
        let Some(group) = self.workspace.groups.get(index) else {
            return false;
        };
        self.kit.record().faults().name_window_only()
            && self
                .rename
                .startup
                .as_ref()
                .is_some_and(|names| names.get(&group.focus) == group.name.as_ref())
    }

    /// The planted `osc-overwrites-name` lets a title a program set replace the name.
    fn os_title_wins(&self, index: usize) -> bool {
        let Some(group) = self.workspace.groups.get(index) else {
            return false;
        };
        self.kit.record().faults().osc_overwrites_name()
            && self.status.titles.get(&group.focus) != self.status.folders.get(&group.focus).map(|f| escape(f)).as_ref()
    }

    /// The first look at the saved names (for the planted `name-window-only`).
    pub(super) fn remember_startup_names(&mut self) {
        if self.rename.startup.is_none() {
            self.rename.startup = Some(
                self.workspace
                    .groups
                    .iter()
                    .filter_map(|group| Some((group.focus.clone(), group.name.clone()?)))
                    .collect(),
            );
        }
    }

    /// Opens the field over tab `tab`'s title, with all of it selected. With the side column folded to icons, by
    /// the user or in a narrow window, there is no title: nothing opens and the status line says why.
    pub(super) fn start_rename(&mut self, tab: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(held) = self.tab_ref(tab) else {
            return;
        };
        self.close_popover(window, cx);
        if self.vertical() && self.side_folded() && !self.kit.record().faults().is("rename-folded-opens-field") {
            self.notice = Some(TOO_NARROW.into());
            self.finished = None;
            cx.notify();
            return;
        }
        if self.vertical() {
            self.scroll_side_to_tab(tab, window);
        }
        let title = self.tab_title(tab);
        let text = TextField::default();
        text.set(&title);
        text.select_all();
        self.rename.open = Some(Open {
            tab: held,
            text,
            original: title,
            settled: false,
        });
        window.focus(&self.rename.field, cx);
        cx.notify();
    }

    /// Ends the rename: the text is saved when `save` is set and it was changed.
    pub(super) fn finish_rename(
        &mut self,
        save: bool,
        give_back: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(open) = self.rename.open.take() else {
            return;
        };
        if save
            && open.text.text() != open.original
            && let Some(tab) = self.tab_of(&open.tab)
        {
            self.set_tab_name(tab, Some(open.text.text()), window, cx);
        }
        if give_back {
            self.focus_active_pane(window, cx);
        }
        cx.notify();
    }

    /// Asks the server to name (or, with None, un-name) tab `tab`, then reads the workspace back.
    fn set_tab_name(&mut self, tab: usize, name: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pane) = self.workspace.groups.get(tab).map(|group| group.focus.clone()) else {
            return;
        };
        let reply = self
            .client
            .exchange(3, "tab_rename", &json!({"tab_id": pane, "name": name}));
        self.notice = match reply {
            Ok(_) => self.sync(window, cx).err().filter(|_| !self.reconnect_due()),
            Err(error) => Some(format!("renaming the tab: {}", error.message)),
        };
    }

    /// Called before each frame: a rename whose field lost the keyboard (a click elsewhere) ends, saving a changed
    /// text. One whose tab was closed ends and names nothing; its field keeps the keyboard, so that what was being
    /// typed for the name does not reach a shell.
    pub(super) fn settle_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settle_group_name(window, cx);
        let focused = self.rename.field.is_focused(window);
        if self.rename.open.is_some() && self.renaming().is_none() {
            self.rename.open = None;
            cx.notify();
        }
        let Some(open) = self.rename.open.as_mut() else {
            return;
        };
        if focused {
            open.settled = true;
        } else if open.settled {
            self.finish_rename(true, false, window, cx);
        }
    }

    /// Keys while the field has the keyboard, and F2 on a side row. True when taken.
    pub(super) fn rename_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.group_name_key(event, window, cx) {
            return true;
        }
        let keystroke = &event.keystroke;
        let modifiers = &keystroke.modifiers;
        if self.rename.open.is_none() {
            if keystroke.key == "f2"
                && !modifiers.control
                && !modifiers.alt
                && !modifiers.shift
                && !modifiers.platform
                && let Some(tab) = self.side_keyboard_tab(window, cx)
            {
                self.start_rename(tab, window, cx);
                return true;
            }
            return false;
        }
        if !self.rename.field.is_focused(window) {
            return false;
        }
        let faulty = self.kit.record().faults().field_keys_to_pane();
        match keystroke.key.as_str() {
            "enter" => {
                self.finish_rename(true, true, window, cx);
                return true;
            }
            "escape" => {
                self.finish_rename(false, true, window, cx);
                return true;
            }
            "tab" => return true,
            // A key that is not the field's does nothing; Stop agents and the like are handled before this.
            _ => {
                let field = self.rename.open.as_ref().map(|open| open.text.clone());
                if let Some(told) = field.and_then(|field| field.key(event, cx)) {
                    self.field_told(told, cx);
                }
            }
        }
        if faulty
            && let Some(text) = event.keystroke.key_char.as_deref()
            && let Some(pane) = self.focused_pane(window, cx)
        {
            let _ = self.client.input(&pane, text.as_bytes());
        }
        cx.notify();
        true
    }

    /// A press released on tab `tab`'s title at `at`, the `count`-th of a quick series: a second one on the same tab
    /// starts the rename. True when it did, which keeps the click from also selecting the tab.
    pub(super) fn title_released(
        &mut self,
        tab: usize,
        count: usize,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let previous = self.rename.last_click.replace((tab, at));
        let same_tab = previous.is_some_and(|(before, _)| {
            before == tab || self.kit.record().faults().rename_on_cross_click()
        });
        if count >= 2 && same_tab {
            self.rename.last_click = None;
            self.start_rename(tab, window, cx);
            return true;
        }
        false
    }

    /// The field in a title's place, `width` wide, with the record's `tab-rename-field` landmark.
    pub(super) fn rename_field(&self, width: f32, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.rename.open.as_ref()?;
        let colors = &self.colors;
        let record = self.kit.record();
        let look = Look {
            selected: colors.muted,
            caret: (t::hairline(window.scale_factor()), t::CARET_HEIGHT),
            ..Look::new("rename", super::SCREEN, Some(FIELD_ID), colors, record)
        }
        .typed_with(Some(self.rename.field.clone()));
        let mut fields = Map::new();
        fields.insert("text".into(), json!(escape(&open.text.text())));
        fields.insert("selected".into(), json!(open.text.all_selected()));
        let field = Control::new(Kind::Field, FIELD_ID, "Tab name")
            .focus(self.rename.field.clone())
            .height(t::SIDE_FILTER_HEIGHT)
            .width(width);
        let tell = Self::field_tell(cx, |_, _, _| ());
        let field = open.text.clone().into_control_with(field, look, tell, |line| {
            div()
                .relative()
                .w_full()
                .child(line)
                .child(record.landmark_with_fields("tab-rename-field", 0, fields))
                .into_any_element()
        });
        let built = self.kit.build(super::SCREEN, field, window, cx);
        // A press on the field is the field's: it must not also press the tab around it, whose click on a release
        // anywhere over the tab would select it and end the rename. The planted fault `rename-ends-on-drag-out` lets
        // the press through to the tab.
        if self.kit.record().faults().rename_ends_on_drag_out() {
            return Some(built);
        }
        Some(
            div()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(built)
                .into_any_element(),
        )
    }

    /// Writes the field's landmark as absent while no rename is open.
    pub(super) fn rename_field_absent(&self) {
        if self.rename.open.is_none() {
            self.kit.record().landmark_absent("tab-rename-field", 0);
        }
        // The palette's rows are written absent while it is closed.
        if self.popover.screen() != Some("palette") {
            for place in 0..t::PALETTE_VISIBLE_ROWS {
                self.kit.record().landmark_absent("palette-row", place as u32);
            }
        }
    }

    /// The tab whose context menu is currently open, if any.
    pub(super) fn menu_tab(&self) -> Option<usize> {
        self.rename
            .menu
            .as_ref()
            .and_then(|menu| self.tab_of(&menu.tab))
    }

    // ---------------------------------------------------------------- the tab's menu

    /// Opens the tab menu over tab `tab` at `at`.
    pub(super) fn open_tab_menu(&mut self, tab: usize, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(held) = self.tab_ref(tab) else {
            return;
        };
        let mut rows = vec![Item::Rename];
        if self.tab_named(tab) {
            rows.push(Item::Automatic);
        }
        if self.grouped() {
            self.places_ready();
            rows.push(Item::MoveToProject);
            if self.tab_placed(tab) {
                rows.push(Item::BackToFolder);
            }
        }
        if self.live.session_menu_entries {
            rows.extend([Item::CopyAttach, Item::DetachOthers]);
        }
        if self.windows.entries() != super::windows::Entries::Hidden {
            self.windows.refresh(&self.client);
            rows.extend([Item::MoveToNewWindow, Item::MoveToWindow]);
            if !self.vertical() && self.projects_move() && self.tab_project(tab).is_some() {
                rows.extend([Item::ProjectToNewWindow, Item::ProjectToWindow]);
            }
        }
        // The keyboard goes to the pane first, so Escape gives it back there.
        let pane = self.workspace.groups[tab].focus.clone();
        let pane = self.focus_menu_pane(tab, &pane, window, cx);
        self.popover.open(MENU_SCREEN, Opener::point(at, pane), Placement::Beside, window, cx);
        self.rename.menu = Some(Menu { tab: held, rows, selected: 0, at });
        cx.notify();
    }

    /// The menu's rows inside the popover, over a backdrop that takes a press outside it.
    pub(super) fn tab_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Some(menu) = self
            .rename
            .menu
            .as_ref()
            .filter(|menu| self.tab_of(&menu.tab).is_some())
        else {
            self.close_popover(window, cx);
            return None;
        };
        let selected = self.popover.holds_keyboard(window).then_some(menu.selected);
        let mut rows = div()
            .flex()
            .flex_col()
            .w(px(t::MENU_WIDTH))
            .p(px(t::POPOVER_PADDING))
            .text_size(px(t::TEXT_UI));
        let items = menu.rows.clone();
        for (index, item) in items.into_iter().enumerate() {
            let this = cx.entity();
            let mut control = Control::new(Kind::MenuItem, MENU_FIRST_ID + index as u32, item.label())
                .icon(match item {
                    Item::Rename => Icon::Edit,
                    Item::Automatic => Icon::Reset,
                    Item::CopyAttach => Icon::Copy,
                    Item::DetachOthers => Icon::Hidden,
                    Item::MoveToProject => Icon::Folder,
                    Item::BackToFolder => Icon::Reset,
                    Item::MoveToNewWindow | Item::ProjectToNewWindow => Icon::Plus,
                    Item::MoveToWindow | Item::ProjectToWindow => Icon::ChevronRight,
                })
                .group(MENU_ROWS)
                .checked(selected == Some(index))
                .on_click(move |window, cx| {
                    this.update(cx, |this, cx| this.pick_tab_menu(index, window, cx));
                });
            if item == Item::Rename
                && let Some(chord) = boltty_state::keys::chords_for(Action::RenameTab).next()
            {
                control = control.keys(chord.label());
            }
            // With `detached_window = "never"` nobody is detached: the row stays, greyed out, and says why.
            if item == Item::DetachOthers && !self.live.detach_others {
                control = control.enabled(false).tooltip(super::sessions::NEVER_DETACH);
            }
            if item == Item::MoveToProject {
                control = control.record_field("submenu", serde_json::json!(true));
                if !self.places_ready() {
                    control = control.enabled(false).tooltip(super::own_places::OLD_SERVER);
                }
            }
            let to_window = matches!(item, Item::MoveToWindow | Item::ProjectToWindow);
            if to_window || matches!(item, Item::MoveToNewWindow | Item::ProjectToNewWindow) {
                if let super::windows::Entries::Greyed(why) = self.windows.entries() {
                    control = control.enabled(false).tooltip(why);
                } else if to_window && self.windows.others().is_empty() {
                    control = control.enabled(false).tooltip("No other window is open.");
                }
            }
            if to_window {
                control = control.record_field("submenu", serde_json::json!(true));
            }
            rows = rows.child(self.kit.build(MENU_SCREEN, control, window, cx));
        }
        let keys = cx.entity();
        let closer = cx.entity();
        let card = self.popover.element(
            &self.kit,
            &self.colors,
            rows.into_any_element(),
            move |event, window, cx| {
                let Some(chord) = chord_of(&event.keystroke) else {
                    return;
                };
                keys.update(cx, |this, cx| this.tab_menu_key(chord, window, cx));
            },
            move |window, cx| closer.update(cx, |this, cx| this.close_tab_menu(window, cx)),
            window,
        )?;
        let backdrop = cx.entity();
        let dismiss = move |window: &mut Window, cx: &mut App| {
            backdrop.update(cx, |this, cx| this.close_tab_menu(window, cx));
        };
        let dismiss_left = dismiss.clone();
        let dismiss_middle = dismiss.clone();
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .occlude()
                .on_mouse_down(MouseButton::Left, move |_, window, cx| dismiss_left(window, cx))
                .on_mouse_down(MouseButton::Middle, move |_, window, cx| dismiss_middle(window, cx))
                .on_mouse_down(MouseButton::Right, move |_, window, cx| dismiss(window, cx))
                .child(card)
                .into_any_element(),
        )
    }

    /// Up and Down move the menu's selection, Enter runs the selected row.
    fn tab_menu_key(&mut self, chord: Chord, window: &mut Window, cx: &mut Context<Self>) {
        // A row with the keyboard takes its own Enter and Space.
        if !self.popover.holds_keyboard(window) {
            return;
        }
        let Some(menu) = self.rename.menu.as_mut() else {
            return;
        };
        let count = menu.rows.len();
        let key = match chord.key {
            Key::Up => ListKey::Moved,
            Key::Down => ListKey::Moved,
            Key::Enter => ListKey::Pick(menu.selected),
            _ => ListKey::Ignored,
        };
        match key {
            ListKey::Moved => {
                menu.selected = if chord.key == Key::Down {
                    (menu.selected + 1) % count
                } else {
                    (menu.selected + count - 1) % count
                };
                cx.stop_propagation();
                cx.notify();
            }
            ListKey::Pick(index) => {
                cx.stop_propagation();
                self.pick_tab_menu(index, window, cx);
            }
            ListKey::Ignored => {}
        }
    }

    fn close_tab_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.rename.menu = None;
        if self.popover.screen() == Some(MENU_SCREEN) {
            self.close_popover(window, cx);
        }
    }

    /// Closes the menu, then runs the row.
    fn pick_tab_menu(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.rename.menu.take() else {
            return;
        };
        if self.popover.screen() == Some(MENU_SCREEN) {
            self.close_popover(window, cx);
        }
        let Some(tab) = self.tab_of(&menu.tab) else {
            return;
        };
        match menu.rows.get(index) {
            Some(Item::Rename) => self.start_rename(tab, window, cx),
            Some(Item::Automatic) => {
                self.set_tab_name(tab, None, window, cx);
                cx.notify();
            }
            Some(Item::CopyAttach) => self.copy_attach_command(tab, cx),
            Some(Item::DetachOthers) if self.live.detach_others => self.detach_other_clients(tab, cx),
            Some(Item::DetachOthers) => {}
            Some(Item::MoveToProject) => self.open_places(tab, menu.at, window, cx),
            Some(Item::BackToFolder) => self.put_tab_back(tab, window, cx),
            Some(Item::MoveToNewWindow) => self.move_tab_to_window(tab, None, window, cx),
            Some(Item::MoveToWindow) => {
                self.open_move_to_window(super::windows::What::Tab(tab), tab, menu.at, window, cx);
            }
            Some(Item::ProjectToNewWindow) => self.move_project_of(tab, None, window, cx),
            Some(Item::ProjectToWindow) => {
                if let Some(key) = self.tab_project(tab) {
                    self.open_move_to_window(super::windows::What::Project(key), tab, menu.at, window, cx);
                }
            }
            None => {}
        }
    }

    /// The window's title, kept in step with the active tab: its name, else its automatic title. The planted
    /// `window-title-auto` uses the automatic title always.
    pub(super) fn update_window_title(&mut self, window: &mut Window) {
        let tab = self.workspace.active;
        let title = if self.kit.record().faults().window_title_auto() {
            self.tab_auto_title(tab)
        } else {
            self.tab_title(tab)
        };
        // A window on an instance but main is titled by its instance (instance.rs).
        let title = self.instance_title().unwrap_or_else(|| format!("{title} - Boltty"));
        if title != self.rename.window_title {
            window.set_window_title(&title);
            self.rename.window_title = title;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::place_of;
    use boltty_core::{
        WorkspaceGroup,
        layout::{Axis, Layout},
    };

    fn tab(panes: &[&str]) -> WorkspaceGroup {
        let mut layout = Layout::Leaf(panes[0].to_owned());
        for pane in &panes[1..] {
            layout = Layout::Split {
                axis: Axis::Columns,
                ratio: 0.5,
                first: Box::new(layout),
                second: Box::new(Layout::Leaf((*pane).to_owned())),
            };
        }
        WorkspaceGroup { layout, focus: panes[0].to_owned(), name: None, place: None }
    }

    fn held(panes: &[&str]) -> Vec<String> {
        panes.iter().map(|pane| (*pane).to_owned()).collect()
    }

    #[test]
    fn a_held_tab_is_found_with_the_panes_it_has_now() {
        let groups = [tab(&["a"]), tab(&["b", "c"])];
        // Held with one pane, split since.
        let place = place_of(&groups, &held(&["b"]));
        assert_eq!(place, Some(1));
        assert_eq!(groups[1].layout.leaves(), ["b", "c"]);
        // Its first pane has closed; the other one still says where it is.
        assert_eq!(place_of(&groups, &held(&["gone", "c"])), Some(1));
    }

    #[test]
    fn a_held_tab_is_found_where_it_moved_and_not_once_it_closed() {
        assert_eq!(place_of(&[tab(&["b"]), tab(&["a"])], &held(&["a"])), Some(1));
        assert_eq!(place_of(&[tab(&["b"]), tab(&["c"])], &held(&["a"])), None);
        assert_eq!(place_of(&[], &held(&["a"])), None);
    }
}
