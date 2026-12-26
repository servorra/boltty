//! Keys as a terminal sends them once a program asked for more than the plain bytes: Kitty's keyboard protocol
//! (`CSI code ; modifiers : event ; text u`, and arrows and the like with an event type) and xterm's modifyOtherKeys
//! (`CSI 27 ; modifiers ; code ~`).

/// Shift, Alt and Ctrl in a key's modifiers.
const SHIFT: u32 = 1;
const ALT: u32 = 2;
const CTRL: u32 = 4;
/// Caps Lock and Num Lock, which do not make another key.
const LOCKS: u32 = 64 + 128;
/// The longest sequence a key can take; anything longer is not one.
const LONGEST: usize = 64;

/// What happened to a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Event {
    Press,
    Repeat,
    Release,
}

/// A key a terminal sent as an escape sequence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Encoded {
    /// The key: its character without modifiers, or the number the protocol gives it.
    pub(super) code: u32,
    pub(super) event: Event,
    /// The bytes a plain terminal sends for it; empty when it sends none (a Shift key on its own).
    pub(super) legacy: Vec<u8>,
}

impl Encoded {
    /// Whether it is a modifier or lock key on its own.
    pub(super) fn is_modifier(&self) -> bool {
        matches!(self.code, 57358..=57360 | 57441..=57454)
    }
}

/// How many bytes the escape sequence `bytes` starts with takes; None when its end has not come yet.
pub(super) fn sequence_length(bytes: &[u8]) -> Option<usize> {
    match bytes {
        [0x1b, b'[', rest @ ..] => {
            let body = rest.iter().take_while(|b| (0x20..=0x3f).contains(*b)).count();
            // Something that ends no sequence (a control key) is a key of its own.
            rest.get(body).map(|last| body + if (0x40..=0x7e).contains(last) { 3 } else { 2 })
        }
        [0x1b, b'O', last, ..] if last.is_ascii_graphic() => Some(3),
        [0x1b, next, ..] if *next >= 0x20 && *next != 0x7f => Some((1 + super::utf8_length(*next)).min(bytes.len())),
        _ => Some(1),
    }
}

/// Where an encoded key begins that `bytes` ends in the middle of; its length when there is none.
pub(super) fn cut_key(bytes: &[u8]) -> usize {
    let Some(at) = bytes.iter().rposition(|b| *b == 0x1b) else { return bytes.len() };
    let tail = &bytes[at..];
    let begun = tail.len() > 2 && tail.len() < LONGEST && tail[1] == b'[' && tail[2].is_ascii_digit();
    if begun && sequence_length(tail).is_none() { at } else { bytes.len() }
}

/// The numbers of a parameter: `code:shifted:base`, an empty one as None. None when it holds anything else.
fn numbers(part: &str) -> Option<Vec<Option<u32>>> {
    part.split(':').map(|n| if n.is_empty() { Some(None) } else { n.parse().ok().map(Some) }).collect()
}

