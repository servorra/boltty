//! How the window's dialogs and cards come and go: a dialog (Settings, the close question, About) fades in with its
//! dimmed backdrop while its panel rises 4 px, and fades out faster; a card (the AI features card, a window notice,
//! an agent's event card) slides up 8 px as it fades in and leaves by fading. Each writes its `motion` line
//! (scripts/window-chrome/RECORD.md, "Motion").

use std::{cell::RefCell, collections::HashMap};

use gpui::{AnyElement, IntoElement, ParentElement, Styled, Window, canvas, div, px};

use super::MainWindow;
use crate::{
    motion::{self, Curve, DialogLook, Move},
    tokens as t,
};

/// How far (logical px) a dialog's panel starts below its place as it opens.
const DIALOG_RISE: f32 = 4.0;
/// How far (logical px) a card starts below its place as it comes in.
const CARD_RISE: f32 = 8.0;

/// How far (degrees) an open fold's chevron is turned from a shut one's.
pub(super) const FOLD_TURN: f32 = 90.0;

thread_local! {
    /// Each fold's rows' full height (logical px) as last drawn, by its key.
    static FOLD_HEIGHTS: RefCell<HashMap<String, f32>> = RefCell::new(HashMap::new());
    /// Bumped whenever any fold's measured height changes, for cheap cache checks.
    static FOLD_HEIGHTS_REV: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// A fold as drawn in a frame: how far open it is (0 shut, 1 open), its rows' full height, and whether it moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct FoldLook {
    pub share: f32,
    pub full: f32,
    pub moving: bool,
}

impl FoldLook {
    /// Its chevron's turn from shut, in degrees.
    pub(super) fn turn(self) -> f32 {
        FOLD_TURN * self.share
    }
}

/// A fold's rows (`key`): in a column of their own, measured for the fold's full height; while the fold moves, clipped
/// to the height it has come to, the rows keeping theirs (the planted `fold-stretches` squashes them instead, as the
/// caller draws them).
pub(super) fn fold_rows(
    key: String,
    look: FoldLook,
    rows: Vec<AnyElement>,
    gap: f32,
    stretched: bool,
) -> AnyElement {
    let measured = key.clone();
    let inner = div()
        .relative()
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(gap))
        .children(rows)
        .child(
            canvas(
                move |bounds, _, _| {
                    let h = f32::from(bounds.size.height);
                    FOLD_HEIGHTS.with(|heights| {
                        let mut heights = heights.borrow_mut();
                        if heights.get(&measured).copied() != Some(h) {
                            heights.insert(measured.clone(), h);
                            FOLD_HEIGHTS_REV.with(|rev| rev.set(rev.get().wrapping_add(1)));
                        }
                    });
                },
                |_, (), _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        );
    if !look.moving || stretched {
        return inner.into_any_element();
    }
    div()
        .flex_none()
        .h(px(look.share * look.full))
        .overflow_hidden()
        .child(inner)
        .into_any_element()
}

/// A card as drawn in a frame: its opacity, how far it is below its place, and whether it is leaving.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CardLook {
    pub opacity: f32,
    pub offset: f32,
    pub leaving: bool,
}

impl MainWindow {
    /// Dialog `key` while `shown` and while it fades out after: opening over `MOTION_MEDIUM_MS` on the rulebook's
    /// curve, closing over `MOTION_FAST_MS` evenly, panel and backdrop together (the planted `dialog-scrim-apart`
    /// fades the backdrop in over the fast time). None once it has gone.
    pub(super) fn dialog_motion(
        &self,
        key: &'static str,
        shown: bool,
        window: &mut Window,
    ) -> Option<DialogLook> {
        let faults = self.kit.record().faults();
        let show = self.kit.moves(t::MOTION_MEDIUM_MS, Curve::Ease, window);
        let hide = self.kit.moves(t::MOTION_FAST_MS, Curve::Linear, window);
        let panel = motion::fade("dialog", key, shown, show, hide)?;
        let scrim = if faults.is("dialog-scrim-apart") {
            let fast = Move {
                duration_ms: t::MOTION_FAST_MS,
                ..show
            };
            motion::fade("dialog-scrim", key, shown, fast, hide).unwrap_or(panel)
        } else {
            panel
        };
        if !panel.done || !scrim.done {
            motion::keep_moving(window);
        }
        let rise = DIALOG_RISE * (1.0 - panel.value);
        let mut fields = serde_json::Map::new();
        fields.insert("panel_opacity".into(), serde_json::json!(panel.value));
        fields.insert("scrim_opacity".into(), serde_json::json!(scrim.value));
        fields.insert("rise".into(), serde_json::json!(rise));
        fields.insert("scale".into(), serde_json::json!(1.0));
        self.kit.record().motion("dialog", key, panel, fields);
        // The fade's last frame draws nothing: the line above holds the final values, and with nothing of the dialog
        // painted the record shows it closed in that same frame, with no further frame needed to say so.
        // (The planted `close-fade-keeps-last-frame` fault still draws that frame at opacity 0, recorded open.)
        if !shown && panel.done && scrim.done && !faults.is("close-fade-keeps-last-frame") {
            return None;
        }
        Some(DialogLook {
            panel: panel.value,
            scrim: scrim.value,
            rise,
            closing: !shown,
        })
    }

