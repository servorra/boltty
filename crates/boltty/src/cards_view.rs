//! Card-style command blocks (`block_style` cards): each command framed, its command row the card's header band,
//! with the exit badge and the duration at the header's right end. The rows keep their even spacing and there is no
//! sticky line; the frame, badge and duration are drawing only, as the quiet blocks' are.
//!
//! Geometry (device px; the rulebook gives the badge's height and the corner, the old window the rest): the frame
//! runs from `CARD_OUTSET` left of the grid to as far right of it, a pixel inside the pane at most, from the top of the
//! command's row to `CARD_GAP` above the row after the block; the header band is the command's row, as wide as the
//! frame; the badge sits `CARD_BADGE_INSET` inside the frame's right edge, centred in the band, and the duration ends
//! `CARD_DURATION_GAP` left of it. The cells under the badge and the duration, and the gap before them, are blank.

use boltty_core::TerminalSnapshot;
use gpui::{
    AnyElement, FontWeight, IntoElement, ParentElement, SharedString, Styled, Window, div, px, svg,
};
use serde_json::json;

use crate::{
    blocks_view::{Look, Shown, blank_from, meta_runs, tabular_digits},
    control_look::paint,
    controls::interface_font,
    grid_element::Metrics,
    icons::Icon,
    tokens as t,
};

/// What a card shows at its header's right end, and how wide each part is in logical px.
pub struct CardText {
    /// "✓ 0" or "✕ N" as the control record names it; empty while the command runs. The badge draws the mark as an
    /// icon (the interface font has no ✕) beside `code`.
    pub exit: String,
    /// The exit code as the badge's text.
    pub code: String,
    pub failed: bool,
    /// The duration label; empty while the command runs.
    pub duration: String,
    pub exit_width: f32,
    pub duration_width: f32,
}

/// Each card's exit and duration text, measured in the interface font at the badge's size.
pub fn card_texts(shown: &Shown, window: &Window) -> Vec<CardText> {
    let system = window.text_system();
    let width = |text: &str| {
        if text.is_empty() {
            return 0.0;
        }
        let runs = meta_runs(text, gpui::black());
        f32::from(
            system
                .shape_line(SharedString::from(text.to_owned()), px(t::TEXT_META), &runs)
                .width,
        )
    };
    shown
        .cards
        .iter()
        .map(|card| {
            let (exit, code, failed) = match card.exit_code.filter(|_| !card.running) {
                Some(0) => ("\u{2713} 0".to_owned(), "0".to_owned(), false),
                Some(code) => (format!("\u{2715} {code}"), code.to_string(), true),
                None => (String::new(), String::new(), false),
            };
            let duration = card
                .duration_ms
                .filter(|_| !card.running)
                .map(boltty_state::blocks::duration_label)
                .unwrap_or_default();
            // The badge's content: the mark's icon, a gap, and the code.
            let exit_width = if code.is_empty() {
                0.0
            } else {
                t::CARD_BADGE_ICON + t::CARD_BADGE_ICON_GAP + width(&code)
            };
            CardText {
                exit_width,
                duration_width: width(&duration),
                exit,
                code,
                failed,
                duration,
            }
        })
        .collect()
}

/// One card's boxes in device px from the pane's top-left corner: frame, header band, exit badge and duration (the
/// last two empty while the command runs), and where the cells of its command row start to be blank.
struct CardBoxes {
    frame: [f32; 4],
    header: [f32; 4],
    badge: Option<[f32; 4]>,
    duration: Option<[f32; 4]>,
    clear_from: f32,
}

fn boxes(
    first_row: usize,
    last_row: usize,
    text: &CardText,
    m: Metrics,
    controls_over_text: bool,
) -> CardBoxes {
    let s = m.scale;
    let pad = (t::PANE_PADDING * s).floor();
    let grid_right = pad + m.cols as f32 * m.cell_width;
    let left = (pad - t::CARD_OUTSET * s).max(s);
    let right = (grid_right + t::CARD_OUTSET * s).min(m.pane_width - s);
    let top = pad + first_row as f32 * m.line_height;
    let bottom = pad + (last_row + 1) as f32 * m.line_height - t::CARD_GAP * s;
    let frame = [left, top, right - left, bottom - top];
    let header = [left, top, right - left, m.line_height];
    if text.exit.is_empty() {
        return CardBoxes {
            frame,
            header,
            badge: None,
            duration: None,
            clear_from: f32::INFINITY,
        };
    }
    let badge_width = (text.exit_width + 2.0 * t::CARD_BADGE_PADDING) * s;
    let badge_height = t::CARD_BADGE_HEIGHT * s;
    // The planted `card-controls-over-text` fault puts the badge and duration at the header's left end, over the
    // command, instead of its right end.
    let badge_left = if controls_over_text {
        left + t::CARD_BADGE_INSET * s
    } else {
        right - t::CARD_BADGE_INSET * s - badge_width
    };
    let badge = [
        badge_left,
        top + ((m.line_height - badge_height) / 2.0).round(),
        badge_width,
        badge_height,
    ];
    let duration_width = text.duration_width * s;
    let duration_left = if controls_over_text {
        badge_left + badge_width + t::CARD_DURATION_GAP * s
    } else {
        badge_left - t::CARD_DURATION_GAP * s - duration_width
    };
    let duration =
        (!text.duration.is_empty()).then_some([duration_left, top, duration_width, m.line_height]);
    let first = duration.map_or(badge_left, |duration| duration[0].min(badge_left));
    CardBoxes {
        frame,
        header,
        badge: Some(badge),
        duration,
        clear_from: if controls_over_text {
            f32::INFINITY
        } else {
            first - t::CARD_DURATION_GAP * s
        },
    }
}