/// The key the sequence `bytes` (whole, from ESC to its last byte) encodes. None when it is not an encoded key: a
/// sequence a plain terminal sends too.
pub(super) fn parse(bytes: &[u8]) -> Option<Encoded> {
    let body = bytes.strip_prefix(b"\x1b[").filter(|_| bytes.len() <= LONGEST)?;
    let (last, body) = body.split_last()?;
    let parts: Vec<Vec<Option<u32>>> =
        std::str::from_utf8(body).ok()?.split(';').map(numbers).collect::<Option<_>>()?;
    let number = |part: usize, at: usize| parts.get(part).and_then(|p| p.get(at)).copied().flatten();
    let modifiers = number(1, 0).unwrap_or(1).saturating_sub(1) & !LOCKS;
    let event = match number(1, 1) {
        None | Some(1) => Event::Press,
        Some(2) => Event::Repeat,
        Some(3) => Event::Release,
        Some(_) => return None,
    };
    match last {
        b'u' => {
            let code = number(0, 0)?;
            let text: Vec<u32> = parts.get(2).into_iter().flatten().flatten().copied().collect();
            let key = Key { code, shifted: number(0, 1), base: number(0, 2) };
            Some(Encoded { code, event, legacy: key.legacy(modifiers, &text) })
        }
        b'~' if number(0, 0) == Some(27) && parts.len() == 3 => {
            let code = number(2, 0)?;
            let key = Key { code, shifted: None, base: None };
            Some(Encoded { code, event: Event::Press, legacy: key.legacy(modifiers, &[]) })
        }
        // An arrow, Page Up and the like, with an event type or a lock: a plain terminal's sequence without them.
        b'A'..=b'H' | b'P'..=b'S' | b'~' if parts.len() == 2 && (parts[1].len() > 1 || number(1, 0)? > LOCKS_FROM) => {
            let code = number(0, 0)?;
            let last = char::from(*last);
            let plain = match (modifiers, last) {
                (0, '~') => format!("\x1b[{code}~"),
                (0, 'P'..='S') => format!("\x1bO{last}"),
                (0, _) => format!("\x1b[{last}"),
                _ => format!("\x1b[{code};{}{last}", modifiers + 1),
            };
            // Letters and numbers name different keys, so a letter's code is kept apart from the numbers.
            let code = if last == '~' { code } else { u32::from(last) << 16 };
            Some(Encoded { code, event, legacy: plain.into_bytes() })
        }
        _ => None,
    }
}

/// The first modifier parameter that holds a lock.
const LOCKS_FROM: u32 = 64;

struct Key {
    code: u32,
    shifted: Option<u32>,
    base: Option<u32>,
}

impl Key {
    /// The bytes a plain terminal sends for this key with `modifiers`; `text` is what the terminal says it types.
    fn legacy(&self, modifiers: u32, text: &[u32]) -> Vec<u8> {
        let character = |code: u32| char::from_u32(code).filter(|c| !matches!(u32::from(*c), 0xe000..=0xf8ff));
        let mut out = Vec::new();
        if modifiers & CTRL != 0 {
            // A letter of another alphabet is the key's own place on the keyboard.
            let code = if self.code < 128 { self.code } else { self.base.unwrap_or(self.code) };
            let byte = match u8::try_from(code) {
                // Ctrl with Shift is another chord than Ctrl alone, which a plain terminal cannot say.
                _ if modifiers != CTRL => return out,
                Ok(b' ') => 0,
                Ok(byte @ (b'a'..=b'z' | b'[' | b'\\' | b']')) => byte & 0x1f,
                _ => return out,
            };
            return vec![byte];
        }
        if modifiers & !(SHIFT | ALT) != 0 {
            return out;
        }
        if modifiers & ALT != 0 {
            out.push(0x1b);
        }
        let shift = modifiers & SHIFT != 0;
        let typed: String = if !text.is_empty() {
            text.iter().filter_map(|code| character(*code)).collect()
        } else {
            let shown = match (shift, self.shifted, character(self.code)) {
                (true, Some(shifted), _) => character(shifted),
                // Without the shifted key, only what the client's own keys need: letters, and `?` on a US keyboard.
                (true, None, Some('/')) => Some('?'),
                (true, None, Some(c)) => Some(c.to_ascii_uppercase()),
                (_, _, c) => c,
            };
            shown.into_iter().collect()
        };
        if typed.is_empty() {
            return Vec::new();
        }
        out.extend_from_slice(typed.as_bytes());
        out
    }
}

