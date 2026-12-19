//! The window's motion: one clock that every animation reads, and a tween that eases a value from where it is drawn
//! to its target over one of the rulebook's motion times.
//!
//! Motion time is the monotonic clock in milliseconds since the window started. A build with the `control-faults`
//! feature can replace it with a test clock: `BOLTTY_TEST_CLOCK=<file>` names a file that holds one whole number of
//! milliseconds, which is then the motion time, so a gate can step it by hand and read the exact drawn values at each
//! step. Under the test clock the window draws a frame when the number changes while something moves, and never
//! because real time passed.
//!
//! Each frame reads the clock once ([`begin_frame`]), so everything drawn in a frame is drawn at one time. A tween in
//! progress calls [`keep_moving`], which asks for the next frame on the real clock and tells the test clock's watcher
//! that a step must be drawn. A finished tween asks for nothing, so an idle window draws no frames.

use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    sync::{
        OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use gpui::{Context, Task, Window};

use crate::control_look::ease;

/// How long a menu, popover or tooltip takes to fade out: faster than it opens.
pub const MENU_CLOSE_MS: f32 = 100.0;
/// How long a caret takes to glide to a new place.
pub const CARET_GLIDE_MS: f32 = 120.0;

/// The environment variable that names the test clock's file, read only by a build with `control-faults`.
#[cfg(feature = "control-faults")]
const CLOCK_VARIABLE: &str = "BOLTTY_TEST_CLOCK";
/// How often the test clock's file is read while nothing else draws: well inside the 100 ms a step must be noticed in.
const CLOCK_POLL: Duration = Duration::from_millis(25);

/// The test clock's last value, in ms; 0 until the file was read once.
static TEST_CLOCK: AtomicU64 = AtomicU64::new(0);
/// The motion time the current frame is drawn at, as f64 bits.
static FRAME_NOW: AtomicU64 = AtomicU64::new(0);
/// Whether something moved in the frame drawn last: a step of the test clock then draws a new frame.
/// How many times anything has asked to keep moving, so a part of the window can tell whether its own build did.
static MOVES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// A count that grows whenever something drawn asks to keep moving ([`keep_moving`]).
pub fn moves() -> u64 {
    MOVES.load(Ordering::Relaxed)
}

static MOVING: AtomicBool = AtomicBool::new(false);
/// Whether anything has moved since the window opened.
static MOVED: AtomicBool = AtomicBool::new(false);
/// Whether the window has had the focus since it opened.
static FOCUSED: AtomicBool = AtomicBool::new(false);
/// The planted `motion-clock-ignored` fault: motion runs on the real clock even with a test clock set.
static CLOCK_IGNORED: AtomicBool = AtomicBool::new(false);

/// When the window's motion time began.
fn started() -> Instant {
    static STARTED: OnceLock<Instant> = OnceLock::new();
    *STARTED.get_or_init(Instant::now)
}

/// The test clock's file, when the build honours one and the environment names it.
fn clock_path() -> Option<&'static std::path::Path> {
    static PATH: OnceLock<Option<std::path::PathBuf>> = OnceLock::new();
    PATH.get_or_init(|| {
        #[cfg(feature = "control-faults")]
        {
            std::env::var_os(CLOCK_VARIABLE).map(std::path::PathBuf::from)
        }
        #[cfg(not(feature = "control-faults"))]
        {
            None
        }
    })
    .as_deref()
}

/// Whether motion runs on the test clock.
pub fn test_clock() -> bool {
    clock_path().is_some() && !CLOCK_IGNORED.load(Ordering::Relaxed)
}

/// Plants `motion-clock-ignored`: the window's motions keep the real clock even with a test clock set.
pub fn ignore_test_clock(ignored: bool) {
    CLOCK_IGNORED.store(ignored, Ordering::Relaxed);
}

/// Reads the test clock's file. A missing or unreadable file, or one that does not hold a whole number, keeps the
/// last value. Returns whether the value changed.
fn read_clock() -> bool {
    let Some(path) = clock_path() else {
        return false;
    };
    let Some(value) = std::fs::read_to_string(path)
        .ok()
        .and_then(|text| text.trim().parse::<u64>().ok())
    else {
        return false;
    };
    TEST_CLOCK.swap(value, Ordering::Relaxed) != value
}

