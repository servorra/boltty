//! The clipboard's text for a paste into one of the window's own fields (`boltty_state::field_paste` puts it in).

use boltty_state::keys::{Chord, Key};
use gpui::App;

/// Ctrl+V or Ctrl+Shift+V.
pub fn is_paste(chord: Chord) -> bool {
    chord.key == Key::Char('v') && chord.mods.ctrl && !chord.mods.alt
}

/// The clipboard's text, "" when it holds none.
pub fn read(cx: &App) -> String {
    cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default()
}
