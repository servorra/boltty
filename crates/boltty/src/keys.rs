//! gpui-ce keystrokes to the bytes a terminal program reads, as xterm (TERM=xterm-256color) sends them, checked
//! against its terminfo entry.

use gpui::{Keystroke, Modifiers};

/// A key that is not text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NamedKey {
    Enter,
    Backspace,
    Tab,
    Escape,
    Space,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    Delete,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
}

/// A key pressed: one that has a name, or the character it types.
enum Key<'a> {
    Named(NamedKey),
    Character(&'a str),
}

/// Bytes for a keystroke the pane handles itself, or None when the key is plain text that the input method
/// delivers (so a composed character is never sent twice).
pub fn bytes_for(keystroke: &Keystroke, app_cursor: bool) -> Option<Vec<u8>> {
    let modifiers = &keystroke.modifiers;
    let key = match named(&keystroke.key) {
        Some(named) => Key::Named(named),
        // A keysym that is itself a control character (Linefeed is U+000A) reaches gpui-ce as its Ctrl letter with
        // no text, unlike a real letter key, which always carries its text: send the control character.
        None if keystroke.key_char.is_none() && !modifiers.control && !modifiers.alt => {
            return control_letter(&keystroke.key).map(|byte| vec![byte]);
        }
        // Text keys go through the input method unless Ctrl or Alt turns them into a control sequence.
        None if !modifiers.control && !modifiers.alt => return None,
        None => Key::Character(keystroke.key.as_str()),
    };
    let text = keystroke.key_char.as_deref();
    let bytes = key_bytes(&key, text, modifiers, app_cursor);
    (!bytes.is_empty()).then_some(bytes)
}

/// The bytes a key sends: cursor keys use ESC O x in application cursor mode (DECCKM); modified cursor, editing and
/// function keys use xterm's CSI 1;m x and CSI n;m ~ forms, m = 1 + Shift + 2 Alt + 4 Ctrl.
fn key_bytes(key: &Key<'_>, text: Option<&str>, modifiers: &Modifiers, app_cursor: bool) -> Vec<u8> {
    let m = 1 + u8::from(modifiers.shift) + 2 * u8::from(modifiers.alt) + 4 * u8::from(modifiers.control);
    // Cursor and F1-F4 keys: SS3 x unmodified (cursor keys only in application mode), else CSI 1;m x.
    let letter = |x: u8, ss3: bool| -> Vec<u8> {
        if m > 1 {
            format!("\x1b[1;{m}{}", x as char).into_bytes()
        } else if ss3 {
            vec![0x1b, b'O', x]
        } else {
            vec![0x1b, b'[', x]
        }
    };
    let tilde = |n: u8| -> Vec<u8> {
        if m > 1 {
            format!("\x1b[{n};{m}~").into_bytes()
        } else {
            format!("\x1b[{n}~").into_bytes()
        }
    };
    let mut bytes = match key {
        Key::Named(named) => {
            let encoded = match named {
                NamedKey::ArrowUp => Some(letter(b'A', app_cursor)),
                NamedKey::ArrowDown => Some(letter(b'B', app_cursor)),
                NamedKey::ArrowRight => Some(letter(b'C', app_cursor)),
                NamedKey::ArrowLeft => Some(letter(b'D', app_cursor)),
                NamedKey::Home => Some(letter(b'H', app_cursor)),
                NamedKey::End => Some(letter(b'F', app_cursor)),
                NamedKey::F1 => Some(letter(b'P', true)),
                NamedKey::F2 => Some(letter(b'Q', true)),
                NamedKey::F3 => Some(letter(b'R', true)),
                NamedKey::F4 => Some(letter(b'S', true)),
                NamedKey::Insert => Some(tilde(2)),
                NamedKey::Delete => Some(tilde(3)),
                NamedKey::PageUp => Some(tilde(5)),
                NamedKey::PageDown => Some(tilde(6)),
                NamedKey::F5 => Some(tilde(15)),
                NamedKey::F6 => Some(tilde(17)),
                NamedKey::F7 => Some(tilde(18)),
                NamedKey::F8 => Some(tilde(19)),
                NamedKey::F9 => Some(tilde(20)),
                NamedKey::F10 => Some(tilde(21)),
                NamedKey::F11 => Some(tilde(23)),
                NamedKey::F12 => Some(tilde(24)),
                NamedKey::Tab if modifiers.shift => Some(b"\x1b[Z".to_vec()),
                _ => None,
            };
            // Modifiers are already in these sequences; Alt does not add another ESC.
            if let Some(encoded) = encoded {
                return encoded;
            }
            match named {
                NamedKey::Enter => vec![b'\r'],
                NamedKey::Backspace if modifiers.control => vec![8],
                NamedKey::Backspace => vec![127],
                NamedKey::Tab => vec![b'\t'],
                NamedKey::Escape => vec![27],
                NamedKey::Space if modifiers.control => vec![0],
                _ => text.unwrap_or("").as_bytes().to_vec(),
            }
        }
        Key::Character(character) if modifiers.control && character.len() == 1 && character.is_ascii() => {
            let byte = character.as_bytes()[0];
            match byte {
                b'@' | b' ' | b'2' => vec![0],
                b'[' | b'3' => vec![27],
                b'\\' | b'4' => vec![28],
                b']' | b'5' => vec![29],
                b'^' | b'6' => vec![30],
                b'_' | b'/' | b'7' => vec![31],
                b'8' | b'?' => vec![127],
                _ => vec![byte & 0x1f],
            }
        }
        Key::Character(character) => text.unwrap_or(character).as_bytes().to_vec(),
    };
    if modifiers.alt && !bytes.is_empty() {
        bytes.insert(0, 27);
    }
    bytes
}

