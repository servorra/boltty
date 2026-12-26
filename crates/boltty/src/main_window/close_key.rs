//! The close key (Ctrl+Shift+W) while it is held: its repeats are one press, which neither answers the close question nor
//! closes pane after pane (mockups/close-confirm.html, "Rules: when it asks").
//!
//! On Wayland gpui makes the repeats itself and marks them. On X11 the server sends a release and a press for each, and
//! gpui drops such a release only when it reads the press along with it, which a busy window does not always do. So the
//! server is asked for real releases only ([`real_releases`]), and a release still counts only when no press follows it
//! ([`MainWindow::close_key_up`]). The planted fault `fake-release-counts` does neither.

use std::time::Duration;

use boltty_state::key_hold::{Heard, KeyHold};
use gpui::{Context, KeyDownEvent, KeyUpEvent, Task, Window};
use raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
use x11rb::{
    protocol::xkb::{BoolCtrl, ConnectionExt, ID, PerClientFlag},
    xcb_ffi::XCBConnection,
};

use super::MainWindow;

/// A release counts after this many waits of [`TURN`] without a press. More than one, so that a window that was busy
/// has read what came in meanwhile, however late the first wait ends.
const TURNS: u32 = 3;
const TURN: Duration = Duration::from_millis(15);
/// A key not heard of for this long is up, though its release went to another window. Longer than the longest delay
/// before a key repeats that desktops offer.
const SILENCE: Duration = Duration::from_secs(3);

/// The close key's hold, and the wait that may end it.
#[derive(Default)]
pub(super) struct CloseKey {
    hold: KeyHold,
    wait: Option<Task<()>>,
}

impl MainWindow {
    /// The close key went down. True when it is a repeat of the held key.
    pub(super) fn close_key_down(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let repeating = self.close_key.hold.down(&event.keystroke.key, event.is_held);
        self.settle_close_key(self.close_key.hold.heard(), SILENCE, cx);
        repeating
    }

    /// A key came up: when it is the close key and no press follows, the hold has ended and the next press is a new one.
    pub(super) fn close_key_up(&mut self, event: &KeyUpEvent, cx: &mut Context<Self>) {
        let Some(heard) = self.close_key.hold.up(&event.keystroke.key) else {
            return;
        };
        if self.kit.record().faults().is("fake-release-counts") {
            self.close_key.hold.settle(heard);
            return;
        }
        self.settle_close_key(heard, Duration::ZERO, cx);
    }

    /// Ends the hold `after` and some turns of the event loop, unless the key goes down before.
    fn settle_close_key(&mut self, heard: Heard, after: Duration, cx: &mut Context<Self>) {
        self.close_key.wait = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(after).await;
            for _ in 0..TURNS {
                cx.background_executor().timer(TURN).await;
            }
            let _ = this.update(cx, |this, _| this.close_key.hold.settle(heard));
        }));
    }
}

/// Asks the X server to send this program a key's release only when the key comes up, not before each repeat. Nothing
/// to do on Wayland; a server that cannot is no error, as the waits above hold without it.
pub(super) fn real_releases(window: &Window) {
    let Ok(display) = window.display_handle() else {
        return;
    };
    let RawDisplayHandle::Xcb(display) = display.as_raw() else {
        return;
    };
    let Some(connection) = display.connection else {
        return;
    };
    // SAFETY: the connection is gpui's own and open as long as the window is, which outlives this call; with
    // `should_drop` false it is not closed here.
    let Ok(connection) = (unsafe { XCBConnection::from_raw_xcb_connection(connection.as_ptr(), false) }) else {
        return;
    };
    let flag = PerClientFlag::DETECTABLE_AUTO_REPEAT;
    let none = BoolCtrl::default();
    let core_keyboard = ID::USE_CORE_KBD.into();
    if let Ok(asked) = connection.xkb_per_client_flags(core_keyboard, flag, flag, none, none, none) {
        let _ = asked.reply();
    }
}
