//! The terminal's history scrolled smoothly. A wheel notch glides the view by pixels to the line it jumps to without
//! smooth scrolling (three lines a notch, as VTE), and a touchpad moves it by its own pixels and settles on a whole
//! line once it rests. The session server keeps showing whole lines: each frame the window tells it the whole line
//! nearest to the drawn offset, and draws the server's rows shifted by what is left over. At rest nothing is left
//! over, so selection, links and copy see the server's rows exactly as without smooth scrolling. Output arriving at
//! the bottom never moves the view.

use std::rc::Rc;

use boltty_core::{MODE_ALT_SCREEN, TerminalSnapshot};
use gpui::{AnyElement, IntoElement, Modifiers, ParentElement, Pixels, Styled, Window, div, px};
use serde_json::{Map, json};

use super::TerminalPane;
use crate::{motion, smooth_scroll};

/// How long a touchpad rests, in motion time, before the view settles on a whole line.
const SETTLE_MS: f64 = 120.0;

/// The history's scroll as the window draws it.
#[derive(Default)]
pub(super) struct Scrollback {
    /// The drawn offset in device px back from the newest row, gliding to its target.
    glide: smooth_scroll::Glide,
    /// The display offset (whole lines back) the window last asked the server for.
    sent: usize,
    /// The snapshot's display offset in the last frame: a change the window did not ask for is followed.
    seen: Option<usize>,
    /// The history's length in the last frame.
    history: usize,
    /// Lines back that wheel notches asked for since the last frame.
    lines: i64,
    /// Device px back that a touchpad moved since the last frame.
    pixels: f32,
    /// When the touchpad last moved the view (motion time), until the view settles on a whole line.
    touched: Option<f64>,
    /// The planted `output-glides`: output at the bottom is gliding into place, and the server is not told.
    drifting: bool,
    /// `sent` changed without a glide (a notch with smooth scrolling off, the server's own move): the next frame
    /// draws the view there at once.
    place: bool,
    /// Device px the rows are drawn lower than the server's rows put them, in the last frame.
    shift: f32,
}

impl Scrollback {
    /// Whether the view is on its way somewhere, so a change of the server's offset is the window's own doing.
    fn busy(&self) -> bool {
        self.glide.moving() || self.touched.is_some() || self.lines != 0 || self.pixels != 0.0
    }
}

impl TerminalPane {
    /// Whether the wheel glides the history in this window now: smooth scrolling on, and the window has the focus.
    pub(super) fn history_glides(&self, window: &Window) -> bool {
        smooth_scroll::glides(self.record.faults()) && window.is_window_active()
    }

    /// Whether the wheel moves the history (not a program's mouse reports or arrow keys, not the wheel's lift at the
    /// top of the history).
    pub(super) fn history_takes_wheel(&self, modifiers: Modifiers, up: bool) -> bool {
        let (modes, app_cursor) = self.modes();
        let rows = self.metrics.get().rows;
        !self.reports(modifiers)
            && boltty_state::mouse::wheel_keys(modes, app_cursor, rows, up).is_none()
            && self.lift == 0.0
    }

    /// A wheel notch's lines (positive back), glided to in the next frame.
    pub(super) fn wheel_history(&mut self, lines: i64) {
        let scroll = &mut self.history_scroll;
        scroll.lines += lines;
        scroll.touched = None;
    }

    /// A notch told to the server at once (smooth scrolling off): the view is drawn there in the next frame.
    pub(super) fn jumped_history(&mut self, delta: i32) {
        let history = self.snapshot.as_ref().map_or(0, |s| s.history);
        let scroll = &mut self.history_scroll;
        let sent = i64::try_from(scroll.sent).unwrap_or(i64::MAX) + i64::from(delta);
        scroll.sent = usize::try_from(sent.max(0)).unwrap_or(0).min(history);
        scroll.place = true;
        scroll.lines = 0;
        scroll.touched = None;
    }

    /// A touchpad's device px (positive back), moved in the next frame.
    pub(super) fn touch_history(&mut self, pixels: f32) {
        self.history_scroll.pixels += pixels;
    }

    /// Another move of the view (a key, typing): any glide ends, and the view follows the server's next rows.
    pub(super) fn history_follow_server(&mut self) {
        let scroll = &mut self.history_scroll;
        scroll.lines = 0;
        scroll.pixels = 0.0;
        scroll.touched = None;
        scroll.drifting = false;
        if let Some(target) = scroll.glide.target() {
            let line = self.metrics.get().line_height;
            let at = if line > 0.0 {
                scroll.sent as f32 * line
            } else {
                target
            };
            scroll.glide.jump(at);
        }
        scroll.seen = None;
    }

    /// How far below their places the rows are drawn, in logical px.
    pub(super) fn history_shift_logical(&self) -> Pixels {
        let scale = self.metrics.get().scale;
        if scale > 0.0 {
            px(self.history_scroll.shift / scale)
        } else {
            px(0.0)
        }
    }

    /// The grid row a pointer over row `row` takes. The planted `selection-shifted-after-glide` takes the row below
    /// once a glide has run.
    pub(super) fn history_row(&self, row: usize) -> usize {
        if self.history_scroll.glide.glided()
            && self.record.faults().is("selection-shifted-after-glide")
        {
            (row + 1).min(self.metrics.get().rows.saturating_sub(1))
        } else {
            row
        }
    }

