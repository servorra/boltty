//! The card that says, at first start, that AI features are on and offers to turn them off (Marc, 2026-11-29).
//!
//! AI features (Ask, the help panel, coding agents in panes) are on unless the settings file turns them off. While
//! the file holds neither `post_ai` nor `ai_features_asked` (a fresh config, or one from before the card), the window
//! starts with them on and shows this card over the dimmed window: "Keep them on" (or Enter, or Escape) writes only
//! ai_features_asked true, so the user stays on the default; "Turn off" writes post_ai true with it. Either way the
//! card never comes back. An unanswered card writes nothing: AI features stay on and the next start shows it again.
//! It never shows with --post-ai, nor while the file does not parse, since an answer would overwrite it.
//!
//! The card holds the keyboard: typed keys never reach a pane. Tab moves between "Keep them on" and "Turn off";
//! Enter with no button chosen keeps the default. Nothing is chosen on a timer.

use std::time::Duration;

use boltty_state::config::Config;
use gpui::{
    AnyElement, Context, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, ParentElement,
    Styled, Window, div, px,
};
use serde_json::{Map, Value, json};

use super::{MainWindow, SCREEN};
use crate::control_record::RoundedSurface;
use crate::{
    control_look::paint,
    control_record::Faults,
    controls::{Control, Group, Kind},
    tokens as t,
};

/// The card's two buttons, controls of the main window in this group, in this order.
const GROUP: Group = Group::horizontal("ai-first-start");
const KEEP_ON_ID: u32 = 27_200;
const TURN_OFF_ID: u32 = 27_201;
/// The card's width, logical px.
const CARD_WIDTH: f32 = 400.0;
const BODY: &str = "AI features are on: Ask, the help panel and coding agents in panes. Nothing is sent to a model \
                    until you add one.";
const KEEP_ON: &str = "Keep them on";
const TURN_OFF: &str = "Turn off";
/// How long the planted `card-auto-choice` waits before it chooses "Turn off" by itself.
const AUTO_CHOICE_AFTER: Duration = Duration::from_secs(1);
/// The colours the planted `card-raw-colours` draws with: the dark theme's, whatever the theme.
const RAW_CARD: [u8; 4] = [0x1c, 0x1c, 0x1c, 0xff];
const RAW_BORDER: [u8; 4] = [0x33, 0x33, 0x33, 0xff];
const RAW_TEXT: [u8; 4] = [0xe6, 0xe6, 0xe6, 0xff];

/// Whether AI features are off by what the settings file says: post_ai where the file sets it, else on (the
/// default: the card unanswered, kept on, or Reset to default took the answer out). The planted `no-answer-turns-off`
/// reads a file without post_ai as off.
pub(crate) fn file_ai_off(config: &Config, is_set: &dyn Fn(&str) -> bool, faults: Faults) -> bool {
    if is_set("post_ai") {
        config.post_ai
    } else {
        faults.no_answer_turns_off()
    }
}

/// Whether the window asks at start: the file holds neither key, it parses, and --post-ai was not given. The planted
/// `card-skipped` never asks.
pub(crate) fn asks(
    is_set: &dyn Fn(&str) -> bool,
    file_reads: bool,
    post_ai_flag: bool,
    faults: Faults,
) -> bool {
    !is_set("post_ai")
        && !is_set("ai_features_asked")
        && file_reads
        && !post_ai_flag
        && !faults.card_skipped()
}

/// The card while it waits for an answer: its own keyboard handle, which button Tab has given the keyboard to, and
/// whether it has taken the keyboard yet.
pub(super) struct FirstStart {
    focus: FocusHandle,
    focused: Option<usize>,
    took_keys: bool,
}

