//! Copy mode's keys in the window: Ctrl+Shift+X (and the palette's "Copy mode") opens it on the focused pane while
//! "Keyboard copy mode" (`window_copy_mode`) is on; while it shows, every key goes to it before the pane could pass
//! it to the program. The mode itself, its drawing and its copy are the pane's (pane/copy.rs).

use boltty_state::{
    copy_mode::KeySet,
    keys::{Action, action_for},
};
use gpui::{Context, KeyDownEvent, Window};

use super::{MainWindow, chord_of};

impl MainWindow {
    /// Whether the window offers copy mode (`window_copy_mode`; the planted `session-setting-ignored` reads its
    /// default).
    pub(super) fn window_copy_mode(&self) -> bool {
        let faults = self.kit.record().faults();
        faults.is("session-setting-ignored") || self.settings.config().is_none_or(|config| config.window_copy_mode)
    }

    /// Copy mode's keys (`copy_keys`; the planted `session-setting-ignored` reads its default).
    fn copy_keys(&self) -> KeySet {
        if self.kit.record().faults().is("session-setting-ignored") {
            return KeySet::Vi;
        }
        self.settings.config().map_or(KeySet::Vi, |config| config.copy_keys)
    }

    /// Opens copy mode on the focused pane, from the shortcut or the palette.
    pub(super) fn open_copy_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let keys = self.copy_keys();
        if let Some(pane) = self.focused_pane(window, cx).and_then(|id| self.panes.get(&id)).map(|pane| pane.0.clone()) {
            pane.update(cx, |pane, cx| pane.copy_open(keys, cx));
        }
    }

    /// A key while the focused pane shows copy mode goes to it, and Ctrl+Shift+X opens it. True when the key was
    /// taken.
    pub(super) fn copy_mode_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(pane) = self.focused_pane(window, cx).and_then(|id| self.panes.get(&id)).map(|pane| pane.0.clone())
        else {
            return false;
        };
        if pane.read(cx).copy_active() {
            pane.update(cx, |pane, cx| pane.copy_key(&event.keystroke, cx));
            // The planted `copy-keys-reach-pane` lets the key go on to the pane's program as well.
            return !self.kit.record().faults().is("copy-keys-reach-pane");
        }
        let chord = chord_of(&event.keystroke);
        if chord.and_then(action_for) != Some(Action::CopyMode) {
            return false;
        }
        // Off, the chord is the program's (the planted `copy-mode-off-ignored` opens copy mode anyway).
        if !self.window_copy_mode() && !self.kit.record().faults().is("copy-mode-off-ignored") {
            return false;
        }
        self.open_copy_mode(window, cx);
        cx.notify();
        true
    }
}
