//! The clipboard's text for a paste into one of the window's own fields (`boltty_state::field_paste` puts it in).

use boltty_state::keys::{Chord, Key};
use gpui::{App, ClipboardItem, Keystroke};

use crate::{control_record::Faults, main_window::chord_of};

/// Ctrl+V or Ctrl+Shift+V.
pub fn is_paste(chord: Chord) -> bool {
    chord.key == Key::Char('v') && chord.mods.ctrl && !chord.mods.alt
}

/// The clipboard's text when `keystroke` pastes ("" when the clipboard holds none, so the key is still the field's);
/// None for every other key.
pub fn pasted_by(keystroke: &Keystroke, cx: &App) -> Option<String> {
    chord_of(keystroke).filter(|chord| is_paste(*chord)).map(|_| read(cx))
}

/// The clipboard's text, "" when it holds none.
pub fn read(cx: &App) -> String {
    cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default()
}

/// The planted fault `secret-copies`: `chord` (Ctrl+C or Ctrl+X, with or without Shift) in a secret field puts `text`
/// on the clipboard. Without it no key takes a secret out of its field.
pub fn copy_secret_fault(chord: Option<Chord>, text: &str, faults: Faults, cx: &App) {
    let copies = chord.is_some_and(|chord| chord.mods.ctrl && matches!(chord.key, Key::Char('c' | 'x')));
    if copies && faults.is("secret-copies") {
        cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
    }
}
