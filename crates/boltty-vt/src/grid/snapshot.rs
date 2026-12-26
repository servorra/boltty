// Modified by the Boltty project; see FORK.md in this crate.
//! Saving a grid of cells and reading it back in another process.
//!
//! Every struct is taken apart field by field with no `..`, so a field added later is a compile error here
//! until it is saved. The ring buffer is written exactly as it is held (its physical rows, start and lengths),
//! so the restored grid scrolls, resizes and evicts history exactly like the saved one.
//!
//! A row is written cell by cell. Each cell starts with a tag byte: [`SAME_STYLE`] when its colours, flags and
//! extras equal the previous cell's (the common case), [`SPACE`] when its character is a space. Otherwise the
//! character follows as UTF-8 and the style in full. A screen of plain text costs about one byte per cell.
//! A trimmed row is written at its full width too, so builds that do not trim read the same state; every row is
//! trimmed when it is read, and the ones on the screen store all their cells again once they are written to.

use std::sync::Arc;

use super::{Charsets, Cursor, Grid, Row, Storage};
use crate::faults;
use crate::index::{Column, Line, Point};
use crate::term::cell::{Cell, CellExtra, Flags, Hyperlink};
use crate::vte::ansi::{CharsetIndex, Color, NamedColor, Rgb, StandardCharset};
use crate::vte::snapshot::{Reader, Result, Writer, error};

/// The cell's colours, flags and extras equal the previous cell's in the same row.
const SAME_STYLE: u8 = 1;
/// The cell's character is a space; no character follows.
const SPACE: u8 = 2;

/// The widest row and the most rows a saved grid may hold: far above what Boltty creates, low enough that a
/// damaged length cannot make the reader allocate without bound.
const MAX_COLUMNS: usize = 1 << 16;
const MAX_ROWS: usize = 1 << 24;
/// Zero-width characters kept on one cell (Alacritty keeps every one, so a bound is only a sanity check).
const MAX_ZEROWIDTH: usize = 1 << 16;

/// Every named colour. A colour is saved as its number (`NamedColor as u16`) and read back by finding it here,
/// so a number that is not a named colour is refused.
const NAMED_COLORS: [NamedColor; NAMED_COLOR_COUNT] = [
    NamedColor::Black,
    NamedColor::Red,
    NamedColor::Green,
    NamedColor::Yellow,
    NamedColor::Blue,
    NamedColor::Magenta,
    NamedColor::Cyan,
    NamedColor::White,
    NamedColor::BrightBlack,
    NamedColor::BrightRed,
    NamedColor::BrightGreen,
    NamedColor::BrightYellow,
    NamedColor::BrightBlue,
    NamedColor::BrightMagenta,
    NamedColor::BrightCyan,
    NamedColor::BrightWhite,
    NamedColor::Foreground,
    NamedColor::Background,
    NamedColor::Cursor,
    NamedColor::DimBlack,
    NamedColor::DimRed,
    NamedColor::DimGreen,
    NamedColor::DimYellow,
    NamedColor::DimBlue,
    NamedColor::DimMagenta,
    NamedColor::DimCyan,
    NamedColor::DimWhite,
    NamedColor::BrightForeground,
    NamedColor::DimForeground,
];

/// How many named colours there are; the test `every_named_color_reads_back` keeps it true.
const NAMED_COLOR_COUNT: usize = 29;

pub(crate) fn save_rgb(w: &mut Writer, rgb: Rgb) {
    let Rgb { r, g, b } = rgb;
    w.u8(r);
    w.u8(g);
    w.u8(b);
}

pub(crate) fn restore_rgb(r: &mut Reader<'_>) -> Result<Rgb> {
    Ok(Rgb { r: r.u8()?, g: r.u8()?, b: r.u8()? })
}

pub(crate) fn save_color(w: &mut Writer, color: Color) {
    match color {
        Color::Named(named) => {
            w.u8(0);
            w.u16(named as u16);
        },
        Color::Spec(rgb) => {
            w.u8(1);
            save_rgb(w, rgb);
        },
        Color::Indexed(index) => {
            w.u8(2);
            w.u8(index);
        },
    }
}

pub(crate) fn restore_color(r: &mut Reader<'_>) -> Result<Color> {
    Ok(match r.u8()? {
        0 => {
            let code = r.u16()?;
            let named = NAMED_COLORS
                .iter()
                .copied()
                .find(|named| *named as u16 == code)
                .ok_or_else(|| error(format!("{code} is not a named colour")))?;
            Color::Named(named)
        },
        1 => Color::Spec(restore_rgb(r)?),
        2 => Color::Indexed(r.u8()?),
        tag => return Err(error(format!("{tag} is not a colour kind"))),
    })
}

