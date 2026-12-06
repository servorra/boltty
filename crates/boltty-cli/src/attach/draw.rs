//! What `boltty-cli attach` draws: a pane's cells, its status line, the picker and the keys screen, each row as the
//! bytes the client builds itself. Nothing a program printed reaches the terminal as it was printed: every cell's
//! character and every name goes through [`shown`], and colours and styles are the client's own SGR.

use boltty_core::{
    Cell, ColorSource, STYLE_BOLD, STYLE_DOUBLE_UNDERLINE, STYLE_FAINT, STYLE_STRIKEOUT, STYLE_TERMINAL_ITALIC,
    STYLE_UNDERCURL, STYLE_UNDERLINE, TerminalSnapshot,
};
use unicode_width::UnicodeWidthChar;

/// What stands in for a character the client never writes: controls (C0, DEL, C1) and bidirectional overrides,
/// embeddings, isolates and marks.
const REPLACEMENT: char = '\u{fffd}';

/// The planted fault `attach-passes-output` for text that is not a pane's cells (names, titles, folders), set once
/// when the client starts.
pub(super) static PASS_TEXT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The character the client writes for `c`. The planted fault `attach-passes-output` writes it as it is.
pub(super) fn shown(c: char, pass: bool) -> char {
    if pass {
        return c;
    }
    let bidi = matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    if c.is_control() || bidi { REPLACEMENT } else { c }
}

/// `text` made safe and cut to `width` cells, with the cells it takes.
pub(super) fn text(text: &str, width: usize) -> (String, usize) {
    let mut out = String::new();
    let mut used = 0;
    let pass = PASS_TEXT.load(std::sync::atomic::Ordering::Relaxed);
    for c in text.chars() {
        let c = shown(c, pass);
        let w = if pass { 1 } else { c.width().unwrap_or(0) };
        if w == 0 {
            continue;
        }
        if used + w > width {
            break;
        }
        out.push(c);
        used += w;
    }
    (out, used)
}

/// The SGR parameters for one cell.
fn sgr(cell: &Cell) -> String {
    let mut parts: Vec<String> = vec!["0".into()];
    let style = cell.style;
    if style & STYLE_BOLD != 0 {
        parts.push("1".into());
    }
    if style & STYLE_FAINT != 0 {
        parts.push("2".into());
    }
    if style & STYLE_TERMINAL_ITALIC != 0 {
        parts.push("3".into());
    }
    if style & STYLE_UNDERCURL != 0 {
        parts.push("4:3".into());
    } else if style & STYLE_DOUBLE_UNDERLINE != 0 {
        parts.push("4:2".into());
    } else if style & STYLE_UNDERLINE != 0 {
        parts.push("4".into());
    }
    if style & STYLE_STRIKEOUT != 0 {
        parts.push("9".into());
    }
    // The program's own colour choice when the snapshot keeps it, so the terminal's palette draws it; the colour
    // as Boltty resolved it otherwise.
    // An inverted cell's colours are already swapped; the source keeps them as the program chose them.
    let (fg, bg) = match cell.color_source {
        Some(source) if source.inverse => {
            parts.push("7".into());
            ((source.fg, cell.bg), (source.bg, cell.fg))
        }
        Some(source) => ((source.fg, cell.fg), (source.bg, cell.bg)),
        None => ((ColorSource::Truecolor, cell.fg), (ColorSource::Truecolor, cell.bg)),
    };
    let colour = |(source, rgb): (ColorSource, [u8; 3]), base: u8| match source {
        ColorSource::Default => format!("{}9", base),
        ColorSource::Indexed(n) if n < 8 => format!("{}{n}", base),
        ColorSource::Indexed(n) if n < 16 => format!("{}{}", base + 6, n - 8),
        ColorSource::Indexed(n) => format!("{}8;5;{n}", base),
        ColorSource::Truecolor => format!("{}8;2;{};{};{}", base, rgb[0], rgb[1], rgb[2]),
    };
    parts.push(colour(fg, 3));
    parts.push(colour(bg, 4));
    format!("\x1b[{}m", parts.join(";"))
}