/// The motion time now, in ms: the test clock's value, or the real time since the window started.
fn clock_now() -> f64 {
    if test_clock() {
        TEST_CLOCK.load(Ordering::Relaxed) as f64
    } else {
        started().elapsed().as_secs_f64() * 1000.0
    }
}

/// Called once at the start of every frame the window draws: reads the clock the frame is drawn at, and forgets
/// whether the last frame moved.
pub fn begin_frame() {
    read_clock();
    FRAME_NOW.store(clock_now().to_bits(), Ordering::Relaxed);
    MOVING.store(false, Ordering::Relaxed);
}

/// The motion time the current frame is drawn at, in ms.
pub fn now() -> f64 {
    let bits = FRAME_NOW.load(Ordering::Relaxed);
    if bits == 0 {
        clock_now()
    } else {
        f64::from_bits(bits)
    }
}

/// The motion time at this moment, in ms, for an input handled between frames: a motion it starts begins at the
/// clock's current value, which the frame drawn for the input is drawn at too.
pub fn current() -> f64 {
    read_clock();
    clock_now()
}

/// The current frame's motion time as the record writes it: whole ms.
pub fn now_ms() -> u64 {
    now().round().max(0.0) as u64
}

/// Whether something moved in the frame drawn last.
pub fn moving() -> bool {
    MOVING.load(Ordering::Relaxed)
}

/// Whether anything has moved since the window opened (the planted `motion-never-stops` fault keeps drawing after).
pub fn ever_moved() -> bool {
    MOVED.load(Ordering::Relaxed)
}

/// The window has had the focus: from now on, without it nothing moves.
pub fn was_focused() {
    FOCUSED.store(true, Ordering::Relaxed);
}

/// Whether the window has had the focus since it opened.
pub fn ever_focused() -> bool {
    FOCUSED.load(Ordering::Relaxed)
}

/// Something is in motion in this frame: on the real clock the window draws the next frame; on the test clock it
/// draws one when the clock steps.
pub fn keep_moving(window: &mut Window) {
    MOVES.fetch_add(1, Ordering::Relaxed);
    MOVING.store(true, Ordering::Relaxed);
    MOVED.store(true, Ordering::Relaxed);
    if !test_clock() {
        window.request_animation_frame();
    }
}

/// Watches the test clock's file while the window is open: when its number changes while something moves, the
/// view draws a frame. None without a test clock.
pub fn watch_clock<V: 'static>(window: &mut Window, cx: &mut Context<V>) -> Option<Task<()>> {
    clock_path()?;
    read_clock();
    Some(cx.spawn_in(window, async move |this, cx| {
        loop {
            cx.background_executor().timer(CLOCK_POLL).await;
            if !test_clock() {
                continue;
            }
            if read_clock() && moving() && this.update(cx, |_, cx| cx.notify()).is_err() {
                break;
            }
        }
    }))
}

/// How a motion's value travels over its time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Curve {
    /// The rulebook's one curve, cubic-bezier(0.16, 1, 0.3, 1).
    Ease,
    /// Even speed: closing motions.
    Linear,
}

impl Curve {
    /// The share of the way travelled at `time`, the share of the duration passed (0 to 1).
    pub fn at(self, time: f32) -> f32 {
        let time = time.clamp(0.0, 1.0);
        match self {
            // The curve is found by halving, which never lands exactly on either end: pin both.
            Curve::Ease if time <= 0.0 => 0.0,
            Curve::Ease if time >= 1.0 => 1.0,
            Curve::Ease => ease(time),
            Curve::Linear => time,
        }
    }
}

/// One drawn value at a moment of its motion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    /// The value to draw.
    pub value: f32,
    /// The linear share of the motion's duration that has passed: 0 at its start, 1 at its end and at rest.
    pub progress: f32,
    /// At rest, or on the motion's last frame.
    pub done: bool,
    /// False when the last change was drawn final at once, without a motion.
    pub animated: bool,
}