fn save_char(w: &mut Writer, c: char) {
    let mut buf = [0; 4];
    for byte in c.encode_utf8(&mut buf).as_bytes() {
        w.u8(*byte);
    }
}

fn restore_char(r: &mut Reader<'_>) -> Result<char> {
    let first = r.u8()?;
    let len = match first {
        0x00..=0x7F => 1,
        0xC0..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF7 => 4,
        _ => return Err(error("a cell's character is not UTF-8")),
    };
    let mut buf = [first, 0, 0, 0];
    for byte in buf.iter_mut().take(len).skip(1) {
        *byte = r.u8()?;
    }
    std::str::from_utf8(&buf[..len])
        .ok()
        .and_then(|s| s.chars().next())
        .ok_or_else(|| error("a cell's character is not UTF-8"))
}

fn save_extra(w: &mut Writer, extra: &CellExtra) {
    let CellExtra { zerowidth, underline_color, hyperlink } = extra;
    w.seq(zerowidth.iter(), |w, c| w.char(*c));
    w.option(*underline_color, save_color);
    w.option(hyperlink.as_ref(), |w, link| {
        w.str(link.id());
        w.str(link.uri());
    });
}

fn restore_extra(r: &mut Reader<'_>) -> Result<CellExtra> {
    let zerowidth = r.seq(4, Reader::char)?;
    if zerowidth.len() > MAX_ZEROWIDTH {
        return Err(error("too many zero-width characters on one cell"));
    }
    let underline_color = r.option(restore_color)?;
    let hyperlink = r.option(|r| {
        let id = r.string()?;
        let uri = r.string()?;
        Ok(Hyperlink::new(Some(id), uri))
    })?;
    Ok(CellExtra { zerowidth, underline_color, hyperlink })
}

fn same_style(a: &Cell, b: &Cell) -> bool {
    a.fg == b.fg && a.bg == b.bg && a.flags == b.flags && a.extra == b.extra
}

fn save_style(w: &mut Writer, cell: &Cell) {
    let Cell { c: _, fg, bg, flags, extra } = cell;
    save_color(w, *fg);
    save_color(w, *bg);
    w.u16(flags.bits());
    w.option(extra.as_deref(), save_extra);
}

fn restore_flags(r: &mut Reader<'_>) -> Result<Flags> {
    let bits = r.u16()?;
    Flags::from_bits(bits).ok_or_else(|| error(format!("{bits:#x} holds unknown cell flags")))
}

/// Writes one cell in full: the character and the style. Used for cursor templates, which have no neighbour.
pub(crate) fn save_cell(w: &mut Writer, cell: &Cell) {
    save_char(w, cell.c);
    save_style(w, cell);
}

pub(crate) fn restore_cell(r: &mut Reader<'_>) -> Result<Cell> {
    let c = restore_char(r)?;
    restore_styled(r, c)
}

fn restore_styled(r: &mut Reader<'_>, c: char) -> Result<Cell> {
    let fg = restore_color(r)?;
    let bg = restore_color(r)?;
    let flags = restore_flags(r)?;
    let extra = r.option(restore_extra)?.map(Arc::new);
    Ok(Cell { c, fg, bg, flags, extra })
}

fn save_row(w: &mut Writer, row: &Row<Cell>) {
    w.usize(row.len());
    w.usize(row.occ as usize);
    let mut previous: Option<&Cell> = None;
    let stored = row.stored();
    for cell in stored {
        let same = previous.is_some_and(|previous| same_style(previous, cell));
        let mut tag = 0;
        if same {
            tag |= SAME_STYLE;
        }
        if cell.c == ' ' {
            tag |= SPACE;
        }
        w.u8(tag);
        if cell.c != ' ' {
            save_char(w, cell.c);
        }
        if !same {
            save_style(w, cell);
        }
        previous = Some(cell);
    }
    // The cells a trimmed row does not store equal the last stored one.
    if let Some(last) = stored.last() {
        for _ in stored.len()..row.len() {
            if last.c == ' ' {
                w.u8(SAME_STYLE | SPACE);
            } else {
                w.u8(SAME_STYLE);
                save_char(w, last.c);
            }
        }
    }
}

