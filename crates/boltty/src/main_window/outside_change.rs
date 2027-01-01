//! Where the keyboard goes when the workspace changes and the person did not change it here: another owner or an
//! agent opened, closed or rearranged tabs, or a program ended. The keyboard stays where the person put it, so what is
//! typed into a field never reaches a shell. Only a terminal pane hands it on, to the active tab's focused pane, and
//! so does a field that belongs to a pane no longer shown.

use gpui::{App, Context, Window};

use super::{
    MainWindow, catch_up, command_palette, completion_list, context_menu, find_bar, history_panel,
    project_switcher,
};

/// What held the keyboard before a change was read.
pub(super) enum Held {
    /// A terminal pane (its command input included), or nothing.
    Pane,
    /// The compose box of this pane. The box shares its pane's focus handle, so the pane is named.
    Compose(String),
    /// Anything else: a field, a popover, an editor, a control.
    Elsewhere,
}

impl MainWindow {
    /// What holds the keyboard. Asked before a change is read, while the pane that has it is still there.
    pub(super) fn keyboard_holder(&self, window: &Window, cx: &App) -> Held {
        let Some(focused) = window.focused(cx) else {
            return Held::Pane;
        };
        self.panes
            .iter()
            .find(|(_, (pane, _))| *pane.read(cx).focus_handle() == focused)
            .map_or(Held::Elsewhere, |(id, (pane, _))| {
                if pane.read(cx).compose_has_keys(window) {
                    Held::Compose(id.clone())
                } else {
                    Held::Pane
                }
            })
    }