/// How a change moves: its time, its curve, and whether it moves at all.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Move {
    pub duration_ms: f32,
    pub curve: Curve,
    /// False with animations off or an unfocused window: the change is drawn final at once.
    pub animate: bool,
    /// The planted `reverse-from-end` fault: a new motion starts from the last one's target, not from where the
    /// value is drawn.
    pub from_target: bool,
}

/// A value that eases to each new target from where it is drawn, the new motion taking the full duration.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tween {
    from: f32,
    to: f32,
    start_ms: f64,
    duration_ms: f32,
    curve: Curve,
    animated: bool,
}

impl Tween {
    /// A value at rest.
    pub fn rest(value: f32) -> Self {
        Tween {
            from: value,
            to: value,
            start_ms: 0.0,
            duration_ms: 0.0,
            curve: Curve::Ease,
            animated: false,
        }
    }

    /// Where the value is heading (where it rests when no motion runs).
    pub fn target(&self) -> f32 {
        self.to
    }

    /// Sends the value to `target` at motion time `now`: a motion from the value drawn now (or the old target, with
    /// the planted fault) over the full duration, or the final value at once when the change does not animate. A
    /// target it is already heading for changes nothing.
    pub fn go(&mut self, target: f32, now: f64, how: Move) {
        if target == self.to {
            return;
        }
        let from = if how.from_target {
            self.to
        } else {
            self.sample(now).value
        };
        *self = if how.animate && how.duration_ms > 0.0 {
            Tween {
                from,
                to: target,
                start_ms: now,
                duration_ms: how.duration_ms,
                curve: how.curve,
                animated: true,
            }
        } else {
            // Final at once, but it still changed now: `began` tells it from a value that never changed.
            Tween {
                start_ms: now,
                ..Tween::rest(target)
            }
        };
    }

    /// Ends any motion at once on its target (a window that lost the focus).
    pub fn finish(&mut self) {
        if self.from != self.to {
            *self = Tween::rest(self.to);
        }
    }

    /// The value drawn at motion time `now`.
    pub fn sample(&self, now: f64) -> Sample {
        if self.from == self.to || self.duration_ms <= 0.0 {
            return Sample {
                value: self.to,
                progress: 1.0,
                done: true,
                animated: self.animated,
            };
        }
        let progress =
            (((now - self.start_ms) / f64::from(self.duration_ms)) as f32).clamp(0.0, 1.0);
        let done = progress >= 1.0;
        let value = if done {
            self.to
        } else {
            self.from + (self.to - self.from) * self.curve.at(progress)
        };
        Sample {
            value,
            progress,
            done,
            animated: self.animated,
        }
    }

    /// Whether the value is still on its way at motion time `now`.
    pub fn moving(&self, now: f64) -> bool {
        !self.sample(now).done
    }

    /// The motion time its last motion began at; 0 for a value that never moved.
    pub fn started_ms(&self) -> f64 {
        self.start_ms
    }
}