/// One pane row: the cells of `row` from column 0, as many as `width` holds, then the rest of the row cleared.
fn pane_row(snapshot: &TerminalSnapshot, row: usize, width: usize, pass: bool) -> Vec<u8> {
    let mut out = String::new();
    let mut used = 0;
    let mut last_sgr = String::new();
    let cells = &snapshot.cells[row * snapshot.cols..(row + 1) * snapshot.cols];
    // Blank cells at the row's end on the default background are cleared in one go instead of drawn one by one.
    let blank = |cell: &Cell| {
        cell.ch == ' '
            && cell.style == 0
            && cell.color_source.is_some_and(|source| source.bg == ColorSource::Default && !source.inverse)
    };
    let end = cells.iter().rposition(|cell| !blank(cell)).map_or(0, |last| last + 1);
    let mut col = 0;
    while col < end && used < width {
        let cell = &cells[col];
        let c = shown(cell.ch, pass);
        let w = if pass { 1 } else { c.width().unwrap_or(0) };
        let (c, w) = match w {
            0 => (' ', 1),
            2 if used + 2 > width => (' ', 1),
            w => (c, w),
        };
        let style = sgr(cell);
        if style != last_sgr {
            out.push_str(&style);
            last_sgr = style;
        }
        out.push(c);
        used += w;
        col += w;
    }
    out.push_str("\x1b[0m");
    if used < width {
        out.push_str("\x1b[K");
    }
    out.into_bytes()
}

/// The lines a pane shows for its images: one line in place of each image, at its top row.
fn image_lines(snapshot: &TerminalSnapshot) -> Vec<(usize, usize, String)> {
    snapshot
        .images
        .iter()
        .map(|image| {
            (image.y, image.x, format!("[image {} × {}: shown in the Boltty window only]", image.width, image.height))
        })
        .collect()
}

/// The rows a pane draws in an area of `rows` by `width` cells: its cells, and a placeholder line for each image.
pub(super) fn pane(snapshot: &TerminalSnapshot, rows: usize, width: usize, pass: bool) -> Vec<Vec<u8>> {
    let images = image_lines(snapshot);
    (0..rows)
        .map(|row| {
            if row >= snapshot.rows {
                return b"\x1b[0m\x1b[K".to_vec();
            }
            if let Some((_, x, line)) = images.iter().find(|(y, _, _)| *y == row) {
                let x = (*x).min(width);
                let (shown_line, used) = text(line, width - x);
                let mut out = pane_row(snapshot, row, x, pass);
                // pane_row cleared the rest of the row only when it ended short; the line follows the image's column.
                if out.ends_with(b"\x1b[K") {
                    out.truncate(out.len() - 3);
                }
                out.extend_from_slice(format!("\x1b[0;2m{shown_line}\x1b[0m").as_bytes());
                if x + used < width {
                    out.extend_from_slice(b"\x1b[K");
                }
                return out;
            }
            pane_row(snapshot, row, width, pass)
        })
        .collect()
}

/// The status line: the session's name, the flags, a middle text and the computer's name, in reverse video over
/// the whole width.
pub(super) fn status(name: &str, flags: &[&str], middle: &str, host: &str, width: usize) -> Vec<u8> {
    let mut left = format!(" {name}");
    for flag in flags {
        left.push(' ');
        left.push_str(flag);
    }
    if !middle.is_empty() {
        left.push_str("  ");
        left.push_str(middle);
    }
    let (left, left_used) = text(&left, width);
    let (right, right_used) = text(&format!("{host} "), width);
    let mut line = left;
    let mut used = left_used;
    if left_used + right_used < width {
        line.push_str(&" ".repeat(width - left_used - right_used));
        line.push_str(&right);
        used = width;
    }
    if used < width {
        line.push_str(&" ".repeat(width - used));
    }
    format!("\x1b[0;7m{line}\x1b[0m").into_bytes()
}

/// A line of text over the pane area: dim, plain or chosen (reverse video).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Look {
    Dim,
    Plain,
    Chosen,
}

/// Lines of text drawn in the pane area (the picker, the keys screen), the rows below them cleared.
pub(super) fn lines(lines: &[(Look, String)], rows: usize, width: usize) -> Vec<Vec<u8>> {
    (0..rows)
        .map(|row| match lines.get(row) {
            None => b"\x1b[0m\x1b[K".to_vec(),
            Some((look, line)) => {
                let (line, used) = text(line, width);
                let start = match look {
                    Look::Dim => "\x1b[0;2m",
                    Look::Plain => "\x1b[0m",
                    Look::Chosen => "\x1b[0;7m",
                };
                let mut out = format!("{start}{line}\x1b[0m");
                if used < width {
                    out.push_str("\x1b[K");
                }
                out.into_bytes()
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controls_and_bidi_never_pass() {
        assert_eq!(text("a\u{1b}]52;c;x\u{7}b\u{202e}c\u{9b}d", 80).0, "a\u{fffd}]52;c;x\u{fffd}b\u{fffd}c\u{fffd}d");
        assert_eq!(text("日本", 3), ("日".to_owned(), 2));
    }

    #[test]
    fn status_fills_the_width() {
        let line = String::from_utf8(status("alpha", &["PREFIX"], "", "host", 20)).unwrap();
        assert_eq!(line, "\x1b[0;7m alpha PREFIX  host \x1b[0m");
    }
}