    /// Moves the history's drawn offset for this frame: wheel notches and touchpad pixels since the last frame, the
    /// touchpad's settling, the server's own moves. Writes the `scroll` line, tells the server the whole line the
    /// drawn offset is nearest to, and keeps what is left over for the rows' drawing.
    pub(super) fn history_frame(&mut self, window: &mut Window) {
        let m = self.metrics.get();
        let line = m.line_height;
        self.history_scroll.shift = 0.0;
        let Some(snapshot) = self.snapshot.clone() else {
            return;
        };
        if m.scale <= 0.0 || line <= 0.0 {
            return;
        }
        let faults = self.record.faults();
        let now = motion::now();
        let history = snapshot.history;
        let shown = snapshot.display_offset;
        let lines_px = |lines: usize| lines as f32 * line;
        let scroll = &mut self.history_scroll;
        if scroll.glide.target().is_none() {
            scroll.sent = shown;
            scroll.glide.jump(lines_px(shown));
        }
        let alternate = snapshot.modes & MODE_ALT_SCREEN != 0;
        if alternate {
            // No history on the alternate screen: nothing waits, nothing glides.
            scroll.lines = 0;
            scroll.pixels = 0.0;
            scroll.touched = None;
            scroll.drifting = false;
            scroll.sent = shown;
            scroll.glide.to(lines_px(shown), false);
        } else if scroll.seen != Some(shown) && !scroll.busy() && !scroll.drifting {
            // The server moved the view itself (new output while scrolled back, a key): follow it at once.
            scroll.sent = shown;
            scroll.place = true;
        }
        scroll.seen = Some(shown);
        let grew = history.saturating_sub(scroll.history);
        scroll.history = history;
        // The planted `output-glides`: new lines at the bottom glide up into place.
        if faults.is("output-glides")
            && grew > 0
            && shown == 0
            && scroll.sent == 0
            && !scroll.busy()
            && !alternate
        {
            scroll.glide.jump(lines_px(grew));
            scroll.glide.to(0.0, true);
            scroll.drifting = true;
        }
        let between = if faults.is("scroll-settles-between-lines") {
            line / 2.0
        } else {
            0.0
        };
        if scroll.lines != 0 {
            let from = if scroll.glide.moving() {
                (scroll.glide.target().unwrap_or(0.0) / line).round() as i64
            } else {
                i64::try_from(scroll.sent).unwrap_or(0)
            };
            let to = (from + scroll.lines).clamp(0, i64::try_from(history).unwrap_or(i64::MAX));
            scroll.lines = 0;
            scroll.drifting = false;
            let target = lines_px(usize::try_from(to).unwrap_or(0)) + between;
            scroll.glide.to(target, !faults.is("terminal-scroll-jumps"));
        }
        if scroll.pixels != 0.0 {
            let from = scroll
                .glide
                .drawn()
                .unwrap_or_else(|| lines_px(scroll.sent));
            let to = (from + scroll.pixels).clamp(0.0, lines_px(history));
            scroll.pixels = 0.0;
            scroll.drifting = false;
            if faults.is("touchpad-glides") {
                scroll.glide.to(to, true);
            } else {
                scroll.glide.jump(to);
            }
            scroll.touched = Some(now);
        }
        if let Some(at) = scroll.touched {
            if now - at >= SETTLE_MS {
                // The touchpad rests: a short glide onto the nearest whole line.
                scroll.touched = None;
                let drawn = scroll.glide.drawn().unwrap_or(0.0);
                let whole = ((drawn / line).round().max(0.0) as usize).min(history);
                scroll.glide.to(lines_px(whole) + between, true);
            } else {
                motion::keep_moving(window);
            }
        }
        if std::mem::take(&mut scroll.place) && !scroll.busy() {
            scroll.glide.to(lines_px(scroll.sent) + between, false);
        }
        let mut fields = Map::new();
        fields.insert("line_px".into(), json!(line));
        let key = format!("terminal:{}", self.tab);
        let drawn = scroll
            .glide
            .frame(&self.record, &key, faults, window, fields);
        if scroll.drifting && !scroll.glide.moving() {
            scroll.drifting = false;
        }
        let nearest = (((drawn - between) / line).round().max(0.0) as usize).min(history);
        if nearest != scroll.sent && !scroll.drifting {
            let delta =
                i64::try_from(nearest).unwrap_or(0) - i64::try_from(scroll.sent).unwrap_or(0);
            scroll.sent = nearest;
            if let Err(error) = self
                .client
                .scroll(&self.tab, i32::try_from(delta).unwrap_or(0))
                && !self.client.is_closed()
            {
                self.notice = Some(format!("scrolling: {}", error.message));
            }
        }
        if scroll.glide.moving() || scroll.touched.is_some() || scroll.drifting {
            let limit = lines_px(m.rows);
            scroll.shift = (drawn - lines_px(shown)).round().clamp(-limit, limit);
        }
    }

    /// Each row's top below the grid's origin with the history's shift added; the tops as they are at rest.
    pub(super) fn shifted_tops(
        &self,
        tops: Option<Rc<[f32]>>,
        snapshot: Option<&TerminalSnapshot>,
    ) -> Option<Rc<[f32]>> {
        let shift = self.history_scroll.shift;
        let Some(snapshot) = snapshot.filter(|_| shift != 0.0) else {
            return tops;
        };
        let line = self.metrics.get().line_height;
        let shifted: Vec<f32> = (0..snapshot.rows)
            .map(|row| {
                tops.as_ref()
                    .and_then(|tops| tops.get(row).copied())
                    .unwrap_or(row as f32 * line)
                    + shift
            })
            .collect();
        Some(Rc::from(shifted))
    }

    /// A layer drawn over or under the rows, moved down with them by the history's shift.
    pub(super) fn shifted_layer(&self, layer: AnyElement) -> AnyElement {
        if self.history_scroll.shift == 0.0 {
            return layer;
        }
        div()
            .absolute()
            .left_0()
            .top(self.history_shift_logical())
            .size_full()
            .child(layer)
            .into_any_element()
    }
}