thread_local! {
    /// The window's moving values that live outside any one control's own state (popovers, dialogs, folds, cards,
    /// panels, the carets), by motion name and key.
    static TWEENS: RefCell<HashMap<(&'static str, String), Tween>> = RefCell::new(HashMap::new());
    /// The faded-out elements whose last frame has been drawn: [`fade`] draws them no more.
    static FADED: RefCell<HashSet<(&'static str, String)>> = RefCell::new(HashSet::new());
}

/// Sends the value of (`name`, `key`) to `target` at the current frame's motion time and returns what to draw now.
/// A value seen for the first time rests at `start` and moves from there; `None` rests at the target at once.
pub fn drive(name: &'static str, key: &str, start: Option<f32>, target: f32, how: Move) -> Sample {
    let now = now();
    TWEENS.with(|tweens| {
        let mut tweens = tweens.borrow_mut();
        let tween = tweens
            .entry((name, key.to_owned()))
            .or_insert_with(|| Tween::rest(start.unwrap_or(target)));
        if !how.animate {
            tween.finish();
        }
        tween.go(target, now, how);
        tween.sample(now)
    })
}

/// The value of (`name`, `key`) drawn now without changing where it heads; None when it never moved.
pub fn peek(name: &'static str, key: &str) -> Option<Sample> {
    let now = now();
    TWEENS.with(|tweens| {
        tweens
            .borrow()
            .get(&(name, key.to_owned()))
            .map(|tween| tween.sample(now))
    })
}

/// Something that fades in while it is shown and out after it goes (a dialog, a card): its share from hidden (0) to
/// shown (1) to draw now, over `show` while shown and `hide` after; None once it has gone and its fade has drawn its
/// last frame, and for one never shown.
pub fn fade(name: &'static str, key: &str, shown: bool, show: Move, hide: Move) -> Option<Sample> {
    let id = (name, key.to_owned());
    if shown {
        FADED.with(|faded| faded.borrow_mut().remove(&id));
    } else if peek(name, key).is_none() || FADED.with(|faded| faded.borrow().contains(&id)) {
        return None;
    }
    let sample = if shown {
        drive(name, key, Some(0.0), 1.0, show)
    } else {
        drive(name, key, Some(0.0), 0.0, hide)
    };
    if !shown && sample.done {
        FADED.with(|faded| faded.borrow_mut().insert(id));
    }
    Some(sample)
}

/// When the last motion of (`name`, `key`) began, in motion time; None when it was never driven.
pub fn began(name: &'static str, key: &str) -> Option<f64> {
    TWEENS.with(|tweens| {
        tweens
            .borrow()
            .get(&(name, key.to_owned()))
            .map(Tween::started_ms)
    })
}

/// Where the value of (`name`, `key`) heads; None when it never moved.
pub fn target(name: &'static str, key: &str) -> Option<f32> {
    TWEENS.with(|tweens| {
        tweens
            .borrow()
            .get(&(name, key.to_owned()))
            .map(Tween::target)
    })
}

/// Forgets (`name`, `key`): the next [`drive`] starts it afresh.
pub fn forget(name: &'static str, key: &str) {
    TWEENS.with(|tweens| {
        tweens.borrow_mut().remove(&(name, key.to_owned()));
    });
}

/// A text caret's blink at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlinkNow {
    /// The caret's opacity, 0 to 1.
    pub opacity: f32,
    /// The blink has stopped (or never runs): the caret rests shown.
    pub resting: bool,
    /// The caret is fading in or out: every frame draws it.
    pub fading: bool,
    /// While it neither rests nor fades, how long (ms) until its next change.
    pub next_ms: f64,
}

impl BlinkNow {
    /// A caret that does not blink: shown, at rest.
    pub const REST: BlinkNow = BlinkNow {
        opacity: 1.0,
        resting: true,
        fading: false,
        next_ms: 0.0,
    };
}

/// The caret's blink `elapsed_ms` after it restarted (a key, the focus gained). Soft, as the approved mockup draws
/// it: shown to 45 % of the blink time, fading out by 60 % (half at 52.5 %), hidden to 90 %, fading back in by the end
/// (half at 95 %), easing in and out within each fade. Not `soft` (animations off), it cuts at half the time. After
/// the blink timeout it rests shown.
pub fn caret_blink(
    blink: &boltty_state::cursor_blink::Blink,
    elapsed_ms: f64,
    soft: bool,
) -> BlinkNow {
    let cycle = blink.half.as_secs_f64() * 2000.0;
    let timeout = blink.timeout.as_secs_f64() * 1000.0;
    if !blink.enabled || cycle <= 0.0 || elapsed_ms >= timeout {
        return BlinkNow::REST;
    }
    let at = (elapsed_ms.max(0.0) % cycle) / cycle;
    let flat = |opacity: f32, until: f64| BlinkNow {
        opacity,
        resting: false,
        fading: false,
        next_ms: ((until - at) * cycle).min(timeout - elapsed_ms),
    };
    let fade = |opacity: f32| BlinkNow {
        opacity,
        resting: false,
        fading: true,
        next_ms: 0.0,
    };
    if !soft {
        return if at < 0.5 {
            flat(1.0, 0.5)
        } else {
            flat(0.0, 1.0)
        };
    }
    if at < 0.45 {
        flat(1.0, 0.45)
    } else if at < 0.60 {
        fade(1.0 - ease_in_out(((at - 0.45) / 0.15) as f32))
    } else if at < 0.90 {
        flat(0.0, 0.90)
    } else {
        fade(ease_in_out(((at - 0.90) / 0.10) as f32))
    }
}

/// Slow at both ends and half way at the middle: the blink's fades.
fn ease_in_out(time: f32) -> f32 {
    let time = time.clamp(0.0, 1.0);
    if time < 0.5 {
        4.0 * time * time * time
    } else {
        1.0 - (-2.0 * time + 2.0).powi(3) / 2.0
    }
}

/// A dialog as drawn in a frame: its panel's and its backdrop's opacity, how far (logical px) the panel is below its
/// place, and whether it is fading out after it closed (then it takes no key and no pointer).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DialogLook {
    pub panel: f32,
    pub scrim: f32,
    pub rise: f32,
    pub closing: bool,
}

