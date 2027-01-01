//! The window's floating screens: the keys an open popover takes first, and what each screen draws inside it. Each
//! screen lives in a file of its own beside this one, opens the window's one popover under its own screen name
//! (`Popover::open`), and is drawn here by that name.

use boltty_state::keys::Chord;
use gpui::{AnyElement, Context, Window};

use super::MainWindow;

impl MainWindow {
    /// A key, before the window's own handling: an open popover's (Esc, Tab), then a floating screen's open key.
    /// True when it was taken.
    pub(super) fn floating_key(
        &mut self,
        chord: Chord,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if let Some(taken) = self.completion_list_key(chord, window, cx) {
            return taken;
        }
        if self.history_escape(chord, cx) {
            return true;
        }
        if self.editor_menu_keeps_escape(chord) {
            return true;
        }
        if self.popover.key(chord, &self.kit, window, cx) {
            cx.notify();
            return true;
        }
        #[cfg(feature = "test-popover")]
        if self.test_popover_key(chord, window, cx) {
            return true;
        }
        if self.find_bar_key(chord, window, cx) {
            return true;
        }
        if self.palette_key(chord, window, cx) {
            return true;
        }
        if self.agent_cards_key(chord, cx) {
            return true;
        }
        if self.agent_picker_key(chord, window, cx) {
            return true;
        }
        if self.project_switcher_key(chord, window, cx) {
            return true;
        }
        false
    }

    /// Before a menu opens over tab `tab`: its pane takes the keyboard, so the menu's Escape gives it back there. The
    /// pane of a tab not shown is not drawn and cannot hold the keyboard, so the shown tab's pane takes it then. Gives
    /// the pane that took it, the menu's opener (`pane` when none could).
    pub(super) fn focus_menu_pane(&mut self, tab: usize, pane: &str, window: &mut Window, cx: &mut Context<Self>) -> String {
        let shown = if tab == self.workspace.active {
            Some(pane.to_owned())
        } else {
            self.workspace.groups.get(self.workspace.active).map(|group| group.focus.clone())
        };
        let Some(shown) = shown else {
            return pane.to_owned();
        };
        if let Some(handle) = self.panes.get(&shown).map(|held| held.0.read(cx).focus_handle().clone()) {
            window.focus(&handle, cx);
            return shown;
        }
        pane.to_owned()
    }

    /// Closes the open popover, giving the keyboard back to what had it when it opened.
    pub(super) fn close_popover(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.popover.close(&self.kit, window, cx) {
            cx.notify();
        }
    }

    /// The open popover with its screen's content; None while none is open.
    pub(super) fn floating_layer(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.find_bar_frame(cx);
        self.history_panel_frame();
        self.worktree_screens_frame();
        let drawn = self.floating_screen(window, cx);
        if self.popover.moving() {
            crate::motion::keep_moving(window);
        }
        drawn
    }

    /// The popover drawn in this frame: the open one, or the one fading out after it closed.
    fn floating_screen(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let screen = self.popover.drawn_screen()?;
        let open = self.popover.is_open();
        #[cfg(feature = "test-popover")]
        if super::test_popover::owns(screen) {
            return self.test_popover(screen, window, cx);
        }
        if screen == "find-bar" {
            return self.find_bar(window, cx);
        }
        if screen == super::completion_list::LIST_SCREEN {
            return self.completion_list(window, cx);
        }
        if screen == "palette" {
            return self.command_palette(window, cx);
        }
        if screen == super::context_menu::SCREEN {
            return self.context_menu(window, cx);
        }
        if screen == super::editor_menu::SCREEN {
            return self.editor_menu(window, cx);
        }
        if screen == super::tab_rename::MENU_SCREEN {
            return self.tab_menu(window, cx);
        }
        if screen == super::servers_page::MENU_SCREEN {
            return self.server_menu(window, cx);
        }
        if screen == super::project_move::MENU_SCREEN {
            return self.project_menu(window, cx);
        }
        if screen == super::own_places::SCREEN {
            return self.places_menu(window, cx);
        }
        if screen == super::windows::MOVE_SCREEN {
            return self.move_to_window_menu(window, cx);
        }
        if screen == "agent-picker" {
            return self.agent_picker(window, cx);
        }
        if screen == super::app_menu::SCREEN {
            return self.app_menu(window, cx);
        }
        if screen == super::host_picker::SCREEN {
            return self.host_picker(window, cx);
        }
        if screen == super::tab_switcher::SCREEN {
            return self.tab_switcher(window, cx);
        }
        if screen == super::font_menu::SCREEN {
            return self.font_menu(window, cx);
        }
        if screen == super::model_menu::SCREEN {
            return self.model_menu(window, cx);
        }
        if screen == super::line_style_menu::MENU_SCREEN {
            return self.line_style_menu(window, cx);
        }
        if screen == super::project_switcher::SCREEN_NAME {
            return self.project_switcher(window, cx);
        }
        if screen == super::worktree_tabs::MENU_SCREEN {
            return self.plus_menu(window, cx);
        }
        if screen == super::worktree_tabs::DIALOG_SCREEN {
            return self.worktree_dialog(window, cx);
        }
        if screen == super::worktree_tabs::LIST_SCREEN {
            return self.worktree_list(window, cx);
        }
        if screen == super::worktree_tabs::REMOVE_SCREEN {
            return self.worktree_remove(window, cx);
        }
        if screen == super::history_panel::SCREEN {
            return self.history_panel(window, cx);
        }
        if screen == super::reset_confirm::SCREEN {
            return self.reset_confirm(window, cx);
        }
        // A screen with no content here would hold the keyboard with nothing drawn: it is closed instead.
        if open {
            eprintln!("the popover {screen} has nothing to draw; closing it");
            self.close_popover(window, cx);
        }
        None
    }
}
