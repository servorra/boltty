//! The pane's command blocks: what is drawn over the grid, and the space between blocks.
//! The space is drawing only: rows keep their places on the program's screen, and the mouse maps through the space
//! to the rows under it.

use std::{rc::Rc, sync::Arc};

use boltty_core::{MODE_ALT_SCREEN, TerminalSnapshot};
use boltty_state::blocks::{self, Breath, Spacing};
use gpui::{AnyElement, Context, IntoElement, ParentElement, Styled, Window, div, px};

use super::{TerminalPane, actions};
use crate::{
    blocks_view::{self, Look},
    cards_view, tokens as t,
};

/// What the pane draws: the snapshot as drawn, each row's top when blocks have space between them, what goes under
/// the grid (cards' header bands) and the blocks over it.
pub(super) struct Drawn {
    pub snapshot: Option<Arc<TerminalSnapshot>>,
    pub tops: Option<Rc<[f32]>>,
    pub underlay: Option<AnyElement>,
    pub overlay: Option<AnyElement>,
}

/// The rulebook's space between blocks at `scale`, in whole device pixels; the divider is one device pixel.
fn spacing(scale: f32) -> Spacing {
    let device = |logical: f32| (logical * scale).round();
    Spacing {
        below: device(t::BLOCK_SPACE_BELOW),
        line: 1.0,
        above: device(t::BLOCK_SPACE_ABOVE),
        meta: device(t::BLOCK_META_ROW_HEIGHT),
        meta_gap: device(t::BLOCK_META_GAP),
    }
}