impl Default for DialogLook {
    fn default() -> Self {
        DialogLook {
            panel: 1.0,
            scrim: 1.0,
            rise: 0.0,
            closing: false,
        }
    }
}

/// A colour between two, `share` of the way from `from` to `to`, each channel blended on its own as painted.
pub fn blend(from: [u8; 4], to: [u8; 4], share: f32) -> [u8; 4] {
    let mut out = [0; 4];
    for (index, channel) in out.iter_mut().enumerate() {
        let (a, b) = (f32::from(from[index]), f32::from(to[index]));
        *channel = (a + (b - a) * share).round().clamp(0.0, 255.0) as u8;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAST: Move = Move {
        duration_ms: 160.0,
        curve: Curve::Ease,
        animate: true,
        from_target: false,
    };

    #[test]
    fn a_motion_runs_from_its_start_to_its_target_on_the_curve() {
        let mut tween = Tween::rest(0.0);
        tween.go(1.0, 1000.0, FAST);
        let first = tween.sample(1000.0);
        assert_eq!((first.value, first.progress, first.done), (0.0, 0.0, false));
        let middle = tween.sample(1080.0);
        assert!((middle.progress - 0.5).abs() < 1e-6);
        assert!((middle.value - ease(0.5)).abs() < 1e-6);
        let last = tween.sample(1160.0);
        assert_eq!((last.value, last.progress, last.done), (1.0, 1.0, true));
    }

    #[test]
    fn a_new_target_starts_from_the_drawn_value_with_the_full_time() {
        let mut tween = Tween::rest(0.0);
        tween.go(1.0, 0.0, FAST);
        let drawn = tween.sample(40.0).value;
        tween.go(0.0, 40.0, FAST);
        assert_eq!(tween.sample(40.0).value, drawn);
        assert!(tween.moving(199.0));
        assert_eq!(tween.sample(200.0).value, 0.0);
    }

    #[test]
    fn without_animation_the_change_is_final_at_once() {
        let mut tween = Tween::rest(0.0);
        tween.go(
            1.0,
            0.0,
            Move {
                animate: false,
                ..FAST
            },
        );
        let at_once = tween.sample(0.0);
        assert_eq!(
            (at_once.value, at_once.done, at_once.animated),
            (1.0, true, false)
        );
    }

    #[test]
    fn the_caret_blink_fades_on_the_mockups_keyframes() {
        let blink = boltty_state::cursor_blink::Blink {
            enabled: true,
            half: std::time::Duration::from_millis(500),
            timeout: std::time::Duration::from_secs(10),
        };
        let at = |ms: f64| caret_blink(&blink, ms, true).opacity;
        assert_eq!(at(200.0), 1.0);
        assert!((at(525.0) - 0.5).abs() < 1e-3);
        assert_eq!(at(700.0), 0.0);
        assert!((at(950.0) - 0.5).abs() < 1e-3);
        assert_eq!(at(1000.0), 1.0);
        assert!(caret_blink(&blink, 12_000.0, true).resting);
        // Without the soft fades it cuts at half the blink time, as before.
        assert_eq!(caret_blink(&blink, 525.0, false).opacity, 0.0);
    }

    #[test]
    fn colours_blend_channel_by_channel() {
        assert_eq!(
            blend([0, 100, 200, 255], [100, 100, 0, 255], 0.5),
            [50, 100, 100, 255]
        );
    }
}
