//! Smooth scrolling: a wheel notch or a Page key glides a list, or the terminal's history, from where it is drawn to
//! the place the same input jumps to without it, over `MOTION_FAST_MS` on the rulebook's curve. A touchpad's pixels
//! stay direct: they move the view in the event's own frame.
//!
//! The setting is the config's `smooth_scrolling`, which does nothing while `animations` is off. A window without
//! the focus does not glide either, so an unfocused window draws no frames. Every scrolled view writes its drawn
//! offset and its target into the control record as a `motion` line named `scroll`.

use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{ScrollDelta, ScrollWheelEvent, Window, point, px};
use serde_json::{Map, Value, json};

use crate::{
    control_record::{ControlRecord, Faults},
    motion::{self, Curve, Move, Tween},
    tokens as t,
};

/// The config's `smooth_scrolling`.
static SMOOTH: AtomicBool = AtomicBool::new(true);
/// The config's `animations`.
static ANIMATIONS: AtomicBool = AtomicBool::new(true);

/// The environment variable a build with `control-faults` reads to turn each wheel notch into a touchpad's pixels.
#[cfg(feature = "control-faults")]
const WHEEL_PIXELS_VARIABLE: &str = "BOLTTY_TEST_WHEEL_PIXELS";

/// Takes the config's `smooth_scrolling` and `animations`, at start and whenever the settings file changes.
pub fn configure(smooth: bool, animations: bool) {
    SMOOTH.store(smooth, Ordering::Relaxed);
    ANIMATIONS.store(animations, Ordering::Relaxed);
}

/// Whether a wheel notch glides: the setting on and animations on. The planted `smooth-off-glides` ignores the
/// setting, `smooth-ignores-animations` ignores animations.
pub fn glides(faults: Faults) -> bool {
    let smooth = SMOOTH.load(Ordering::Relaxed) || faults.is("smooth-off-glides");
    let animations = ANIMATIONS.load(Ordering::Relaxed) || faults.is("smooth-ignores-animations");
    smooth && animations
}

/// Whether a list glides a wheel notch or a Page key in this window now (the planted `list-scroll-jumps` makes every
/// list jump).
pub fn list_glides(faults: Faults, window: &Window) -> bool {
    glides(faults) && window.is_window_active() && !faults.is("list-scroll-jumps")
}

/// A wheel event's delta. A build with `control-faults` run with `BOLTTY_TEST_WHEEL_PIXELS=<px>` turns each wheel
/// notch into that many logical px of a touchpad's scroll (up for a notch up), so a gate can drive the touchpad's
/// path with an X server that sends only wheel buttons.
pub fn delta(event: &ScrollWheelEvent) -> ScrollDelta {
    match (event.delta, test_pixels()) {
        (ScrollDelta::Lines(lines), Some(pixels)) if lines.y != 0.0 => {
            ScrollDelta::Pixels(point(px(0.0), px(pixels * lines.y.signum())))
        }
        (delta, _) => delta,
    }
}

/// The test's pixels per wheel notch, read once; always None in a build without `control-faults`.
fn test_pixels() -> Option<f32> {
    static PIXELS: std::sync::OnceLock<Option<f32>> = std::sync::OnceLock::new();
    *PIXELS.get_or_init(|| {
        #[cfg(feature = "control-faults")]
        {
            std::env::var(WHEEL_PIXELS_VARIABLE)
                .ok()
                .and_then(|text| text.trim().parse::<f32>().ok())
                .filter(|pixels| pixels.is_finite() && *pixels > 0.0)
        }
        #[cfg(not(feature = "control-faults"))]
        {
            None
        }
    })
}

/// A scrolled view's offset as drawn, in device px: at rest on its target, or gliding to it.
#[derive(Default)]
pub struct Glide {
    tween: Option<Tween>,
    /// A glide has run since the view was made (the planted `scroll-never-settles` keeps drawing after one).
    glided: bool,
}

impl Glide {
    /// Where the view is heading, or rests; None before its first frame.
    pub fn target(&self) -> Option<f32> {
        self.tween.as_ref().map(Tween::target)
    }

    /// The offset drawn at this frame's motion time; None before the first frame.
    pub fn drawn(&self) -> Option<f32> {
        self.tween
            .as_ref()
            .map(|tween| tween.sample(motion::now()).value)
    }

    /// Whether a glide has run since the view was made.
    pub fn glided(&self) -> bool {
        self.glided
    }

    /// Whether a glide is still on its way.
    pub fn moving(&self) -> bool {
        self.tween
            .as_ref()
            .is_some_and(|tween| tween.moving(motion::now()))
    }

    /// Sends the view to `target`: a glide from the offset drawn now when `glide`, else straight there. A target the
    /// view already heads for changes nothing.
    pub fn to(&mut self, target: f32, glide: bool) {
        let now = motion::now();
        let tween = self.tween.get_or_insert_with(|| Tween::rest(target));
        if tween.target() == target {
            return;
        }
        if glide {
            tween.go(
                target,
                now,
                Move {
                    duration_ms: t::MOTION_FAST_MS,
                    curve: Curve::Ease,
                    animate: true,
                    from_target: false,
                },
            );
            self.glided = true;
        } else {
            *tween = Tween::rest(target);
        }
    }

    /// Puts the view at `offset` at once, whatever it was heading for.
    pub fn jump(&mut self, offset: f32) {
        self.tween = Some(Tween::rest(offset));
    }

    /// The offset to draw in this frame. Asks for the next frame while the view glides and writes the view's
    /// `scroll` motion line (`key`) with its drawn offset, its target and `fields`.
    pub fn frame(
        &mut self,
        record: &ControlRecord,
        key: &str,
        faults: Faults,
        window: &mut Window,
        fields: Map<String, Value>,
    ) -> f32 {
        let now = motion::now();
        let tween = *self.tween.get_or_insert_with(|| Tween::rest(0.0));
        let sample = tween.sample(now);
        if !sample.done || (self.glided && faults.is("scroll-never-settles")) {
            motion::keep_moving(window);
        }
        let mut line = Map::new();
        line.insert("offset".into(), json!(sample.value));
        line.insert("target".into(), json!(tween.target()));
        line.extend(fields);
        record.motion("scroll", key, sample, line);
        sample.value
    }
}