impl TerminalPane {
    pub(super) fn blocks_drawn(&mut self, window: &Window, cx: &mut Context<Self>) -> Drawn {
        let m = self.metrics.get();
        self.breath = None;
        let Some(snapshot) = self.snapshot.clone().filter(|_| m.scale > 0.0) else {
            return Drawn {
                snapshot: self.snapshot.clone(),
                tops: None,
                underlay: None,
                overlay: None,
            };
        };
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| {
                i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
            });
        let mut shown = blocks_view::shown(&snapshot, &self.blocks, now_ms, self.home.as_deref());
        // The planted `duration-bare` draws a finished block's duration alone, without the word before it.
        if self.record.faults().is("duration-bare") {
            for word in shown
                .blocks
                .iter_mut()
                .flat_map(|block| block.meta.iter_mut())
            {
                if let Some(bare) = word.text.strip_prefix(blocks_view::TOOK) {
                    word.text = bare.to_owned();
                }
            }
        }
        // A running time counts on only while the window has the focus, as every animation does: an unfocused window
        // draws no frames, and the count is right again on the frame the focus brings back.
        if shown.counting && self.window_active && self.tick.is_none() {
            let wait =
                std::time::Duration::from_millis(1000 - now_ms.rem_euclid(1000).unsigned_abs() + 5);
            self.tick = Some(cx.spawn(async move |pane, cx| {
                cx.background_executor().timer(wait).await;
                let _ = pane.update(cx, |pane, cx| {
                    pane.tick = None;
                    cx.notify();
                });
            }));
        }
        // Space between blocks on the normal screen, in both input modes: each block's header gets a row of its own
        // above the command, so a command as wide as the grid never runs under it. The planted fault draws Classic
        // input's headers on the command's row again, at its end over blanked cells.
        let headers_on_command_row =
            self.input.is_none() && self.record.faults().block_header_over_text();
        // Cards keep the rows evenly spaced (the planted `cards-breath-on` fault spaces them as quiet blocks).
        let even_rows = self.cards && !self.record.faults().cards_breath_on();
        if !headers_on_command_row && !even_rows && snapshot.modes & MODE_ALT_SCREEN == 0 {
            let spacing = spacing(m.scale);
            let pad = (t::PANE_PADDING * m.scale).floor();
            let visible = m.pane_height - 2.0 * pad;
            match blocks::breathe_spaced(
                &shown.cards,
                &snapshot,
                m.line_height,
                spacing,
                visible,
                self.lift,
            ) {
                Some(breath) => {
                    self.lift = self.lift.min(breath.shift);
                    blocks_view::lifted_sticky(&mut shown, &breath, m.line_height);
                    self.breath = Some((breath, spacing));
                }
                None => self.lift = 0.0,
            }
        }
        // The planted fault names another block than the one whose command row is off the top: the oldest block
        // the server lists, or none when that is the same one.
        if self.record.faults().sticky_wrong_block()
            && let Some(sticky) = shown.sticky.take()
        {
            let oldest = self.blocks["blocks"]
                .as_array()
                .and_then(|blocks| blocks.first())
                .and_then(|block| block["command"].as_str())
                .map(str::trim)
                .filter(|command| *command != sticky.command)
                .map(str::to_owned);
            shown.sticky = oldest.map(|command| blocks_view::StickyLine { command, ..sticky });
        }
        if self.cards {
            return self.cards_drawn(&snapshot, &mut shown, window);
        }
        self.cards_landmarks_written(0, window);
        self.bar_places = self.quiet_places(&shown, m);
        if shown.blocks.is_empty() && shown.sticky.is_none() {
            blocks_view::sticky_absent(&self.record, self.focus.is_focused(window));
            self.meta_landmarks_written(Vec::new());
            return Drawn {
                snapshot: Some(snapshot),
                tops: None,
                underlay: None,
                overlay: None,
            };
        }
        // Meta text at the end of the command row needs its cells blanked; in a row of its own it needs none.
        let widths = self
            .breath
            .is_none()
            .then(|| blocks_view::meta_widths(&shown, window));
        let drawn = if shown.blocks.is_empty() {
            snapshot
        } else {
            Arc::new(blocks_view::decorate(
                &snapshot,
                &shown,
                widths.as_deref(),
                m,
            ))
        };
        let look = Look {
            colors: &self.colors,
            palette: &self.palette,
            text: &self.text,
            record: &self.record,
            landmarks: self.focus.is_focused(window),
            meta_base: self.record.enabled().then(|| self.meta_base(window)),
            spaced: self
                .breath
                .as_ref()
                .map(|(breath, spacing)| (breath, *spacing)),
        };
        let (overlay, written) = blocks_view::overlay(&shown, m, &look);
        let tops = self
            .breath
            .as_ref()
            .map(|(breath, _)| Rc::from(breath.tops.as_slice()));
        self.meta_landmarks_written(written);
        Drawn {
            snapshot: Some(drawn),
            tops,
            underlay: None,
            overlay: Some(overlay),
        }
    }

    /// The blocks as cards: no sticky line and no meta text, each block framed with its exit badge and duration in
    /// its header band (`cards_view`). The rows keep their places, unless the planted fault spaced them.
    fn cards_drawn(
        &mut self,
        snapshot: &Arc<TerminalSnapshot>,
        shown: &mut blocks_view::Shown,
        window: &Window,
    ) -> Drawn {
        let m = self.metrics.get();
        shown.sticky = None;
        // The pane that last had the keyboard names its cards in the record, also while Settings holds the keyboard.
        let focused = self.focus.is_focused(window) || self.primary;
        blocks_view::sticky_absent(&self.record, focused);
        self.meta_landmarks_written(Vec::new());
        let texts = cards_view::card_texts(shown, window);
        // Each card's actions bar goes in its header band; the one showing blanks the cells under it.
        let over_text = self.record.faults().actions_over_text();
        let width = actions::bar_width(
            actions::actions(
                true,
                self.post_ai,
                self.record.faults().ask_agent_in_post_ai(),
            )
            .len(),
        );
        self.bar_places = shown
            .cards
            .iter()
            .zip(&texts)
            .filter(|(card, _)| card.first_row < snapshot.rows)
            .map(|(card, text)| {
                let last_row = card.last_row.min(snapshot.rows - 1).max(card.first_row);
                let (centre_y, right) =
                    cards_view::bar_anchor(card.first_row, last_row, text, m, width, over_text);
                actions::BarPlace {
                    block: card.id.clone(),
                    first_row: card.first_row,
                    last_row,
                    centre_y,
                    right,
                }
            })
            .collect();
        let bar = self
            .shown_actions()
            .filter(|_| !over_text)
            .map(|place| (place.block.clone(), place.right - width * m.scale));
        let look = Look {
            colors: &self.colors,
            palette: &self.palette,
            text: &self.text,
            record: &self.record,
            landmarks: focused,
            meta_base: None,
            spaced: None,
        };
        let (drawn, underlay, overlay, written) = cards_view::cards_layers(
            snapshot,
            shown,
            &texts,
            m,
            &look,
            bar.as_ref().map(|(block, left)| (block.as_str(), *left)),
        );
        self.cards_landmarks_written(written, window);
        Drawn {
            snapshot: Some(Arc::new(drawn)),
            tops: self
                .breath
                .as_ref()
                .map(|(breath, _)| Rc::from(breath.tops.as_slice())),
            underlay: Some(underlay),
            overlay: Some(overlay),
        }
    }

    /// Where each quiet block's actions bar goes: centred on its meta row (a row of its own with space between
    /// blocks, else the command row), its right edge the pane's padding in from the pane's right edge.
    fn quiet_places(
        &self,
        shown: &blocks_view::Shown,
        m: crate::grid_element::Metrics,
    ) -> Vec<actions::BarPlace> {
        let pad = (t::PANE_PADDING * m.scale).floor();
        shown
            .cards
            .iter()
            .zip(&shown.blocks)
            .map(|(card, block)| {
                let (top, height) = match &self.breath {
                    Some((breath, spacing)) => {
                        (pad + spacing.meta_top(breath, block.row), spacing.meta)
                    }
                    None => (pad + block.row as f32 * m.line_height, m.line_height),
                };
                actions::BarPlace {
                    block: card.id.clone(),
                    first_row: card.first_row,
                    last_row: card.last_row.max(card.first_row),
                    centre_y: top + height / 2.0,
                    right: m.pane_width - pad,
                }
            })
            .collect()
    }

    /// Notes how many `block-card` landmarks this frame wrote and marks the ones written last frame and not now as
    /// absent (all of them when the pane stops drawing cards or loses the focus).
    fn cards_landmarks_written(&mut self, written: u32, window: &Window) {
        let written = if self.focus.is_focused(window) || self.primary {
            written
        } else {
            0
        };
        if written < self.cards_written {
            for index in written..self.cards_written {
                for name in [
                    "block-card",
                    "block-card-header",
                    "block-card-exit",
                    "block-card-duration",
                ] {
                    self.record.landmark_absent(name, index);
                }
            }
        }
        self.cards_written = written;
    }

    /// The first `meta-text` landmark index of this pane's blocks: 0 in the focused pane (the gates read the focused
    /// pane's first block there), else a range of a thousand per pane from its tab number, so every pane's meta rows
    /// are in the record at once and two panes never share an index.
    fn meta_base(&self, window: &Window) -> u32 {
        if self.focus.is_focused(window) {
            return 0;
        }
        let number: u32 = self
            .tab
            .trim_start_matches(|c: char| !c.is_ascii_digit())
            .parse()
            .unwrap_or(0);
        number.saturating_add(1).saturating_mul(1000)
    }

    /// Notes the `meta-text` landmarks this frame wrote and marks the ones written last frame and not now as absent,
    /// so a block that left the pane (or a pane that lost the focus) leaves no box behind in the record.
    fn meta_landmarks_written(&mut self, written: Vec<u32>) {
        for index in self
            .meta_written
            .iter()
            .filter(|index| !written.contains(index))
        {
            self.record.landmark_absent("meta-text", *index);
        }
        self.meta_written = written;
    }

    /// The focused pane's first text row, named `pane-text` in the control record for the gate's selection drag. Its
    /// `row_tops` field gives every grid row's top in device pixels below row 0's, as drawn: with space between
    /// blocks the rows are not evenly spaced.
    pub(super) fn text_landmark(&self, window: &Window) -> Option<AnyElement> {
        let m = self.metrics.get();
        if !self.record.enabled() || !self.focus.is_focused(window) || m.scale <= 0.0 {
            return None;
        }
        let pad = (t::PANE_PADDING * m.scale).floor();
        let first = self.row_offset(0);
        let tops: Vec<serde_json::Value> = (0..m.rows)
            .map(|row| serde_json::json!((self.row_offset(row) - first).round()))
            .collect();
        let mut fields = serde_json::Map::new();
        fields.insert("row_tops".into(), serde_json::Value::Array(tops));
        // The family the text is drawn with, as resolved, and one cell's width in device px.
        fields.insert(
            "font_family".into(),
            serde_json::json!(self.text.family.as_ref()),
        );
        fields.insert("cell_width".into(), serde_json::json!(m.cell_width));
        Some(
            div()
                .absolute()
                .left(px(pad / m.scale))
                .top(px((pad + self.row_offset(0)) / m.scale))
                .w(px(m.cols as f32 * m.cell_width / m.scale))
                .h(px(m.line_height / m.scale))
                .child(self.record.landmark_with_fields("pane-text", 0, fields))
                .into_any_element(),
        )
    }

    /// The grid row under `dy` device pixels below the grid's origin: through the space between blocks when there
    /// is some, a point in the space belonging to the next block's command row.
    pub(super) fn row_at(&self, dy: f32) -> Option<usize> {
        let (breath, _) = self.breath.as_ref()?;
        let m = self.metrics.get();
        Some(
            breath
                .row_at(dy, m.line_height)
                .min(m.rows.saturating_sub(1)),
        )
    }

    /// A row's top in device pixels below the grid's origin.
    pub(super) fn row_offset(&self, row: usize) -> f32 {
        let m = self.metrics.get();
        self.breath
            .as_ref()
            .and_then(|(breath, _)| breath.tops.get(row).copied())
            .unwrap_or(row as f32 * m.line_height)
    }

    /// The wheel over rows lifted to keep the newest one in view: at the top of the history, up takes the lift
    /// back to show the rows above; down gives it back before the history scrolls. True when it moved the lift.
    pub(super) fn lift_by_wheel(&mut self, lines: f32) -> bool {
        let Some((breath, _)) = self.breath.as_ref() else {
            return false;
        };
        let shift = breath.shift;
        let line_height = self.metrics.get().line_height;
        let at_top = self
            .snapshot
            .as_ref()
            .is_some_and(|s| s.display_offset >= s.history);
        let next = if lines > 0.0 && at_top && self.lift < shift {
            (self.lift + lines * line_height).min(shift)
        } else if lines < 0.0 && self.lift > 0.0 {
            (self.lift + lines * line_height).max(0.0)
        } else {
            return false;
        };
        self.lift = next;
        true
    }
}

/// The rows with space between command blocks, and that space.
pub(super) type Spaced = (Breath, Spacing);
