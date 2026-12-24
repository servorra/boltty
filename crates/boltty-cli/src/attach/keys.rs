//! What the keys typed into an attached terminal do: most go to the pane as they are; the prefix (or, with the
//! prefix `none`, the detach key) is the client's.

use boltty_state::attach::{AttachSettings, PrefixKeys};

/// What a key typed does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Action {
    /// These bytes go to the pane.
    Send(Vec<u8>),
    /// The prefix was pressed: the status line shows it until the next key.
    Prefixed,
    Detach,
    Picker,
    /// The session's next or previous pane (`o` and the arrows).
    NextPane,
    PreviousPane,
    /// The keys screen (`?`).
    Keys,
    /// Copy mode (`[`).
    CopyMode,
    /// A key after the prefix that does nothing; the prefix ends.
    Nothing,
}

/// Reads the bytes the terminal sends as keys.
pub(super) struct Keys {
    settings: AttachSettings,
    prefixed: bool,
    /// The planted fault `attach-prefix-sends`: the prefix byte also reaches the pane when it acts.
    prefix_sends: bool,
    /// The planted fault `attach-detach-key-always`: the detach key detaches with a prefix set too.
    detach_always: bool,
}

impl Keys {
    pub(super) fn new(settings: AttachSettings, prefix_sends: bool, detach_always: bool) -> Self {
        Self { settings, prefixed: false, prefix_sends, detach_always }
    }

    /// Whether the last key was the prefix.
    pub(super) fn prefixed(&self) -> bool {
        self.prefixed
    }

    /// The actions `bytes` make, in order.
    pub(super) fn feed(&mut self, mut bytes: &[u8]) -> Vec<Action> {
        let mut actions = Vec::new();
        let mut plain = Vec::new();
        while !bytes.is_empty() {
            if self.prefixed {
                // The key after the prefix: a whole escape sequence (an arrow), or one character.
                let length = if bytes[0] == 0x1b { bytes.len() } else { utf8_length(bytes[0]).min(bytes.len()) };
                let (key, rest) = bytes.split_at(length);
                bytes = rest;
                self.prefixed = false;
                actions.push(self.after_prefix(key));
                continue;
            }
            let byte = bytes[0];
            bytes = &bytes[1..];
            let prefix = self.settings.prefix.map(|chord| chord.byte);
            if prefix == Some(byte) {
                if !plain.is_empty() {
                    actions.push(Action::Send(std::mem::take(&mut plain)));
                }
                if self.prefix_sends {
                    actions.push(Action::Send(vec![byte]));
                }
                self.prefixed = true;
                actions.push(Action::Prefixed);
                continue;
            }
            if byte == self.settings.detach_key.byte && (prefix.is_none() || self.detach_always) {
                if !plain.is_empty() {
                    actions.push(Action::Send(std::mem::take(&mut plain)));
                }
                actions.push(Action::Detach);
                return actions;
            }
            plain.push(byte);
        }
        if !plain.is_empty() {
            actions.push(Action::Send(plain));
        }
        actions
    }

    fn after_prefix(&self, key: &[u8]) -> Action {
        let prefix = self.settings.prefix.map(|chord| chord.byte);
        let tmux = self.settings.prefix_keys == PrefixKeys::Tmux;
        match key {
            [byte] if Some(*byte) == prefix => Action::Send(vec![*byte]),
            b"d" => Action::Detach,
            b"s" => Action::Picker,
            b"[" => Action::CopyMode,
            b"o" if tmux => Action::NextPane,
            b"?" if tmux => Action::Keys,
            b"\x1b[C" | b"\x1bOC" | b"\x1b[B" | b"\x1bOB" if tmux => Action::NextPane,
            b"\x1b[D" | b"\x1bOD" | b"\x1b[A" | b"\x1bOA" if tmux => Action::PreviousPane,
            _ => Action::Nothing,
        }
    }
}

/// How many bytes the UTF-8 character starting with `first` takes.
fn utf8_length(first: u8) -> usize {
    match first {
        0xc0..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf7 => 4,
        _ => 1,
    }
}

/// A key in the picker or the keys screen.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Choice {
    Up,
    Down,
    Enter,
    Close,
    Other,
}