/// The control character a lone lower-case letter stands for (j is U+000A).
fn control_letter(key: &str) -> Option<u8> {
    match key.as_bytes() {
        [letter @ b'a'..=b'z'] => Some(letter - b'a' + 1),
        _ => None,
    }
}

/// The named key a gpui-ce key name stands for, or None for a text key.
pub fn named(key: &str) -> Option<NamedKey> {
    Some(match key {
        "enter" => NamedKey::Enter,
        "backspace" => NamedKey::Backspace,
        "tab" => NamedKey::Tab,
        "escape" => NamedKey::Escape,
        "space" => NamedKey::Space,
        "up" => NamedKey::ArrowUp,
        "down" => NamedKey::ArrowDown,
        "left" => NamedKey::ArrowLeft,
        "right" => NamedKey::ArrowRight,
        "home" => NamedKey::Home,
        "end" => NamedKey::End,
        "pageup" => NamedKey::PageUp,
        "pagedown" => NamedKey::PageDown,
        "insert" => NamedKey::Insert,
        "delete" => NamedKey::Delete,
        "f1" => NamedKey::F1,
        "f2" => NamedKey::F2,
        "f3" => NamedKey::F3,
        "f4" => NamedKey::F4,
        "f5" => NamedKey::F5,
        "f6" => NamedKey::F6,
        "f7" => NamedKey::F7,
        "f8" => NamedKey::F8,
        "f9" => NamedKey::F9,
        "f10" => NamedKey::F10,
        "f11" => NamedKey::F11,
        "f12" => NamedKey::F12,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stroke(text: &str) -> Keystroke {
        Keystroke::parse(text).expect("the test keystrokes are valid")
    }

    #[test]
    fn same_bytes_as_xterm() {
        // Expected bytes from `infocmp -1 xterm-256color` (kcuu1=\\EOA in keypad mode, kf6=\\E[17~, kri=\\E[1;2A,
        // kRIT5=\\E[1;5C, kcbt=\\E[Z) and xterm's ctlseqs for normal cursor mode.
        assert_eq!(bytes_for(&stroke("end"), true).as_deref(), Some(&b"\x1bOF"[..]));
        assert_eq!(bytes_for(&stroke("shift-up"), true).as_deref(), Some(&b"\x1b[1;2A"[..]));
        assert_eq!(bytes_for(&stroke("ctrl-f5"), false).as_deref(), Some(&b"\x1b[15;5~"[..]));
        assert_eq!(bytes_for(&typed("alt-x", "x"), false).as_deref(), Some(&b"\x1bx"[..]));
        assert_eq!(
            bytes_for(&stroke("up"), false).as_deref(),
            Some(&b"\x1b[A"[..])
        );
        assert_eq!(
            bytes_for(&stroke("up"), true).as_deref(),
            Some(&b"\x1bOA"[..])
        );
        assert_eq!(
            bytes_for(&stroke("ctrl-right"), false).as_deref(),
            Some(&b"\x1b[1;5C"[..])
        );
        assert_eq!(
            bytes_for(&stroke("f6"), false).as_deref(),
            Some(&b"\x1b[17~"[..])
        );
        assert_eq!(
            bytes_for(&stroke("shift-tab"), false).as_deref(),
            Some(&b"\x1b[Z"[..])
        );
        assert_eq!(
            bytes_for(&stroke("ctrl-c"), false).as_deref(),
            Some(&b"\x03"[..])
        );
        assert_eq!(
            bytes_for(&stroke("enter"), false).as_deref(),
            Some(&b"\r"[..])
        );
        assert_eq!(
            bytes_for(&stroke("backspace"), false).as_deref(),
            Some(&b"\x7f"[..])
        );
    }

    #[test]
    fn a_linefeed_keysym_sends_a_line_feed() {
        // How gpui-ce reports the X11 Linefeed keysym (what xdotool types for a newline): its Ctrl letter, no text.
        let linefeed = Keystroke {
            key: "j".into(),
            key_char: None,
            ..Keystroke::default()
        };
        assert_eq!(bytes_for(&linefeed, false).as_deref(), Some(&b"\n"[..]));
        // A real J key carries its text and is left to the input method.
        let letter = Keystroke {
            key_char: Some("j".into()),
            ..linefeed
        };
        assert_eq!(bytes_for(&letter, false), None);
    }

    /// A letter key as gpui-ce's X11 and Wayland keyboards deliver it: with the text it types.
    fn typed(text: &str, typed: &str) -> Keystroke {
        Keystroke {
            key_char: Some(typed.into()),
            ..stroke(text)
        }
    }

    #[test]
    fn plain_text_is_left_to_the_input_method() {
        assert_eq!(bytes_for(&typed("a", "a"), false), None);
        assert_eq!(bytes_for(&typed("shift-a", "A"), false), None);
    }
}