    /// Side panel `key` (`full` logical px wide) sliding open while `shown` and shut after, over `MOTION_MEDIUM_MS` on
    /// the rulebook's curve both ways, or at once (`hides` false: only its opening slides). Writes its `panel` line;
    /// returns the share of its width to draw, None once it has gone.
    pub(super) fn panel_motion(
        &self,
        key: &'static str,
        shown: bool,
        full: f32,
        hides: bool,
        window: &mut Window,
    ) -> Option<motion::Sample> {
        let mut how = self.kit.moves(t::MOTION_MEDIUM_MS, Curve::Ease, window);
        if !shown && !hides {
            how.animate = false;
        }
        // A panel first seen rests as it is: a window that opens with it shown draws it shown.
        let rest = if shown { 1.0 } else { 0.0 };
        let sample = motion::drive("panel", key, Some(rest), rest, how);
        if !sample.done {
            motion::keep_moving(window);
        }
        let scale = window.scale_factor();
        let mut fields = serde_json::Map::new();
        fields.insert(
            "width".into(),
            serde_json::json!(sample.value * full * scale),
        );
        fields.insert("full".into(), serde_json::json!(full * scale));
        self.kit.record().motion("panel", key, sample, fields);
        (shown || !sample.done).then_some(sample)
    }

    /// Revision of the measured fold heights, bumped only when a height changes.
    pub(super) fn fold_heights_rev() -> u64 {
        FOLD_HEIGHTS_REV.with(std::cell::Cell::get)
    }

    /// The rows' heights the folds last measured, for the side tabs' cache key: a build reads them, and they change
    /// in a paint, not with anything the window is notified of.
    pub(super) fn fold_heights_key() -> String {
        FOLD_HEIGHTS.with(|heights| {
            let sorted: std::collections::BTreeMap<_, _> = heights
                .borrow()
                .iter()
                .map(|(k, v)| (k.clone(), *v))
                .collect();
            format!("{sorted:?}")
        })
    }

    /// Fold `key` opening while `open` and shutting otherwise, over `MOTION_MEDIUM_MS` on the rulebook's curve both
    /// ways, or at once when it shuts and `shuts` is false (its rows are gone) and with the planted `fold-snaps`. Its
    /// rows' full height is the one [`fold_rows`] measured last. Writes the fold's line; a fold first seen rests as it
    /// is.
    pub(super) fn fold_motion(
        &self,
        key: &str,
        open: bool,
        shuts: bool,
        window: &mut Window,
    ) -> FoldLook {
        let mut how = self.kit.moves(t::MOTION_MEDIUM_MS, Curve::Ease, window);
        if self.kit.record().faults().is("fold-snaps") || (!open && !shuts) {
            how.animate = false;
        }
        let sample = motion::drive("fold", key, None, if open { 1.0 } else { 0.0 }, how);
        if !sample.done {
            motion::keep_moving(window);
        }
        let full = FOLD_HEIGHTS.with(|heights| heights.borrow().get(key).copied().unwrap_or(0.0));
        let scale = window.scale_factor();
        let mut fields = serde_json::Map::new();
        fields.insert(
            "height".into(),
            serde_json::json!(sample.value * full * scale),
        );
        fields.insert("full".into(), serde_json::json!(full * scale));
        fields.insert(
            "chevron".into(),
            serde_json::json!(FOLD_TURN * sample.value),
        );
        self.kit.record().motion("fold", key, sample, fields);
        FoldLook {
            share: sample.value,
            full,
            moving: !sample.done,
        }
    }

    /// Card `key` while `shown` and while it fades out after: in over `MOTION_MEDIUM_MS` on the rulebook's curve,
    /// sliding up from 8 px below (the planted `card-no-slide` only fades), out over `MOTION_FAST_MS` evenly, fading
    /// in place. None once it has gone.
    pub(super) fn card_motion(
        &self,
        key: &str,
        shown: bool,
        window: &mut Window,
    ) -> Option<CardLook> {
        let show = self.kit.moves(t::MOTION_MEDIUM_MS, Curve::Ease, window);
        let hide = self.kit.moves(t::MOTION_FAST_MS, Curve::Linear, window);
        let sample = motion::fade("card", key, shown, show, hide)?;
        if !sample.done {
            motion::keep_moving(window);
        }
        let slides = shown && !self.kit.record().faults().is("card-no-slide");
        let offset = if slides {
            CARD_RISE * (1.0 - sample.value)
        } else {
            0.0
        };
        let mut fields = serde_json::Map::new();
        fields.insert("opacity".into(), serde_json::json!(sample.value));
        fields.insert("offset".into(), serde_json::json!(offset));
        fields.insert("scale".into(), serde_json::json!(1.0));
        self.kit.record().motion("card", key, sample, fields);
        // As for a dialog: a card that has faded out is not drawn in its fade's last frame.
        if !shown && sample.done && !self.kit.record().faults().is("close-fade-keeps-last-frame") {
            return None;
        }
        Some(CardLook {
            opacity: sample.value,
            offset,
            leaving: !shown,
        })
    }
}
