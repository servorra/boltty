//! gpui-ce keystrokes to the bytes a terminal program reads, as xterm (TERM=xterm-256color) sends them, checked
//! against its terminfo entry.

use boltty_core::Keyboard;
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
/// delivers (so a composed character is never sent twice). `keyboard` is how the program asked for keys (Kitty's
/// keyboard protocol, xterm's modifyOtherKeys); None, as for a program that asked nothing, gives today's bytes.
pub fn bytes_for(keystroke: &Keystroke, app_cursor: bool, keyboard: Option<Keyboard>) -> Option<Vec<u8>> {
    if let Some(bytes) = keyboard.and_then(|keyboard| extended_bytes(keystroke, keyboard)) {
        return Some(bytes);
    }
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

/// A key's code for the extended encodings: Enter 13, Tab 9, Backspace 127, Esc 27, Space 32, a character its
/// unshifted Unicode value; None for the keys that keep their own sequences (arrows, editing and function keys).
fn key_code(keystroke: &Keystroke) -> Option<u32> {
    match named(&keystroke.key) {
        Some(NamedKey::Enter) => Some(13),
        Some(NamedKey::Tab) => Some(9),
        Some(NamedKey::Backspace) => Some(127),
        Some(NamedKey::Escape) => Some(27),
        Some(NamedKey::Space) => Some(32),
        Some(_) => None,
        None => {
            let mut chars = keystroke.key.chars();
            let c = chars.next()?;
            chars.next().is_none().then(|| c.to_lowercase().next().unwrap_or(c) as u32)
        }
    }
}

/// The bytes a key sends as the program asked (docs/terminal.md, "Extended keys"), or None to send today's. Kitty's
/// flags win over modifyOtherKeys. Flag 1 encodes Esc, and Enter, Tab and Backspace with a modifier, and a character
/// with Ctrl or Alt, as CSI code ; mods u; flag 8 encodes every such key, the plain ones too. modifyOtherKeys 1 encodes
/// the modified keys whose bytes would not show the modifier (Enter with any, Tab with Ctrl, Backspace with Shift) as
/// CSI 27 ; mods ; code ~, and level 2 also every character with Ctrl or Alt.
fn extended_bytes(keystroke: &Keystroke, keyboard: Keyboard) -> Option<Vec<u8>> {
    let modifiers = &keystroke.modifiers;
    let code = key_code(keystroke)?;
    let m = 1 + u32::from(modifiers.shift) + 2 * u32::from(modifiers.alt) + 4 * u32::from(modifiers.control);
    let kitty = |m: u32| -> Vec<u8> {
        if m > 1 { format!("\x1b[{code};{m}u") } else { format!("\x1b[{code}u") }.into_bytes()
    };
    let named = matches!(code, 13 | 9 | 127 | 27);
    let ctrl_or_alt = modifiers.control || modifiers.alt;
    if keyboard.kitty & 8 != 0 {
        return Some(kitty(m));
    }
    if keyboard.kitty & 1 != 0 {
        return match code {
            27 => Some(kitty(m)),
            13 | 9 | 127 if m > 1 => Some(kitty(m)),
            _ if !named && ctrl_or_alt => Some(kitty(m)),
            _ => None,
        };
    }
    let other = |m: u32| format!("\x1b[27;{m};{code}~").into_bytes();
    match keyboard.modify_other_keys {
        0 => None,
        level => match code {
            13 if m > 1 => Some(other(m)),
            9 if modifiers.control => Some(other(m)),
            127 if modifiers.shift && !ctrl_or_alt => Some(other(m)),
            _ if level >= 2 && !named && ctrl_or_alt => Some(other(m)),
            _ => None,
        },
    }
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
        assert_eq!(bytes_for(&stroke("end"), true, None).as_deref(), Some(&b"\x1bOF"[..]));
        assert_eq!(bytes_for(&stroke("shift-up"), true, None).as_deref(), Some(&b"\x1b[1;2A"[..]));
        assert_eq!(bytes_for(&stroke("ctrl-f5"), false, None).as_deref(), Some(&b"\x1b[15;5~"[..]));
        assert_eq!(bytes_for(&typed("alt-x", "x"), false, None).as_deref(), Some(&b"\x1bx"[..]));
        assert_eq!(
            bytes_for(&stroke("up"), false, None).as_deref(),
            Some(&b"\x1b[A"[..])
        );
        assert_eq!(
            bytes_for(&stroke("up"), true, None).as_deref(),
            Some(&b"\x1bOA"[..])
        );
        assert_eq!(
            bytes_for(&stroke("ctrl-right"), false, None).as_deref(),
            Some(&b"\x1b[1;5C"[..])
        );
        assert_eq!(
            bytes_for(&stroke("f6"), false, None).as_deref(),
            Some(&b"\x1b[17~"[..])
        );
        assert_eq!(
            bytes_for(&stroke("shift-tab"), false, None).as_deref(),
            Some(&b"\x1b[Z"[..])
        );
        assert_eq!(
            bytes_for(&stroke("ctrl-c"), false, None).as_deref(),
            Some(&b"\x03"[..])
        );
        assert_eq!(
            bytes_for(&stroke("enter"), false, None).as_deref(),
            Some(&b"\r"[..])
        );
        assert_eq!(
            bytes_for(&stroke("backspace"), false, None).as_deref(),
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
        assert_eq!(bytes_for(&linefeed, false, None).as_deref(), Some(&b"\n"[..]));
        // A real J key carries its text and is left to the input method.
        let letter = Keystroke {
            key_char: Some("j".into()),
            ..linefeed
        };
        assert_eq!(bytes_for(&letter, false, None), None);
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
        assert_eq!(bytes_for(&typed("a", "a"), false, None), None);
        assert_eq!(bytes_for(&typed("shift-a", "A"), false, None), None);
    }

    #[test]
    fn extended_keys_as_the_program_asked() {
        let send = |text: &str, typed_text: Option<&str>, kitty: u8, other: u8| {
            let stroke = match typed_text {
                Some(t) => typed(text, t),
                None => stroke(text),
            };
            let keyboard = Some(Keyboard { kitty, modify_other_keys: other });
            bytes_for(&stroke, false, keyboard).map(|b| String::from_utf8(b).unwrap())
        };
        let csi = |rest: &str| Some(format!("\x1b[{rest}"));
        // Kitty flag 1 (the contract's E2).
        assert_eq!(send("shift-enter", None, 1, 0), csi("13;2u"));
        assert_eq!(send("ctrl-enter", None, 1, 0), csi("13;5u"));
        assert_eq!(send("alt-enter", None, 1, 0), csi("13;3u"));
        assert_eq!(send("escape", None, 1, 0), csi("27u"));
        assert_eq!(send("ctrl-i", None, 1, 0), csi("105;5u"));
        assert_eq!(send("tab", None, 1, 0), Some("\t".into()));
        assert_eq!(send("ctrl-m", None, 1, 0), csi("109;5u"));
        assert_eq!(send("enter", None, 1, 0), Some("\r".into()));
        assert_eq!(send("a", Some("a"), 1, 0), None);
        assert_eq!(send("shift-tab", None, 1, 0), csi("9;2u"));
        assert_eq!(send("up", None, 1, 0), csi("A"));
        // Flags 1 and 8 (E3).
        assert_eq!(send("a", Some("a"), 9, 0), csi("97u"));
        assert_eq!(send("shift-a", Some("A"), 9, 0), csi("97;2u"));
        assert_eq!(send("tab", None, 9, 0), csi("9u"));
        assert_eq!(send("enter", None, 9, 0), csi("13u"));
        // modifyOtherKeys 2 and 1 (E4).
        assert_eq!(send("shift-enter", None, 0, 2), csi("27;2;13~"));
        assert_eq!(send("ctrl-enter", None, 0, 2), csi("27;5;13~"));
        assert_eq!(send("ctrl-i", None, 0, 2), csi("27;5;105~"));
        assert_eq!(send("ctrl-a", None, 0, 1), Some("\u{1}".into()));
        assert_eq!(send("alt-a", Some("a"), 0, 1), Some("\x1ba".into()));
        assert_eq!(send("shift-tab", None, 0, 1), csi("Z"));
        // Nothing asked: today's bytes.
        assert_eq!(bytes_for(&stroke("shift-enter"), false, None).as_deref(), Some(&b"\r"[..]));
    }
}
