//! The app menu: the title bar's Boltty icon opens it under itself, in the window's popover. It holds Settings, which
//! opens Settings as Ctrl+, does, About Boltty, and Restart session server and Stop session server, which ask first
//! as the palette's entries do (server_control.rs), and Connect to host…. A remote window's menu is the approved
//! mockup's: Connect to host…, Disconnect from HOST, Stop server on HOST…, New window (on this computer) and
//! Settings. The arrows move the selection, Enter or a click picks a row, and Escape or a press outside closes it; the
//! keyboard goes back to the pane that had it.

use boltty_state::{keys::Chord, list_selection::ListKey};
use gpui::{
    AnyElement, App, Context, InteractiveElement, IntoElement, MouseButton, ParentElement, Styled,
    Window, div, px,
};

use super::{MainWindow, SCREEN as MAIN_SCREEN, about::TITLE_ICON_ID, chord_of};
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
    Update,
    Stop,
    Connect,
    Disconnect,
    StopRemote,
    NewWindow,
}

/// One row: its label, icon, what it does, and the words at its end.
type Row = (String, Icon, Pick, Option<&'static str>);

impl MainWindow {
    /// A click on the Boltty icon: the press gave the button the keyboard, but the button only opens the menu, so the pane
    /// gets it back first and the menu returns it there when it closes.
    pub(super) fn open_app_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
        if let Some(handle) = pane {
            window.focus(&handle, cx);
        }
        let Some(opener) = Opener::control(&self.kit, MAIN_SCREEN, TITLE_ICON_ID) else {
            return;
        };
        self.popover
            .open(SCREEN, opener, Placement::Beside, window, cx);
        self.popover.restart_list(self.app_menu_rows().len());
        cx.notify();
    }

    /// The menu's rows, top to bottom.
    fn app_menu_rows(&self) -> Vec<Row> {
        let connect = ("Connect to host\u{2026}".to_owned(), Icon::Plus, Pick::Connect, None);
        let mut rows = match self.remote_host() {
            Some(host) => vec![
                connect,
                (format!("Disconnect from {host}"), Icon::Close, Pick::Disconnect, None),
                (format!("Stop server on {host}\u{2026}"), Icon::Close, Pick::StopRemote, None),
                ("New window".to_owned(), Icon::Plus, Pick::NewWindow, Some("this computer")),
                ("Settings".to_owned(), Icon::Settings, Pick::Settings, None),
            ],
            None => vec![
                ("Settings".to_owned(), Icon::Settings, Pick::Settings, None),
                ("About Boltty".to_owned(), Icon::Agent, Pick::About, None),
                ("Restart session server".to_owned(), Icon::Reset, Pick::Restart, None),
                ("Update the session server".to_owned(), Icon::Reset, Pick::Update, None),
                ("Stop session server".to_owned(), Icon::Close, Pick::Stop, None),
                connect,
            ],
        };
        // Accounts & models follows Settings while AI features are on.
        if !self.post_ai
            && let Some(at) = rows.iter().position(|row| matches!(row.2, Pick::Settings))
        {
            rows.insert(at + 1, ("Accounts & models\u{2026}".to_owned(), Icon::Shield, Pick::Accounts, None));
        }
        rows
    }

    /// The menu's rows in the popover, over a backdrop that closes it on a press outside.
    pub(super) fn app_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let selected = self.popover.selected_row();
        let mut rows = div()
            .flex()
            .flex_col()
            .w(px(t::MENU_WIDTH))
            .p(px(t::POPOVER_PADDING))
            .text_size(px(t::TEXT_UI));
        for (index, (label, icon, _, end)) in self.app_menu_rows().into_iter().enumerate() {
            let this = cx.entity();
            let mut control = Control::new(Kind::MenuItem, FIRST_ROW_ID + index as u32, label)
                .icon(icon)
                .group(ROWS)
                .on_click(move |window, cx| {
                    this.update(cx, |this, cx| this.pick_app_menu(index, window, cx));
                });
            if let Some(end) = end {
                control = control.detail(end);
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
        let Some((_, _, pick, _)) = self.app_menu_rows().into_iter().nth(index) else {
            return;
        };
        self.close_popover(window, cx);
        match pick {
            Pick::Settings => self.open_settings(window, cx),
            Pick::Accounts => self.open_accounts(window, cx),
            Pick::About => self.open_about(window, cx),
            Pick::Restart => self.ask_server(true, window, cx),
            Pick::Update => self.update_server(window, cx),
            Pick::Stop => self.ask_server(false, window, cx),
            Pick::Connect => self.open_host_picker(window, cx),
            Pick::Disconnect => self.disconnect(cx),
            Pick::StopRemote => self.ask_stop_remote(window, cx),
            Pick::NewWindow => self.open_local_window(),
        }
    }
}
