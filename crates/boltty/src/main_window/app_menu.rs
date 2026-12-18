//! The app menu: the title bar's Boltty icon opens it under itself, in the window's popover. It holds Settings, which
//! opens Settings as Ctrl+, does, About Boltty, and Restart session server and Stop session server, which ask first
//! as the palette's entries do (server_control.rs), and Connect to host…. A remote window's menu is the approved
//! mockup's: Connect to host…, Disconnect from HOST, Stop server on HOST…, New window (on this computer) and
//! Settings. The arrows move the selection, Enter or a click picks a row, and Escape or a press outside closes it; the
//! keyboard goes back to the pane that had it.

use boltty_state::{
    keys::{Action, Chord, chords_for},
    list_selection::ListKey,
};
use gpui::{
    AnyElement, App, Context, InteractiveElement, IntoElement, MouseButton, ParentElement, Styled,
    Window, div, px,
};

use super::{MainWindow, SCREEN as MAIN_SCREEN, about::TITLE_ICON_ID, chord_of, windows::Entries};
use crate::{
    control_look::paint,
    controls::{Control, Group, Kind},
    icons::Icon,
    popover::{Opener, Placement},
    tokens as t,
};

/// The menu's screen name in the control record.
pub(super) const SCREEN: &str = "app-menu";
const ROWS: Group = Group::vertical("app-menu");
/// Row ids in the record: the first row's, counting on down the menu.
const FIRST_ROW_ID: u32 = 1;
/// What a row does.
#[derive(Clone, Copy)]
enum Pick {
    Settings,
    Accounts,
    About,
    Restart,
    Reset,
    Update,
    Stop,
    Connect,
    Disconnect,
    StopRemote,
    /// A window for this computer's session server, from a remote window's menu.
    LocalWindow,
    /// A new window on this window's server (Ctrl+Shift+N).
    NewWindow,
    /// Settings > Servers.
    Servers,
    /// Every other open window's tabs move here.
    Merge,
    /// The list of closed windows.
    Reopen,
}

/// One row of the menu.
struct Row {
    label: String,
    icon: Icon,
    pick: Pick,
    /// The words at the row's end.
    end: Option<String>,
    /// The shortcut, as the key table spells it.
    keys: Option<String>,
    /// Why the row is greyed, when it is.
    greyed: Option<String>,
}

impl Row {
    fn new(label: impl Into<String>, icon: Icon, pick: Pick) -> Self {
        Self { label: label.into(), icon, pick, end: None, keys: None, greyed: None }
    }

    fn end(mut self, end: impl Into<String>) -> Self {
        self.end = Some(end.into());
        self
    }
}

