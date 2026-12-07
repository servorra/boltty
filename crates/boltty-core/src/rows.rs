//! Snapshot rows in their compact form (`rows_format: "runs"` in the `snapshot` request), shared by the session
//! server, which writes them, and its clients, which read them back into cells.
//!
//! Cells sent one JSON object each cost about 112 bytes a cell and a tree of values on both ends. Here each distinct
//! look of a cell (its colours, where they came from, its style bits) is listed once in `styles`, and each row is its
//! text plus runs of neighbouring cells that share a look:
//!
//! - `styles`: `[[fg, bg, fg_source, bg_source, inverse, style], ...]`. `fg` and `bg` are `0xRRGGBB` as one integer
//!   each; a source is `-1` for the default colour, `-2` for a truecolor or `0` to `255` for an indexed colour, and
//!   both sources are `null` (and `inverse` is `0`) for a cell that carries no colour source. Listed in the order
//!   first met, going through the rows sent top to bottom and each row left to right.
//! - `rows`: `[[row, text, [[count, style_index], ...]], ...]`, where `text` holds one character per cell (exactly
//!   `cols` of them) and the counts of the runs add up to `cols`.

use crate::{Cell, CellColorSource, ColorSource};
use serde_json::{Value, json};
use std::collections::HashMap;

/// Everything about a cell except its character.
type Look = ([u8; 3], [u8; 3], Option<CellColorSource>, u8);

fn look(cell: &Cell) -> Look {
    (cell.fg, cell.bg, cell.color_source, cell.style)
}

fn rgb(color: [u8; 3]) -> u32 {
    u32::from(color[0]) << 16 | u32::from(color[1]) << 8 | u32::from(color[2])
}

fn source_code(source: ColorSource) -> i64 {
    match source {
        ColorSource::Default => -1,
        ColorSource::Truecolor => -2,
        ColorSource::Indexed(index) => i64::from(index),
    }
}

fn style_value((fg, bg, source, style): Look) -> Value {
    match source {
        Some(source) => json!([rgb(fg), rgb(bg), source_code(source.fg), source_code(source.bg), u8::from(source.inverse), style]),
        None => json!([rgb(fg), rgb(bg), null, null, 0, style]),
    }
}

/// The compact form of `rows` (each a row index and its cells, `cols` of them): the `styles` and `rows` members.
pub fn encode<'a>(rows: impl IntoIterator<Item = (usize, &'a [Cell])>) -> (Value, Value) {
    let mut index: HashMap<Look, usize> = HashMap::new();
    let mut styles = Vec::new();
    let mut out = Vec::new();
    for (row, cells) in rows {
        let mut text = String::with_capacity(cells.len());
        let mut runs = Vec::new();
        let mut current: Option<(usize, usize)> = None;
        for cell in cells {
            text.push(cell.ch);
            let look = look(cell);
            let id = *index.entry(look).or_insert_with(|| {
                styles.push(style_value(look));
                styles.len() - 1
            });
            current = match current {
                Some((style, count)) if style == id => Some((style, count + 1)),
                Some((style, count)) => {
                    runs.push(json!([count, style]));
                    Some((id, 1))
                }
                None => Some((id, 1)),
            };
        }
        if let Some((style, count)) = current {
            runs.push(json!([count, style]));
        }
        out.push(json!([row, text, runs]));
    }
    (Value::Array(styles), Value::Array(out))
}

fn color(value: &Value) -> Option<[u8; 3]> {
    let value = u32::try_from(value.as_u64()?).ok().filter(|v| *v <= 0xFF_FFFF)?;
    Some([(value >> 16) as u8, (value >> 8) as u8, value as u8])
}

fn source(value: &Value) -> Option<ColorSource> {
    match value.as_i64()? {
        -1 => Some(ColorSource::Default),
        -2 => Some(ColorSource::Truecolor),
        index => u8::try_from(index).ok().map(ColorSource::Indexed),
    }
}

/// One `styles` entry as a cell with a blank character, or None when it is not well formed.
fn style_cell(value: &Value) -> Option<Cell> {
    let [fg, bg, fg_source, bg_source, inverse, style] = value.as_array()?.as_slice() else { return None };
    let inverse = match inverse.as_u64()? {
        0 => false,
        1 => true,
        _ => return None,
    };
    let color_source = match (fg_source, bg_source) {
        (Value::Null, Value::Null) if !inverse => None,
        (fg, bg) => Some(CellColorSource { fg: source(fg)?, bg: source(bg)?, inverse }),
    };
    Some(Cell {
        ch: ' ',
        fg: color(fg)?,
        bg: color(bg)?,
        color_source,
        style: u8::try_from(style.as_u64()?).ok()?,
    })
}