impl FirstStart {
    /// The card for a new window, and with the planted `card-auto-choice` the timer that answers it.
    pub(super) fn open(faults: Faults, window: &mut Window, cx: &mut Context<MainWindow>) -> Self {
        if faults.card_auto_choice() {
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(AUTO_CHOICE_AFTER).await;
                let _ = this.update_in(cx, |this, window, cx| {
                    this.answer_first_start(false, window, cx)
                });
            })
            .detach();
        }
        FirstStart {
            focus: cx.focus_handle(),
            focused: None,
            took_keys: false,
        }
    }
}

impl MainWindow {
    /// Answers the card: writes ai_features_asked, and post_ai true only to turn AI features off (keeping them on
    /// leaves post_ai out, so the user stays on the default), then closes it and gives the keyboard to the active
    /// pane. The planted `card-not-saved` applies the answer to the window only.
    fn answer_first_start(&mut self, keep_on: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.first_start.take().is_none() {
            return;
        }
        if self.kit.record().faults().card_not_saved() {
            self.apply_post_ai(!keep_on, cx);
        } else {
            let mut changes = vec![("ai_features_asked", Some(json!(true)))];
            if !keep_on {
                changes.insert(0, ("post_ai", Some(json!(true))));
            }
            self.store_settings(&changes, cx);
        }
        self.focus_active_pane(window, cx);
        cx.notify();
    }