impl MainWindow {
    /// A click on the Boltty icon: the press gave the button the keyboard, but the button only opens the menu, so the pane
    /// gets it back first and the menu returns it there when it closes.
    pub(super) fn open_app_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A control with the keyboard (the menu button, reached with Tab) gets it back on Escape; otherwise the pane
        // takes it first, so Escape gives it to the pane.
        let control_held = self.kit.focused_control(window).is_some();
        let pane = self
            .focused_pane(window, cx)
            .or_else(|| {
                self.workspace
                    .groups
                    .get(self.workspace.active)
                    .map(|group| group.focus.clone())
            })
            .and_then(|id| self.panes.get(&id))
            .map(|pane| pane.0.read(cx).focus_handle().clone());
        if let Some(handle) = pane.filter(|_| !control_held) {
            window.focus(&handle, cx);
        }
        let Some(opener) = Opener::control(&self.kit, MAIN_SCREEN, TITLE_ICON_ID) else {
            return;
        };
        // The closed windows' count on Reopen closed window… is the server's now.
        self.windows.refresh(&self.client);
        self.popover
            .open(SCREEN, opener, Placement::Beside, window, cx);
        self.popover.restart_list(self.app_menu_rows().len());
        cx.notify();
    }

    /// The menu's rows, top to bottom.
    fn app_menu_rows(&self) -> Vec<Row> {
        let connect = Row::new("Connect to host\u{2026}", Icon::Plus, Pick::Connect);
        let mut rows = match self.remote_host() {
            Some(host) => vec![
                connect,
                Row::new(format!("Disconnect from {host}"), Icon::Close, Pick::Disconnect),
                Row::new(format!("Stop server on {host}\u{2026}"), Icon::Close, Pick::StopRemote),
                Row::new("New window", Icon::Plus, Pick::LocalWindow).end("this computer"),
                Row::new("Settings", Icon::Settings, Pick::Settings),
            ],
            None => {
                let mut rows = vec![
                    Row::new("Settings", Icon::Settings, Pick::Settings),
                    Row::new("Servers\u{2026}", Icon::Terminal, Pick::Servers),
                    Row::new("About Boltty", Icon::Agent, Pick::About),
                ];
                rows.extend(self.window_rows());
                rows.extend([
                    Row::new("Restart session server", Icon::Reset, Pick::Restart),
                    Row::new("Reset session server\u{2026}", Icon::Reset, Pick::Reset),
                    Row::new("Update the session server", Icon::Reset, Pick::Update),
                    Row::new("Stop session server", Icon::Close, Pick::Stop),
                    connect,
                ]);
                rows
            }
        };
        // Accounts & models follows Settings while AI features are on.
        if !self.post_ai
            && let Some(at) = rows.iter().position(|row| matches!(row.pick, Pick::Settings))
        {
            rows.insert(at + 1, Row::new("Accounts & models\u{2026}", Icon::Shield, Pick::Accounts));
        }
        rows
    }

    /// New window, and the window entries as windows.rs offers them: Merge all windows and Reopen closed window…
    /// (with the closed windows' count, greyed while there are none).
    fn window_rows(&self) -> Vec<Row> {
        let mut new_window = Row::new("New window", Icon::Plus, Pick::NewWindow);
        new_window.keys = chords_for(Action::NewWindow).next().map(|chord| chord.label());
        let mut rows = vec![new_window];
        let greyed = match self.windows.entries() {
            Entries::Hidden => return rows,
            Entries::Greyed(why) => Some(why),
            Entries::Shown => None,
        };
        let mut merge = Row::new("Merge all windows", Icon::Sidebar, Pick::Merge);
        merge.greyed.clone_from(&greyed);
        let closed = self.windows.closed().len();
        let mut reopen = Row::new("Reopen closed window\u{2026}", Icon::Reset, Pick::Reopen);
        if closed > 0 {
            reopen.end = Some(format!("{closed} closed"));
        }
        reopen.greyed = greyed.or_else(|| (closed == 0).then(|| "No window is closed.".to_owned()));
        rows.extend([merge, reopen]);
        rows
    }

    /// The menu's rows in the popover, over a backdrop that closes it on a press outside.
    pub(super) fn app_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // The selected row shows (and is recorded checked) only while the keyboard stays in the popover's own focus;
        // once Tab puts it on a row, that row's ring shows instead.
        let selected = self.popover.selected_row().filter(|_| self.popover.holds_keyboard(window));
        let mut rows = div()
            .flex()
            .flex_col()
            .w(px(t::MENU_WIDTH))
            .p(px(t::POPOVER_PADDING))
            .text_size(px(t::TEXT_UI));
        for (index, row) in self.app_menu_rows().into_iter().enumerate() {
            let this = cx.entity();
            let mut control = Control::new(Kind::MenuItem, FIRST_ROW_ID + index as u32, row.label)
                .icon(row.icon)
                .group(ROWS)
                .checked(selected == Some(index))
                .on_click(move |window, cx| {
                    this.update(cx, |this, cx| this.pick_app_menu(index, window, cx));
                });
            if let Some(end) = row.end {
                control = control.detail(end);
            }
            if let Some(keys) = row.keys {
                control = control.keys(keys);
            }
            if let Some(why) = row.greyed {
                control = control.enabled(false).tooltip(why);
            }
            let row_radius = t::radius(t::RADIUS_ROW, window.scale_factor());
            let mut row = div()
                .rounded(px(t::painted(row_radius, t::RADIUS_ROW)))
                .child(self.kit.record().surface("app-menu", row_radius))
                .child(self.kit.build(SCREEN, control, window, cx));
            if selected == Some(index) {
                row = row.bg(paint(self.colors.accent, 1.0));
            }
            rows = rows.child(row);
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
                keys.update(cx, |this, cx| this.app_menu_key(chord, window, cx));
            },
            move |window, cx| closer.update(cx, |this, cx| this.close_popover(window, cx)),
            window,
        )?;
        let backdrop = cx.entity();
        let dismiss = move |window: &mut Window, cx: &mut App| {
            backdrop.update(cx, |this, cx| this.close_popover(window, cx));
        };
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .occlude()
                .on_mouse_down(MouseButton::Left, move |_, window, cx| dismiss(window, cx))
                .child(card)
                .into_any_element(),
        )
    }

    /// A key the menu's own focus gets: the arrows move its selection, Enter picks the selected row.
    fn app_menu_key(&mut self, chord: Chord, window: &mut Window, cx: &mut Context<Self>) {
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
                self.pick_app_menu(index, window, cx);
            }
            ListKey::Ignored => {}
        }
    }

    /// Closes the menu, which gives the pane its keyboard back, and does what the row says.
    fn pick_app_menu(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(row) = self.app_menu_rows().into_iter().nth(index) else {
            return;
        };
        if row.greyed.is_some() {
            return;
        }
        let pick = row.pick;
        self.close_popover(window, cx);
        match pick {
            Pick::Settings => self.open_settings(window, cx),
            Pick::Accounts => self.open_accounts(window, cx),
            Pick::About => self.open_about(window, cx),
            Pick::Restart => self.restart_server(window, cx),
            Pick::Reset => self.ask_server(true, window, cx),
            Pick::Update => self.update_server(window, cx),
            Pick::Stop => self.ask_server(false, window, cx),
            Pick::Connect => self.open_host_picker(window, cx),
            Pick::Disconnect => self.disconnect(cx),
            Pick::StopRemote => self.ask_stop_remote(window, cx),
            Pick::LocalWindow => self.open_local_window(),
            Pick::NewWindow => self.open_new_window(cx),
            Pick::Servers => self.open_servers(window, cx),
            Pick::Merge => self.merge_windows_here(window, cx),
            Pick::Reopen => self.open_closed_windows(window, cx),
        }
    }
}