/// Where a card's actions bar goes, in device px from the pane's top-left corner: the header band's vertical centre,
/// and the bar's right edge, `CARD_DURATION_GAP` left of the duration (of the badge without one, of the frame's
/// inset while the command runs). Under the planted `actions-over-text` fault the bar sits at the band's left end,
/// over the command, `bar_width` (logical px) wide.
pub fn bar_anchor(
    first_row: usize,
    last_row: usize,
    text: &CardText,
    m: Metrics,
    bar_width: f32,
    over_text: bool,
) -> (f32, f32) {
    let parts = boxes(first_row, last_row, text, m, false);
    let s = m.scale;
    let centre = parts.header[1] + parts.header[3] / 2.0;
    if over_text {
        return (
            centre,
            parts.frame[0] + t::CARD_BADGE_INSET * s + bar_width * s,
        );
    }
    let end = parts.duration.or(parts.badge).map_or(
        parts.frame[0] + parts.frame[2] - (t::CARD_BADGE_INSET - t::CARD_DURATION_GAP) * s,
        |b| b[0],
    );
    (centre, end - t::CARD_DURATION_GAP * s)
}

/// The cards: the snapshot as drawn (command rows bold, the cells under the badge and duration blank), the layer
/// under the grid (the header bands) and the one over it (frames, badges, durations), and how many `block-card`
/// landmarks it wrote (the focused pane only).
pub fn cards_layers(
    snapshot: &TerminalSnapshot,
    shown: &Shown,
    texts: &[CardText],
    m: Metrics,
    look: &Look,
    bar: Option<(&str, f32)>,
) -> (TerminalSnapshot, AnyElement, AnyElement, u32) {
    let s = m.scale;
    let logical = |device: f32| px(device / s);
    let at = |b: [f32; 4]| {
        div()
            .absolute()
            .left(logical(b[0]))
            .top(logical(b[1]))
            .w(logical(b[2]))
            .h(logical(b[3]))
    };
    let colors = look.colors;
    let faults = look.record.faults();
    let mut under = div().absolute().top_0().left_0().size_full();
    let mut over = div().absolute().top_0().left_0().size_full();
    let mut clear = vec![f32::INFINITY; shown.blocks.len()];
    let mut written = 0u32;
    if faults.cards_hidden() {
        return (
            blank_from(snapshot, shown, &clear, m),
            under.into_any_element(),
            over.into_any_element(),
            0,
        );
    }
    for (index, (card, text)) in shown.cards.iter().zip(texts).enumerate() {
        if card.first_row >= snapshot.rows {
            continue;
        }
        let last_row = card.last_row.min(snapshot.rows - 1).max(card.first_row);
        let parts = boxes(
            card.first_row,
            last_row,
            text,
            m,
            faults.card_controls_over_text(),
        );
        if let Some(slot) = clear.get_mut(index) {
            *slot = parts.clear_from;
            // The actions bar showing on this card blanks the cells under it too, and the gap before it.
            if let Some((_, left)) = bar.filter(|(block, _)| *block == card.id) {
                *slot = slot.min(left - t::CARD_DURATION_GAP * s);
            }
        }
        let card_radius = t::radius(t::CARD_RADIUS, s);
        let radius = px(t::painted(card_radius, t::CARD_RADIUS));
        // The header band under the text: rounded at the top like the frame, square where the rows go on.
        under = under.child(
            at(parts.header)
                .rounded_t(radius)
                .bg(paint(colors.muted, t::CARD_HEADER_FILL)),
        );
        let edge = if text.failed {
            paint(colors.err, t::BLOCK_DIVIDER_FAILED)
        } else {
            paint(colors.border, 1.0)
        };
        // The frame's edge is drawn by an inner element; its landmark is the borderless wrapper's, so it measures
        // the frame's outer box rather than the box inside the edge.
        let mut frame = at(parts.frame).child(
            div()
                .size_full()
                .rounded(radius)
                .border(px(t::hairline(s)))
                .border_color(edge)
                .child(look.record.surface("block-card", card_radius)),
        );
        let mut exit_box = None;
        if let Some(badge) = parts.badge {
            let badge_radius = t::radius_in(t::CARD_BADGE_RADIUS, s, t::CARD_BADGE_HEIGHT);
            let tone = if text.failed { colors.err } else { colors.ok };
            let mark = if text.failed {
                Icon::Close
            } else {
                Icon::Check
            };
            // The surface line measures the borderless wrapper: the badge's outer box, border included.
            over = over.child(
                at(badge).child(look.record.surface("block-badge", badge_radius)).child(
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(t::CARD_BADGE_ICON_GAP))
                    .rounded(px(t::painted(badge_radius, t::CARD_BADGE_RADIUS)))
                    .border(px(t::hairline(s)))
                    .border_color(paint(tone, t::CARD_BADGE_BORDER))
                    .bg(paint(tone, t::CARD_BADGE_FILL))
                    .font_family(interface_font())
                    .font_features(tabular_digits())
                    .text_size(px(t::TEXT_META))
                    .font_weight(FontWeight(f32::from(t::WEIGHT_MEDIUM)))
                    .whitespace_nowrap()
                    .text_color(paint(tone, 1.0))
                    .child(
                        svg()
                            .data(mark.svg())
                            .flex_none()
                            .size(px(t::CARD_BADGE_ICON))
                            .text_color(paint(tone, 1.0)),
                    )
                    .child(text.code.clone()),
                ),
            );
            exit_box = Some(badge);
        }
        if let Some(duration) = parts.duration {
            over = over.child(
                at(duration)
                    .flex()
                    .items_center()
                    .font_family(interface_font())
                    .font_features(tabular_digits())
                    .text_size(px(t::TEXT_META))
                    .whitespace_nowrap()
                    .text_color(paint(colors.muted_foreground, 1.0))
                    .child(text.duration.clone()),
            );
        }
        if look.landmarks && look.record.enabled() {
            let mut fields = serde_json::Map::new();
            fields.insert("command".into(), json!(card.command.trim()));
            fields.insert("exit".into(), json!(text.exit));
            fields.insert("duration".into(), json!(text.duration));
            frame = frame.child(
                look.record
                    .landmark_with_fields("block-card", written, fields),
            );
            over = over
                .child(at(parts.header).child(look.record.landmark("block-card-header", written)));
            match exit_box {
                Some(badge) => {
                    over = over
                        .child(at(badge).child(look.record.landmark("block-card-exit", written)));
                }
                None => look.record.landmark_absent("block-card-exit", written),
            }
            match parts.duration {
                Some(duration) => {
                    over = over.child(
                        at(duration).child(look.record.landmark("block-card-duration", written)),
                    );
                }
                None => look.record.landmark_absent("block-card-duration", written),
            }
            written += 1;
        }
        over = over.child(frame);
    }
    (
        blank_from(snapshot, shown, &clear, m),
        under.into_any_element(),
        over.into_any_element(),
        written,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An 800 px pane at scale 1: 80 columns of 9.6 px from 12 px in, rows 19 px high.
    fn metrics() -> Metrics {
        Metrics {
            scale: 1.0,
            cell_width: 9.6,
            line_height: 19.0,
            rows: 24,
            cols: 80,
            pane_width: 800.0,
            pane_height: 480.0,
            ..Metrics::default()
        }
    }

    fn finished() -> CardText {
        CardText {
            exit: "\u{2713} 0".into(),
            code: "0".into(),
            failed: false,
            duration: "1.2 s".into(),
            exit_width: 20.0,
            duration_width: 30.0,
        }
    }

    #[test]
    fn a_card_frames_its_rows_with_the_badge_and_duration_at_its_right_end() {
        let parts = boxes(2, 3, &finished(), metrics(), false);
        // 12 - 6 on the left; 12 + 80 x 9.6 + 6 = 786 on the right; from row 2's top (12 + 2 x 19) to 2 above row 4's.
        assert_eq!(parts.frame, [6.0, 50.0, 780.0, 36.0]);
        assert_eq!(parts.header, [6.0, 50.0, 780.0, 19.0]);
        // 20 + 2 x 6 wide, 6 inside the right edge, 18 high and centred in the 19 px band.
        assert_eq!(parts.badge, Some([748.0, 51.0, 32.0, 18.0]));
        // Ending 8 left of the badge; the cells are blank from 8 before it.
        assert_eq!(parts.duration, Some([710.0, 50.0, 30.0, 19.0]));
        assert_eq!(parts.clear_from, 702.0);
    }

    #[test]
    fn a_running_card_has_no_badge_and_blanks_nothing() {
        let running = CardText {
            exit: String::new(),
            code: String::new(),
            duration: String::new(),
            exit_width: 0.0,
            duration_width: 0.0,
            ..finished()
        };
        let parts = boxes(0, 0, &running, metrics(), false);
        assert_eq!(parts.badge, None);
        assert_eq!(parts.duration, None);
        assert_eq!(parts.clear_from, f32::INFINITY);
    }
}