    /// Gives the keyboard to the active tab's focused pane.
    /// A window that has the keyboard nowhere (a popover closed over nothing, a field gone) gives it to the shown tab's
    /// pane, so the window's shortcuts keep working wherever the last click was.
    pub(super) fn keep_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.is_window_active()
            && window.focused(cx).is_none()
            && !self.popover.is_open()
            && !self.settings.is_open()
            && self.renaming().is_none()
        {
            self.focus_active_pane(window, cx);
        }
    }

    pub(super) fn focus_active_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(focus) = self
            .workspace
            .groups
            .get(self.workspace.active)
            .and_then(|group| self.panes.get(&group.focus))
            .map(|pane| pane.0.read(cx).focus_handle().clone())
        {
            window.focus(&focus, cx);
        }
    }

    /// A key while the card shows: Tab and Shift+Tab move between its two buttons, Enter or Space presses the one
    /// with the keyboard (Enter with none is "Keep them on", the primary button), Escape closes the card keeping the
    /// default, and every other key stays with the card. True when taken. The planted `card-not-modal` lets keys
    /// through to the pane; `esc-turns-off` makes Escape turn AI features off.
    pub(super) fn first_start_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let faults = self.kit.record().faults();
        let Some(card) = &mut self.first_start else {
            return false;
        };
        if faults.card_not_modal() {
            return false;
        }
        let keystroke = &event.keystroke;
        match keystroke.key.as_str() {
            "tab" => {
                let next = match (card.focused, keystroke.modifiers.shift) {
                    (None, false) => 0,
                    (None, true) => 1,
                    (Some(place), _) => 1 - place,
                };
                card.focused = Some(next);
                self.kit.focus_in_group(SCREEN, GROUP, next, window, cx);
            }
            "escape" => {
                let keep_on = !faults.esc_turns_off();
                self.answer_first_start(keep_on, window, cx);
            }
            "enter" => {
                let keep_on = card.focused.is_none_or(|place| place == 0);
                self.answer_first_start(keep_on, window, cx);
            }
            "space" => {
                if let Some(place) = card.focused {
                    self.answer_first_start(place == 0, window, cx);
                }
            }
            _ => {}
        }
        true
    }

    /// The card over the dimmed window while it waits; its landmark is written absent once it is answered or when
    /// it never shows.
    pub(super) fn first_start_layer(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // The card slides in as it fades in, and after the answer fades out where it is, taking nothing.
        let shown = self.first_start.is_some();
        let look = self.card_motion("ai-first-start", shown, window);
        let record = self.kit.record();
        let faults = record.faults();
        let Some(look) = look else {
            record.landmark_absent("ai-first-start", 0);
            return None;
        };
        let focus = self.first_start.as_ref().map(|card| card.focus.clone());
        let raw = faults.card_raw_colours();
        let ground = if raw { RAW_CARD } else { self.colors.card };
        let border = if raw { RAW_BORDER } else { self.colors.border };
        let ink = if raw {
            RAW_TEXT
        } else {
            self.colors.foreground
        };
        let scale = window.scale_factor();
        let hair = t::hairline(scale);

        let on = cx.entity();
        let keep_on = Control::new(Kind::Button, KEEP_ON_ID, KEEP_ON)
            .primary()
            .group(GROUP)
            .on_click(move |window, cx| {
                on.update(cx, |this, cx| this.answer_first_start(true, window, cx));
            });
        let off = cx.entity();
        let turn_off = Control::new(Kind::Button, TURN_OFF_ID, TURN_OFF)
            .group(GROUP)
            .on_click(move |window, cx| {
                off.update(cx, |this, cx| this.answer_first_start(false, window, cx));
            });
        let buttons = div()
            .flex()
            .justify_end()
            .gap(px(t::SPACE_8))
            .child(self.kit.build(SCREEN, keep_on, window, cx))
            .child(self.kit.build(SCREEN, turn_off, window, cx));
        // The card takes the keyboard from whatever has it (a pane that opened after it, too), unless one of its
        // buttons has it; asked after the buttons are built, since only then does this frame know them. The planted
        // `card-not-modal` leaves the keyboard where it is.
        if !faults.card_not_modal()
            && let Some(card) = &mut self.first_start
        {
            let on_button =
                card.focused.is_some() && self.kit.group_has_focus(SCREEN, GROUP, window);
            if !on_button && (!card.took_keys || !card.focus.is_focused(window)) {
                card.focused = None;
                window.focus(&card.focus, cx);
                card.took_keys = true;
            }
        }
        // No title line: the body says it all, so it is drawn in the foreground, not muted.
        let body = div()
            .text_size(px(t::TEXT_UI))
            .text_color(paint(ink, 1.0))
            .child(BODY);
        let panel = div()
            .flex()
            .flex_col()
            .gap(px(t::SPACE_16))
            .w(px(CARD_WIDTH))
            .p(px(t::SPACE_24));
        let panel = match &focus {
            Some(focus) => panel.track_focus(focus).occlude(),
            None => panel,
        };
        let panel = panel
            .rounded_surface(self.kit.record(), "first-start", t::RADIUS_LARGE)
            .border(px(hair))
            .border_color(paint(border, 1.0))
            .bg(paint(ground, 1.0))
            .font_family(crate::controls::interface_font())
            .child(body)
            .child(buttons);
        let mut fields = Map::new();
        fields.insert("title".into(), Value::from(""));
        fields.insert("text".into(), Value::from(BODY));
        let whole = |value: f32| (value * scale).round() / scale;
        // Measured from a wrapper with no edge of its own, so the box holds the border too; once answered, the card
        // fading out is not the card any more.
        let mark = if look.leaving {
            record.landmark_absent("ai-first-start", 0);
            div().into_any_element()
        } else {
            record.landmark_with_fields("ai-first-start", 0, fields)
        };
        let panel = div()
            .relative()
            .flex_none()
            .top(px(whole(look.offset)))
            .opacity(look.opacity)
            .child(panel)
            .child(mark);
        // The same dim layer as Settings', fading with the card; a click on it answers nothing.
        let scrim = div().absolute().top_0().left_0().size_full().bg(paint(
            [0, 0, 0, 255],
            t::SETTINGS_SCRIM_OPACITY * look.opacity,
        ));
        let scrim = if look.leaving { scrim } else { scrim.occlude() };
        let viewport = window.viewport_size();
        let left = whole((f32::from(viewport.width) - CARD_WIDTH) / 2.0).max(0.0);
        let placed = div()
            .absolute()
            .top_0()
            .left(px(left))
            .h_full()
            .flex()
            .flex_col()
            .justify_center()
            .child(panel);
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .child(scrim)
                .child(placed)
                .into_any_element(),
        )
    }
}