fn restore_row(r: &mut Reader<'_>) -> Result<Row<Cell>> {
    let len = r.usize_max(MAX_COLUMNS, "a row's length")?;
    let occ = r.usize_max(len, "a row's occupied length")?;
    // Each cell takes at least its tag byte.
    if len > r.remaining() {
        return Err(error("a row is longer than the saved state"));
    }
    let mut inner: Vec<Cell> = Vec::with_capacity(len);
    for _ in 0..len {
        let tag = r.u8()?;
        if tag & !(SAME_STYLE | SPACE) != 0 {
            return Err(error(format!("{tag} is not a cell tag")));
        }
        let c = if tag & SPACE != 0 { ' ' } else { restore_char(r)? };
        let cell = if tag & SAME_STYLE != 0 {
            let previous = inner.last().ok_or_else(|| error("a row's first cell refers to the cell before it"))?;
            // Sharing the extras the way the saved grid did keeps memory as it was.
            Cell { c, fg: previous.fg, bg: previous.bg, flags: previous.flags, extra: previous.extra.clone() }
        } else {
            restore_styled(r, c)?
        };
        inner.push(cell);
    }
    // Builds up to 2.6.5 could count too few occupied cells in a widened row; the ones after them must be equal.
    let last = inner.len().saturating_sub(1);
    let differs = inner[occ..].iter().rposition(|cell| *cell != inner[last]);
    let mut row = Row::from_vec(inner, differs.map_or(occ, |index| occ + index + 1));
    // The planted `restore-untrimmed` keeps every row as wide as it was saved.
    if !faults::planted("restore-untrimmed") {
        row.trim();
    }
    Ok(row)
}

pub(crate) fn save_point(w: &mut Writer, point: Point) {
    let Point { line: Line(line), column: Column(column) } = point;
    w.i32(line);
    w.usize(column);
}

pub(crate) fn restore_point(r: &mut Reader<'_>) -> Result<Point> {
    let line = Line(r.i32()?);
    let column = Column(r.usize()?);
    Ok(Point { line, column })
}

const CHARSET_INDICES: [CharsetIndex; 4] =
    [CharsetIndex::G0, CharsetIndex::G1, CharsetIndex::G2, CharsetIndex::G3];

pub(crate) fn charset_index_code(index: CharsetIndex) -> u8 {
    match index {
        CharsetIndex::G0 => 0,
        CharsetIndex::G1 => 1,
        CharsetIndex::G2 => 2,
        CharsetIndex::G3 => 3,
    }
}

pub(crate) fn restore_charset_index(r: &mut Reader<'_>) -> Result<CharsetIndex> {
    let code = r.u8()?;
    CHARSET_INDICES.get(usize::from(code)).copied().ok_or_else(|| error(format!("{code} is not a charset")))
}

fn save_charsets(w: &mut Writer, charsets: &Charsets) {
    for index in CHARSET_INDICES {
        w.u8(match charsets[index] {
            StandardCharset::Ascii => 0,
            StandardCharset::SpecialCharacterAndLineDrawing => 1,
        });
    }
}

fn restore_charsets(r: &mut Reader<'_>) -> Result<Charsets> {
    let mut charsets = Charsets::default();
    for index in CHARSET_INDICES {
        charsets[index] = match r.u8()? {
            0 => StandardCharset::Ascii,
            1 => StandardCharset::SpecialCharacterAndLineDrawing,
            code => return Err(error(format!("{code} is not a character set"))),
        };
    }
    Ok(charsets)
}

fn save_cursor(w: &mut Writer, cursor: &Cursor<Cell>) {
    let Cursor { point, template, charsets, input_needs_wrap } = cursor;
    save_point(w, *point);
    save_cell(w, template);
    save_charsets(w, charsets);
    w.bool(*input_needs_wrap);
}

fn restore_cursor(r: &mut Reader<'_>, lines: usize, columns: usize, what: &str) -> Result<Cursor<Cell>> {
    let point = restore_point(r)?;
    if point.line.0 < 0 || point.line.0 as usize >= lines || point.column.0 >= columns {
        return Err(error(format!("the {what} lies outside the screen")));
    }
    let template = restore_cell(r)?;
    let charsets = restore_charsets(r)?;
    let input_needs_wrap = r.bool()?;
    Ok(Cursor { point, template, charsets, input_needs_wrap })
}

