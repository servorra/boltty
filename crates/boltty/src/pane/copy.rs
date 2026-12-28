//! Copy mode in the window (Ctrl+Shift+X, or the palette's "Copy mode"): a keyboard cursor over the pane's history
//! and screen, to select and copy. The rows come from the session server's `rows` (masked, by line number, so the
//! view other clients share never moves); the grid draws them as it draws the pane, with the selection, the last
//! search's matches and the cursor, a `COPY` tag at the top right and a line under the view. Nothing typed while it
//! shows reaches the program. The keys and what they do are `boltty_state::copy_mode`, as in an attached terminal.

use std::sync::Arc;

use boltty_core::{Cell, TerminalSnapshot};
use boltty_state::{
    copy_mode::{self, CopyMode, Key, KeySet, Lines, Outcome},
    copy_rows::{Rows, Source},
};
use gpui::{
    AnyElement, ClipboardItem, Context, FontWeight, IntoElement, Keystroke, ParentElement, Styled, div,
    px,
};
use serde_json::{Map, json};

use super::TerminalPane;
use crate::{control_look::paint, controls::interface_font, tokens as t};

/// Copy mode's state over one pane.
pub struct PaneCopy {
    mode: CopyMode,
    rows: Rows,
}

impl TerminalPane {
    /// Whether copy mode shows in this pane.
    pub fn copy_active(&self) -> bool {
        self.copy.is_some()
    }

    /// Copy mode opens with the cursor at the terminal's cursor and the view where the pane's screen is. False when
    /// the pane has nothing to show yet.
    pub fn copy_open(&mut self, keys: KeySet, cx: &mut Context<Self>) -> bool {
        let Some(snapshot) = self.snapshot.clone() else { return false };
        let Ok(mut rows) = Rows::open(&self.client, &self.tab, snapshot.rows) else { return false };
        let faults = self.record.faults();
        let planted = copy_mode::Faults {
            vi_excludes_cursor: faults.is("copy-vi-excludes-cursor"),
            wrap_newline: faults.is("copy-wrap-newline"),
            follows_output: faults.is("copy-follows-output"),
        };
        let top = rows.next().saturating_sub((snapshot.rows + snapshot.display_offset) as u64);
        let cursor = rows.cursor();
        // The last row is the line under the view.
        let view_rows = snapshot.rows.saturating_sub(1).max(1);
        let mode = CopyMode::open(keys, planted, cursor, top, view_rows, &mut Source {
            rows: &mut rows,
            client: &self.client,
        });
        self.copy = Some(PaneCopy { mode, rows });
        cx.notify();
        true
    }

    /// A key while copy mode shows. Every key is taken: those the table does not know do nothing.
    pub fn copy_key(&mut self, keystroke: &Keystroke, cx: &mut Context<Self>) {
        let Some(key) = key_of(keystroke) else { return };
        let Some(copy) = &mut self.copy else { return };
        let outcome = copy.mode.key(key, &mut Source { rows: &mut copy.rows, client: &self.client });
        match outcome {
            Outcome::Stay | Outcome::Unknown => {}
            Outcome::Leave => self.copy = None,
            Outcome::Copy(text) => {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                self.copy = None;
            }
        }
        cx.notify();
    }

    /// New output arrived while copy mode shows: the rows are read again; the view and cursor stay on their lines.
    pub(super) fn copy_refresh(&mut self) {
        let Some(copy) = &mut self.copy else { return };
        if copy.rows.refresh(&self.client, copy.mode.top, copy.mode.rows).is_err() {
            self.copy = None;
            return;
        }
        copy.mode.update(&mut Source { rows: &mut copy.rows, client: &self.client });
    }

    /// What the grid draws in copy mode: the view's rows as a snapshot of the pane's size (the last row left for the
    /// line under the view), the selection's spans and the matches' fills.
    pub(super) fn copy_grid(&mut self) -> Option<CopyGrid> {
        let (rows, cols) = self.snapshot.as_ref().map(|s| (s.rows, s.cols))?;
        let (foreground, background) = (self.palette.foreground, self.palette.background);
        let accent = super::find::rgb(self.colors.accent);
        let copy = self.copy.as_mut()?;
        let mut source = Source { rows: &mut copy.rows, client: &self.client };
        let mode = &copy.mode;
        let blank = Cell { ch: ' ', fg: foreground, bg: background, color_source: None, style: 0 };
        let mut cells = vec![blank.clone(); rows * cols];
        let mut selection = Vec::new();
        let mut found = Vec::new();
        for r in 0..mode.rows.min(rows) {
            let line = mode.top + r as u64;
            let Some(row) = source.row(line) else { continue };
            for (col, text) in row.cells.iter().enumerate().take(cols) {
                cells[r * cols + col].ch = text.chars().next().unwrap_or(' ');
            }
            let selected: Vec<usize> = (0..cols).filter(|col| mode.selected(line, *col)).collect();
            selection.extend(spans(&selected).into_iter().map(|(start, end)| (r, start, end)));
            let hits = copy_mode::matches(&row, mode.query());
            found.extend(spans(&hits).into_iter().map(|(start, end)| (r, start, end, accent)));
        }
        let cursor = (mode.cursor.line >= mode.top && mode.cursor.line < mode.top + mode.rows as u64)
            .then(|| ((mode.cursor.line - mode.top) as usize, mode.cursor.col.min(cols.saturating_sub(1))));
        let snapshot = TerminalSnapshot { rows, cols, cells, cursor, ..TerminalSnapshot::default() };
        Some(CopyGrid { snapshot: Arc::new(snapshot), selection, found })
    }