/// `bytes` as a plain terminal would have sent them: encoded presses as their bytes, releases left out. For the
/// screens the client reads itself, where a key pressed just before the terminal was asked for plain keys may still
/// come encoded.
pub(in crate::attach) fn plain(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut rest = bytes;
    while let [first, ..] = rest {
        let length = if *first == 0x1b { sequence_length(rest).unwrap_or(rest.len()) } else { 1 };
        let (piece, after) = rest.split_at(length);
        match parse(piece) {
            Some(key) if key.event == Event::Release => {}
            Some(key) => out.extend(key.legacy),
            None => out.extend_from_slice(piece),
        }
        rest = after;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(bytes: &[u8]) -> (Event, Vec<u8>) {
        assert_eq!(sequence_length(bytes), Some(bytes.len()), "{bytes:?}");
        let key = parse(bytes).unwrap_or_else(|| panic!("{bytes:?} is a key"));
        (key.event, key.legacy)
    }

    #[test]
    fn encoded_keys_as_plain_bytes() {
        for (sent, plain) in [
            (&b"\x1b[32;5u"[..], &b"\0"[..]),
            (b"\x1b[32;5:1u", b"\0"),
            (b"\x1b[32;69u", b"\0"),
            (b"\x1b[27;5;32~", b"\0"),
            (b"\x1b[92;5u", b"\x1c"),
            (b"\x1b[98;5u", b"\x02"),
            (b"\x1b[1080::98;5u", b"\x02"),
            (b"\x1b[98;6u", b""),
            (b"\x1b[100u", b"d"),
            (b"\x1b[100;;100u", b"d"),
            (b"\x1b[47:63;2;63u", b"?"),
            (b"\x1b[47;2u", b"?"),
            (b"\x1b[97;2u", b"A"),
            (b"\x1b[97;3u", b"\x1ba"),
            (b"\x1b[13u", b"\r"),
            (b"\x1b[27u", b"\x1b"),
            (b"\x1b[57441;2u", b""),
            (b"\x1b[1;1:1A", b"\x1b[A"),
            (b"\x1b[1;129C", b"\x1b[C"),
            (b"\x1b[5;1:1~", b"\x1b[5~"),
            (b"\x1b[1;5:1D", b"\x1b[1;5D"),
        ] {
            assert_eq!(key(sent), (Event::Press, plain.to_vec()), "{:?}", String::from_utf8_lossy(sent));
        }
        assert_eq!(key(b"\x1b[32;5:3u").0, Event::Release);
        assert_eq!(key(b"\x1b[1;1:3A").0, Event::Release);
        assert_eq!(key(b"\x1b[32;5:2u").0, Event::Repeat);
    }

    #[test]
    fn a_plain_terminals_sequences_are_not_encoded_keys() {
        for sent in [
            &b"\x1b[A"[..], b"\x1b[1;5C", b"\x1b[5~", b"\x1b[200~", b"\x1b[<0;5;3M", b"\x1b[I", b"\x1bOA", b"\x1b[?1u",
            b"\x1b[99999999999u", b"\x1b[32;5:9u",
        ] {
            assert_eq!(parse(sent), None, "{:?}", String::from_utf8_lossy(sent));
        }
    }

    #[test]
    fn a_control_key_after_escape_stands_alone() {
        for (sent, length) in [(&b"\x1b\0"[..], 1), (b"\x1b[\0", 2), (b"\x1bO\0", 2), (b"\x1bx\0", 2), (b"\x1b[5~\0", 4)] {
            assert_eq!(sequence_length(sent), Some(length), "{sent:?}");
        }
    }

    #[test]
    fn a_key_cut_in_two_is_found() {
        assert_eq!(cut_key(b"ab\x1b[32;"), 2);
        for whole in [&b"ab\x1b[32;5u"[..], b"\x1b", b"\x1b[", b"ab", b"\x1b[<0;5"] {
            assert_eq!(cut_key(whole), whole.len());
        }
    }

    #[test]
    fn the_clients_own_screens_read_plain_keys() {
        assert_eq!(plain(b"j\x1b[106u\x1b[106;1:3u\x1b[13u\x1b[A\x1b"), b"jj\r\x1b[A\x1b");
        assert_eq!(plain(b"\x1b[115;1:3u"), b"");
    }
}