    /// Before a key acts on a tab or a pane: a change made elsewhere that the window has not taken yet is taken now,
    /// as the follow loop would have taken it, so the key picks its target from the server's workspace and never from
    /// an older copy (a split right after another owner switched tabs splits the tab now shown, and does not switch
    /// back). Costs one `workspace_get` per such key, on a lane of its own and waited for at most
    /// [`catch_up::CATCH_UP_WAIT`]: a server that does not answer in time leaves the key to act on the window's copy,
    /// never to wait on the server. The planted fault `split-target-stale` skips it; `catch-up-waits` reads on the
    /// window's main connection and waits for the answer, as before the lane.
    pub(super) fn catch_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let faults = self.kit.record().faults();
        if faults.split_target_stale() {
            return;
        }
        let server = if faults.is("catch-up-waits") {
            self.client.workspace_get().ok()
        } else {
            self.catch_up_lane
                .read(&self.client, catch_up::CATCH_UP_WAIT)
        };
        // Without an answer the action reads the workspace itself and says what failed.
        let Some(server) = server else {
            return;
        };
        if server.revision == self.workspace.revision {
            return;
        }
        let before = self.panes.len();
        let held = self.keyboard_holder(window, cx);
        self.after_outside_change(held, window, cx);
        self.ask_after_outside_close(before, window, cx);
    }

    /// Reads a change made elsewhere and moves the keyboard only where it has to move; `held` is what
    /// [`Self::keyboard_holder`] said before the change.
    pub(super) fn after_outside_change(
        &mut self,
        held: Held,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.take_change(window, cx) {
            return;
        }
        cx.notify();
        let faults = self.kit.record().faults();
        if faults.is("filter-cleared-on-change") {
            self.side.filter.set("");
        }
        if faults.is("open-file-closed-on-change") && self.open_file.take().is_some() {
            self.focus_active_pane(window, cx);
        }
        if faults.is("rename-saved-on-change") {
            self.finish_rename(true, false, window, cx);
        }
        // A close question keeps the keyboard until it is answered, Settings until it closes.
        if self.asking() || (self.settings.is_open() && !faults.is("keyboard-leaves-settings")) {
            return;
        }
        if faults.is("field-keyboard-to-pane") || faults.is("keyboard-leaves-compose") {
            self.release_compose_boxes(cx);
        }
        if faults.is("pane-keyboard-kept")
            || (faults.is("hidden-field-keeps-keyboard") && self.in_hidden_field(&held, window, cx))
        {
            return;
        }
        let moves = match &held {
            Held::Pane => true,
            Held::Compose(pane) => !self.shown_panes().contains(pane),
            Held::Elsewhere => self.leave_hidden_field(window, cx),
        };
        if moves || self.planted_takes_keyboard(window, cx) {
            self.focus_active_pane(window, cx);
        }
    }

    /// The panes of the tab the window shows.
    fn shown_panes(&self) -> Vec<String> {
        self.workspace
            .groups
            .get(self.workspace.active)
            .map(|group| group.layout.leaves())
            .unwrap_or_default()
    }

    /// Whether the open popover belongs to a pane (the find bar, the history panel, a pane's menu or completion list)
    /// that is not shown.
    fn popover_of_hidden_pane(&self) -> bool {
        let of_a_pane = [
            completion_list::LIST_SCREEN,
            context_menu::SCREEN,
            find_bar::SCREEN,
            history_panel::SCREEN,
        ];
        let shown = self.shown_panes();
        self.popover
            .screen()
            .is_some_and(|screen| of_a_pane.contains(&screen))
            && self
                .popover
                .opener()
                .and_then(|opener| opener.pane.as_ref())
                .is_some_and(|pane| !shown.contains(pane))
    }

    /// Whether the keyboard is in an editor beside a pane that is not shown.
    fn editor_of_hidden_pane(&self, window: &Window, cx: &App) -> bool {
        let shown = self.shown_panes();
        self.focused_editor_beside(window, cx)
            .is_some_and(|beside| !shown.contains(&beside))
    }

    /// Takes the keyboard out of a popover or an editor of a pane the window no longer shows; true when there was
    /// one. The popover is closed.
    fn leave_hidden_field(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.popover_of_hidden_pane() {
            self.close_popover(window, cx);
            return true;
        }
        self.editor_of_hidden_pane(window, cx)
    }

    /// Whether the keyboard is in a field of a pane that is not shown, the compose box included.
    fn in_hidden_field(&self, held: &Held, window: &Window, cx: &App) -> bool {
        match held {
            Held::Pane => false,
            Held::Compose(pane) => !self.shown_panes().contains(pane),
            Held::Elsewhere => {
                self.popover_of_hidden_pane() || self.editor_of_hidden_pane(window, cx)
            }
        }
    }

    /// What held the keyboard, for a program that ended. Under the planted `finished-pane-takes-keyboard` it is a
    /// pane whatever holds it, the compose box included.
    pub(super) fn holder_when_finished(&self, window: &Window, cx: &mut Context<Self>) -> Held {
        if self
            .kit
            .record()
            .faults()
            .is("finished-pane-takes-keyboard")
        {
            self.release_compose_boxes(cx);
            return Held::Pane;
        }
        self.keyboard_holder(window, cx)
    }

    /// Takes the keyboard from every pane's compose box, for the planted faults: a box is told, a move of the focus
    /// to its own pane would leave it the keyboard.
    fn release_compose_boxes(&self, cx: &mut Context<Self>) {
        for (pane, _) in self.panes.values() {
            pane.update(cx, |pane, _| pane.compose_click_outside());
        }
    }

    /// The planted faults under which a field is not counted as holding the keyboard: `field-keyboard-to-pane` for
    /// every field, `keyboard-leaves-<field>` for one.
    fn planted_takes_keyboard(&self, window: &Window, cx: &App) -> bool {
        let faults = self.kit.record().faults();
        if faults.is("field-keyboard-to-pane") {
            return true;
        }
        let popover = |screen| self.popover.screen() == Some(screen);
        [
            (
                "keyboard-leaves-side-filter",
                self.side.filter_focused(window),
            ),
            (
                "keyboard-leaves-switcher",
                popover(project_switcher::SCREEN_NAME),
            ),
            ("keyboard-leaves-palette", popover(command_palette::SCREEN)),
            ("keyboard-leaves-history", popover(history_panel::SCREEN)),
            ("keyboard-leaves-find-bar", popover(find_bar::SCREEN)),
            ("keyboard-leaves-help", self.help_focused(window)),
            ("keyboard-leaves-editor", self.editor_has_focus(window, cx)),
            ("keyboard-leaves-settings", self.settings.is_open()),
            (
                "keyboard-leaves-rename",
                self.rename.field.is_focused(window) || self.own_places.field.is_focused(window),
            ),
        ]
        .into_iter()
        .any(|(name, held)| held && faults.is(name))
    }
}