    /// The `COPY` tag and the line under the view, with their landmarks; None (and the landmarks absent) outside
    /// copy mode.
    pub(super) fn copy_overlay(&mut self) -> Option<AnyElement> {
        let record = self.record.clone();
        let Some(copy) = &mut self.copy else {
            record.landmark_absent("copy-mode", 0);
            record.landmark_absent("copy-line", 0);
            return None;
        };
        let mode = &copy.mode;
        let hints = match mode.keys() {
            KeySet::Vi => "v select · V lines · Ctrl+V block · y copy · / search · q leave",
            KeySet::Emacs => "Ctrl+Space select · R block · Alt+W copy · Ctrl+S search · q leave",
        };
        let (left, middle) = match mode.prompt_text() {
            Some(prompt) => (format!("{prompt}\u{258f}"), "Enter finds · Esc cancels".to_owned()),
            None => (mode.mode_name().to_owned(), mode.message.clone().unwrap_or_else(|| hints.to_owned())),
        };
        let right = mode.place_text();
        let line_text = format!("{left}  {middle}  {right}");
        let selection =
            mode.selection(&mut Source { rows: &mut copy.rows, client: &self.client }).unwrap_or_default();
        let mut fields = Map::new();
        fields.insert("line".into(), json!(mode.cursor.line));
        fields.insert("col".into(), json!(mode.cursor.col));
        fields.insert("mode".into(), json!(mode.mode_name()));
        fields.insert("selection".into(), json!(selection));
        let colors = &self.colors;
        let tag_fill = self.palette.ansi[3];
        let tag = div()
            .absolute()
            .top(px(t::SPACE_8))
            .right(px(t::SPACE_8))
            .px(px(t::SPACE_4 + 2.0))
            .py(px(t::COPY_TAG_PADDING_Y))
            .rounded(px(t::COPY_TAG_RADIUS))
            .bg(gpui::rgb(u32::from_be_bytes([0, tag_fill[0], tag_fill[1], tag_fill[2]])))
            .text_color(gpui::rgb(u32::from_be_bytes([
                0,
                self.palette.background[0],
                self.palette.background[1],
                self.palette.background[2],
            ])))
            .text_size(px(t::TEXT_STATUS))
            .font_weight(FontWeight(500.0))
            .child("COPY");
        let line = div()
            .absolute()
            .bottom_0()
            .left_0()
            .right_0()
            .flex()
            .items_center()
            .gap(px(t::SPACE_12))
            .px(px(t::SPACE_12))
            .py(px(t::SPACE_4))
            .bg(paint(colors.card, 1.0))
            .border_t_1()
            .border_color(paint(colors.border, 1.0))
            .font_family(interface_font())
            .text_size(px(t::TEXT_STATUS))
            .text_color(paint(colors.muted_foreground, 1.0))
            .child(div().font_weight(FontWeight(600.0)).text_color(paint(colors.foreground, 1.0)).child(left))
            .child(div().child(middle))
            .child(div().flex_1())
            .child(div().child(right))
            .child(record.landmark_with_text("copy-line", 0, line_text));
        Some(
            div()
                .absolute()
                .inset_0()
                .child(tag)
                .child(line)
                .child(record.landmark_with_fields("copy-mode", 0, fields))
                .into_any_element(),
        )
    }
}

/// What the grid draws in copy mode.
pub(super) struct CopyGrid {
    pub snapshot: Arc<TerminalSnapshot>,
    pub selection: Vec<(usize, usize, usize)>,
    pub found: Vec<(usize, usize, usize, [u8; 3])>,
}

/// Runs of consecutive columns, as first column and end (exclusive).
fn spans(cols: &[usize]) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for &col in cols {
        match out.last_mut() {
            Some((_, end)) if *end == col => *end += 1,
            _ => out.push((col, col + 1)),
        }
    }
    out
}

/// A keystroke as copy mode reads it.
pub fn key_of(keystroke: &Keystroke) -> Option<Key> {
    let m = &keystroke.modifiers;
    let named = match keystroke.key.as_str() {
        "up" => Some(Key::Up),
        "down" => Some(Key::Down),
        "left" => Some(Key::Left),
        "right" => Some(Key::Right),
        "pageup" => Some(Key::PageUp),
        "pagedown" => Some(Key::PageDown),
        "escape" => Some(Key::Escape),
        "enter" => Some(Key::Enter),
        "backspace" => Some(Key::Backspace),
        _ => None,
    };
    if let Some(key) = named {
        return Some(key);
    }
    if m.control && !m.alt {
        return match keystroke.key.as_str() {
            "space" => Some(Key::Ctrl(' ')),
            key if key.chars().count() == 1 => key.chars().next().map(|c| Key::Ctrl(c.to_ascii_lowercase())),
            _ => None,
        };
    }
    let typed = keystroke.key_char.clone().or_else(|| (keystroke.key == "space").then(|| " ".to_owned()))?;
    let c = typed.chars().next()?;
    if m.alt && !m.control {
        return Some(Key::Alt(c));
    }
    (!m.control && !m.alt).then_some(Key::Char(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_of_columns() {
        assert_eq!(spans(&[1, 2, 3, 6, 7]), vec![(1, 4), (6, 8)]);
        assert_eq!(spans(&[]), vec![]);
    }
}