/// The keys in `bytes` as the picker reads them.
pub(super) fn choices(bytes: &[u8]) -> Vec<Choice> {
    let mut out = Vec::new();
    let mut rest = bytes;
    while !rest.is_empty() {
        let (choice, length) = match rest {
            [0x1b, b'[', b'A', ..] | [0x1b, b'O', b'A', ..] => (Choice::Up, 3),
            [0x1b, b'[', b'B', ..] | [0x1b, b'O', b'B', ..] => (Choice::Down, 3),
            [0x1b, b'[', ..] | [0x1b, b'O', ..] => (Choice::Other, rest.len()),
            [0x1b, ..] => (Choice::Close, 1),
            [b'k', ..] => (Choice::Up, 1),
            [b'j', ..] => (Choice::Down, 1),
            [b'\r', ..] | [b'\n', ..] => (Choice::Enter, 1),
            [b'q', ..] => (Choice::Close, 1),
            [first, ..] => (Choice::Other, utf8_length(*first).min(rest.len())),
            [] => break,
        };
        out.push(choice);
        rest = &rest[length..];
    }
    out
}

/// Mouse reports in `bytes` made relative to the pane: the terminal counts rows from its top, the pane's rows start
/// `offset` rows lower and there are `rows` of them. A report outside the pane is dropped; other bytes are kept.
pub(super) fn mouse_to_pane(bytes: &[u8], offset: usize, rows: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        // SGR: ESC [ < b ; x ; y (M | m)
        if bytes[i..].starts_with(b"\x1b[<")
            && let Some(end) = bytes[i..].iter().position(|b| *b == b'M' || *b == b'm')
        {
            let body = &bytes[i + 3..i + end];
            let parts: Vec<&[u8]> = body.split(|b| *b == b';').collect();
            let row = parts.get(2).and_then(|p| std::str::from_utf8(p).ok()).and_then(|p| p.parse::<usize>().ok());
            if parts.len() == 3
                && let Some(row) = row
            {
                if row > offset && row - offset <= rows {
                    out.extend_from_slice(b"\x1b[<");
                    out.extend_from_slice(parts[0]);
                    out.push(b';');
                    out.extend_from_slice(parts[1]);
                    out.extend_from_slice(format!(";{}", row - offset).as_bytes());
                    out.push(bytes[i + end]);
                }
                i += end + 1;
                continue;
            }
        }
        // X10: ESC [ M b x y, each a byte with 32 added.
        if bytes[i..].starts_with(b"\x1b[M") && bytes.len() >= i + 6 {
            let row = usize::from(bytes[i + 5]).saturating_sub(32);
            if row > offset && row - offset <= rows {
                out.extend_from_slice(&bytes[i..i + 5]);
                out.push((row - offset + 32).min(255) as u8);
            }
            i += 6;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use boltty_state::attach::Chord;

    fn keys(prefix: Option<&str>) -> Keys {
        let settings = AttachSettings { prefix: prefix.and_then(Chord::parse), ..AttachSettings::default() };
        Keys::new(settings, false, false)
    }

    #[test]
    fn the_prefix_twice_sends_one() {
        let mut k = keys(Some("ctrl+space"));
        assert_eq!(k.feed(b"a\x00\x00b"), vec![
            Action::Send(b"a".to_vec()), Action::Prefixed, Action::Send(vec![0]), Action::Send(b"b".to_vec())
        ]);
        assert_eq!(k.feed(b"\x00d"), vec![Action::Prefixed, Action::Detach]);
        assert_eq!(k.feed(b"\x00x"), vec![Action::Prefixed, Action::Nothing]);
    }

    #[test]
    fn without_a_prefix_only_the_detach_key_is_ours() {
        let mut k = keys(None);
        assert_eq!(k.feed(b"\x00\x02"), vec![Action::Send(vec![0, 2])]);
        assert_eq!(k.feed(b"x\x1c"), vec![Action::Send(b"x".to_vec()), Action::Detach]);
        let mut k = keys(Some("ctrl+b"));
        assert_eq!(k.feed(b"\x1c"), vec![Action::Send(vec![0x1c])]);
    }

    #[test]
    fn mouse_reports_lose_the_status_row() {
        assert_eq!(mouse_to_pane(b"\x1b[<0;5;3M", 1, 23), b"\x1b[<0;5;2M");
        assert_eq!(mouse_to_pane(b"\x1b[<0;5;1M", 1, 23), b"");
        assert_eq!(mouse_to_pane(b"\x1b[M #$", 1, 23), b"\x1b[M #\x23");
    }
}
