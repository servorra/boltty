//! Copy mode in an attached terminal (the prefix, then `[`): the pane's history and screen from the session server's
//! `rows` (masked, by line number, never moving the view other clients share), the keys read from what the terminal
//! sends, the view drawn by the client, and a copy sent to the terminal's clipboard.

use base64::Engine;
pub(super) use boltty_state::copy_rows::{Rows, Source};
use boltty_state::copy_mode::{CopyMode, Key, Lines};

use super::draw::shown;

/// The keys in what the terminal sent, each with its bytes (so one copy mode does not take can still be the prefix).
pub(super) fn keys(bytes: &[u8]) -> Vec<(Key, Vec<u8>)> {
    let mut out = Vec::new();
    let mut rest = bytes;
    while let Some(&first) = rest.first() {
        let (key, length) = match rest {
            [0x1b, b'[', b'A', ..] | [0x1b, b'O', b'A', ..] => (Some(Key::Up), 3),
            [0x1b, b'[', b'B', ..] | [0x1b, b'O', b'B', ..] => (Some(Key::Down), 3),
            [0x1b, b'[', b'C', ..] | [0x1b, b'O', b'C', ..] => (Some(Key::Right), 3),
            [0x1b, b'[', b'D', ..] | [0x1b, b'O', b'D', ..] => (Some(Key::Left), 3),
            [0x1b, b'[', b'5', b'~', ..] => (Some(Key::PageUp), 4),
            [0x1b, b'[', b'6', b'~', ..] => (Some(Key::PageDown), 4),
            // Any other sequence is taken whole and does nothing.
            [0x1b, b'[', ..] | [0x1b, b'O', ..] => {
                let end = rest.iter().skip(2).position(|b| (0x40..=0x7e).contains(b)).map_or(rest.len(), |at| at + 3);
                (None, end)
            }
            [0x1b] => (Some(Key::Escape), 1),
            [0x1b, second, ..] if *second >= 0x20 => {
                let length = utf8_length(*second).min(rest.len() - 1);
                let c = std::str::from_utf8(&rest[1..1 + length]).ok().and_then(|s| s.chars().next());
                (c.map(Key::Alt), 1 + length)
            }
            [0x1b, ..] => (Some(Key::Escape), 1),
            [0x00, ..] => (Some(Key::Ctrl(' ')), 1),
            [b'\r', ..] => (Some(Key::Enter), 1),
            [0x7f, ..] | [0x08, ..] => (Some(Key::Backspace), 1),
            [byte @ 0x01..=0x1a, ..] => (Some(Key::Ctrl((b'a' + byte - 1) as char)), 1),
            [byte, ..] if *byte < 0x20 => (None, 1),
            _ => {
                let length = utf8_length(first).min(rest.len());
                let c = std::str::from_utf8(&rest[..length]).ok().and_then(|s| s.chars().next());
                (c.map(Key::Char), length)
            }
        };
        if let Some(key) = key {
            out.push((key, rest[..length].to_vec()));
        }
        rest = &rest[length.max(1)..];
    }
    out
}

fn utf8_length(first: u8) -> usize {
    match first {
        0xc0..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf7 => 4,
        _ => 1,
    }
}

/// The view's rows: the text through the client's filter, the selection in reverse video, the last search's matches
/// dim and underlined.
pub(super) fn view(mode: &CopyMode, lines: &mut dyn Lines, area_rows: usize, width: usize) -> Vec<Vec<u8>> {
    (0..area_rows)
        .map(|r| {
            let line = mode.top + r as u64;
            let Some(row) = lines.row(line) else { return b"\x1b[0m\x1b[K".to_vec() };
            let hits = boltty_state::copy_mode::matches(&row, mode.query());
            let mut out = String::new();
            let mut used = 0;
            let mut last = "";
            for (col, cell) in row.cells.iter().enumerate() {
                if cell.is_empty() {
                    continue;
                }
                let wide = row.cells.get(col + 1).is_some_and(String::is_empty);
                let cells = if wide { 2 } else { 1 };
                if used + cells > width {
                    break;
                }
                let style = if mode.selected(line, col) {
                    "\x1b[0;7m"
                } else if hits.contains(&col) {
                    "\x1b[0;2;4m"
                } else {
                    "\x1b[0m"
                };
                if style != last {
                    out.push_str(style);
                    last = style;
                }
                out.extend(cell.chars().map(|c| shown(c, false)));
                used += cells;
            }
            out.push_str("\x1b[0m");
            if used < width {
                out.push_str("\x1b[K");
            }
            out.into_bytes()
        })
        .collect()
}

/// The copy sent to the terminal's clipboard: one OSC 52 write the client builds.
pub(super) fn clipboard(text: &str) -> Vec<u8> {
    format!("\x1b]52;c;{}\x07", base64::engine::general_purpose::STANDARD.encode(text)).into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_from_bytes() {
        let read: Vec<Key> = keys(b"v\x1b[Ay\x00\x1bw\x1b\x16").into_iter().map(|(key, _)| key).collect();
        assert_eq!(read, vec![
            Key::Char('v'),
            Key::Up,
            Key::Char('y'),
            Key::Ctrl(' '),
            Key::Alt('w'),
            Key::Escape,
            Key::Ctrl('v')
        ]);
    }

    #[test]
    fn a_copy_is_one_osc_52() {
        assert_eq!(clipboard("beta"), b"\x1b]52;c;YmV0YQ==\x07");
    }
}