/// Writes a grid: cursors, the ring buffer's rows as held, and the scrolling state.
pub(crate) fn save_grid(w: &mut Writer, grid: &Grid<Cell>) {
    let Grid {
        cursor,
        saved_cursor,
        raw,
        columns,
        lines,
        display_offset,
        max_scroll_limit,
        evicted_lines,
        anchor_revision,
        // Rows are trimmed as they are read.
        untrimmed: _,
        looked_at: _,
        trimmed: _,
    } = grid;
    w.usize(*columns);
    w.usize(*lines);
    save_cursor(w, cursor);
    save_cursor(w, saved_cursor);
    let Storage { inner, zero, visible_lines, len } = raw;
    w.usize(*zero);
    w.usize(*visible_lines);
    w.usize(*len);
    w.seq(inner.iter(), save_row);
    w.usize(*display_offset);
    w.usize(*max_scroll_limit);
    w.u64(*evicted_lines);
    w.u64(*anchor_revision);
}

/// Reads what [`save_grid`] wrote, checking that the rows, cursors and offsets fit together so the grid can
/// never index out of bounds.
pub(crate) fn restore_grid(r: &mut Reader<'_>) -> Result<Grid<Cell>> {
    let columns = r.usize_max(MAX_COLUMNS, "the column count")?;
    let lines = r.usize_max(MAX_ROWS, "the line count")?;
    if columns == 0 || lines == 0 {
        return Err(error("a grid has no columns or no lines"));
    }
    let cursor = restore_cursor(r, lines, columns, "cursor")?;
    let saved_cursor = restore_cursor(r, lines, columns, "saved cursor")?;
    let zero = r.usize()?;
    let visible_lines = r.usize()?;
    let len = r.usize()?;
    let inner = r.seq(2 * 8, restore_row)?;
    if inner.len() > MAX_ROWS {
        return Err(error("too many rows"));
    }
    if visible_lines != lines || len < lines || len > inner.len() || zero >= inner.len() {
        return Err(error("the row buffer does not match the grid's size"));
    }
    let raw = Storage { inner, zero, visible_lines, len };
    // The rows in use must be exactly as wide as the grid; rows past `len` are spare and are reset before use.
    for index in 0..len {
        let physical = (zero + index) % raw.inner.len();
        if raw.inner[physical].len() != columns {
            return Err(error("a row in use is not as wide as the grid"));
        }
    }
    // Builds up to 2.6.5 could scroll the view past the history they had. The planted `old-limits-refused` refuses that.
    let display_offset = if faults::planted("old-limits-refused") {
        r.usize_max(len - lines, "the display offset")?
    } else {
        r.usize()?.min(len - lines)
    };
    let max_scroll_limit = r.usize_max(MAX_ROWS, "the history limit")?;
    let evicted_lines = r.u64()?;
    let anchor_revision = r.u64()?;
    Ok(Grid {
        cursor,
        saved_cursor,
        raw,
        columns,
        lines,
        display_offset,
        max_scroll_limit,
        evicted_lines,
        anchor_revision,
        untrimmed: 0,
        looked_at: evicted_lines + (len - lines) as u64,
        trimmed: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_named_color_reads_back() {
        // One arm per variant: a new named colour breaks this match until it is added to the table.
        let count = |named: NamedColor| match named {
            NamedColor::Black
            | NamedColor::Red
            | NamedColor::Green
            | NamedColor::Yellow
            | NamedColor::Blue
            | NamedColor::Magenta
            | NamedColor::Cyan
            | NamedColor::White
            | NamedColor::BrightBlack
            | NamedColor::BrightRed
            | NamedColor::BrightGreen
            | NamedColor::BrightYellow
            | NamedColor::BrightBlue
            | NamedColor::BrightMagenta
            | NamedColor::BrightCyan
            | NamedColor::BrightWhite
            | NamedColor::Foreground
            | NamedColor::Background
            | NamedColor::Cursor
            | NamedColor::DimBlack
            | NamedColor::DimRed
            | NamedColor::DimGreen
            | NamedColor::DimYellow
            | NamedColor::DimBlue
            | NamedColor::DimMagenta
            | NamedColor::DimCyan
            | NamedColor::DimWhite
            | NamedColor::BrightForeground
            | NamedColor::DimForeground => 29,
        };
        assert_eq!(count(NamedColor::Black), NAMED_COLOR_COUNT);
        for named in &NAMED_COLORS {
            let mut w = Writer::new();
            save_color(&mut w, Color::Named(*named));
            let bytes = w.into_bytes();
            assert_eq!(restore_color(&mut Reader::new(&bytes)), Ok(Color::Named(*named)));
        }
        let distinct: std::collections::BTreeSet<u16> =
            NAMED_COLORS.iter().map(|named| *named as u16).collect();
        assert_eq!(distinct.len(), NAMED_COLOR_COUNT);
    }
}