/// Reads `styles` and `rows` into `cells` (`height` rows of `cols` cells, row after row). With `whole`, every row must
/// be sent; otherwise the rows sent replace those rows of `cells` and the rest stay. With `checked` (always, but for
/// the planted fault `skip-row-checks`) a row whose text or runs do not cover exactly `cols` cells is refused;
/// unchecked, it fills what it covers. None when the rows are not well formed.
pub fn decode(styles: &Value, rows: &Value, height: usize, cols: usize, cells: &mut [Cell], whole: bool, checked: bool)
    -> Option<()>
{
    if cells.len() != height.checked_mul(cols)? {
        return None;
    }
    let styles: Vec<Cell> = styles.as_array()?.iter().map(style_cell).collect::<Option<_>>()?;
    let mut seen = vec![false; height];
    for entry in rows.as_array()? {
        let [row, text, runs] = entry.as_array()?.as_slice() else { return None };
        let row = usize::try_from(row.as_u64()?).ok().filter(|row| *row < height)?;
        seen[row] = true;
        let line = &mut cells[row * cols..(row + 1) * cols];
        let text: Vec<char> = text.as_str()?.chars().collect();
        if checked && text.len() != cols {
            return None;
        }
        let mut at: usize = 0;
        for run in runs.as_array()? {
            let [count, style] = run.as_array()?.as_slice() else { return None };
            let count = usize::try_from(count.as_u64()?).ok().filter(|count| *count > 0)?;
            let style = styles.get(usize::try_from(style.as_u64()?).ok()?)?;
            let end = at.checked_add(count)?;
            if end > cols {
                if checked {
                    return None;
                }
                break;
            }
            for (column, cell) in line.iter_mut().enumerate().take(end).skip(at) {
                *cell = Cell { ch: text.get(column).copied().unwrap_or(' '), ..style.clone() };
            }
            at = end;
        }
        if checked && at != cols {
            return None;
        }
    }
    if whole && seen.iter().any(|seen| !seen) && checked {
        return None;
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(ch: char, fg: [u8; 3], source: Option<CellColorSource>, style: u8) -> Cell {
        Cell { ch, fg, bg: [0, 0, 0], color_source: source, style }
    }

    #[test]
    fn rows_round_trip_and_share_styles() {
        let plain = Some(CellColorSource { fg: ColorSource::Default, bg: ColorSource::Default, inverse: false });
        let red = Some(CellColorSource { fg: ColorSource::Indexed(1), bg: ColorSource::Default, inverse: true });
        let cells = vec![
            cell('a', [1, 2, 3], plain, 0), cell('b', [1, 2, 3], plain, 0), cell('c', [255, 0, 0], red, 1),
            cell('é', [255, 0, 0], red, 1), cell(' ', [1, 2, 3], plain, 0), cell('z', [0, 0, 255], None, 8),
        ];
        let (styles, rows) = encode(cells.chunks(3).enumerate());
        assert_eq!(serde_json::to_string(&styles).unwrap(),
            "[[66051,0,-1,-1,0,0],[16711680,0,1,-1,1,1],[255,0,null,null,0,8]]");
        assert_eq!(serde_json::to_string(&rows).unwrap(), r#"[[0,"abc",[[2,0],[1,1]]],[1,"é z",[[1,1],[1,0],[1,2]]]]"#);
        let mut back = vec![cell('?', [9, 9, 9], None, 0); 6];
        decode(&styles, &rows, 2, 3, &mut back, true, true).unwrap();
        assert_eq!(serde_json::to_value(&back).unwrap(), serde_json::to_value(&cells).unwrap());
    }

    #[test]
    fn malformed_rows_are_refused() {
        let styles = json!([[0, 0, -1, -1, 0, 0]]);
        let mut cells = vec![cell(' ', [0, 0, 0], None, 0); 4];
        let decode = |rows: Value, cells: &mut [Cell]| decode(&styles, &rows, 2, 2, cells, false, true);
        assert!(decode(json!([[0, "ab", [[2, 0]]]]), &mut cells).is_some());
        assert!(decode(json!([[0, "a", [[2, 0]]]]), &mut cells).is_none(), "short text");
        assert!(decode(json!([[0, "ab", [[1, 0]]]]), &mut cells).is_none(), "runs short of the row");
        assert!(decode(json!([[0, "ab", [[3, 0]]]]), &mut cells).is_none(), "runs past the row");
        assert!(decode(json!([[0, "ab", [[2, 1]]]]), &mut cells).is_none(), "style out of range");
        assert!(decode(json!([[2, "ab", [[2, 0]]]]), &mut cells).is_none(), "row out of range");
        assert!(super::decode(&json!([[0, 0, -3, -1, 0, 0]]), &json!([]), 2, 2, &mut cells, false, true).is_none());
        assert!(super::decode(&styles, &json!([[0, "ab", [[2, 0]]]]), 2, 2, &mut cells, true, true).is_none(),
            "a whole snapshot with a row missing");
        // Unchecked (the planted fault `skip-row-checks`), a short row fills what it covers.
        assert!(super::decode(&styles, &json!([[0, "a", [[1, 0]]]]), 2, 2, &mut cells, false, false).is_some());
    }
}
