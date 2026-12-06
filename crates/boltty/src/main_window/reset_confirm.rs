//! Reset page to defaults asks first: a popover under the button lists what changes, one line per changed row (its
//! name, its value now and its default), with Reset page and Cancel. Reset page takes every setting of the page out
//! of the settings file; the user's own data on the page stays. Cancel, Escape or a press outside change nothing.

use gpui::{
    AnyElement, App, Context, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Styled, Window, div, px,
};
use serde_json::{Map, json};

use super::MainWindow;
use crate::{
    control_look::paint,
    controls::{Control, Group, Kind},
    popover::{Opener, Placement},
    settings::{self, Changes},
    tokens as t,
};

/// The popover's screen name in the control record.
pub(super) const SCREEN: &str = "reset-confirm";
const BUTTONS: Group = Group::horizontal("reset-confirm-buttons");
const CANCEL_ID: u32 = 1;
const RESET_ID: u32 = 2;
/// The popover's width: the mockup's confirmation card.
const WIDTH: f32 = 300.0;

/// What the open confirmation lists and what Reset page writes.
pub(super) struct ResetConfirm {
    page: &'static str,
    lines: Vec<(String, String, String)>,
    changes: Changes,
}

impl MainWindow {
    /// Opens the confirmation under Reset page to defaults, for the page Settings shows.
    pub(super) fn open_reset_confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(opener) = Opener::control(&self.kit, settings::SCREEN, settings::RESET_PAGE_ID)
        else {
            return;
        };
        let (lines, changes) = self.settings.page_reset();
        self.reset_confirm = Some(ResetConfirm {
            page: self.settings.page().label(),
            lines,
            changes,
        });
        self.popover
            .open(SCREEN, opener, Placement::Beside, window, cx);
        cx.notify();
    }

    /// The confirmation's card in the popover, over a backdrop that closes it on a press outside.
    pub(super) fn reset_confirm(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let confirm = self.reset_confirm.as_ref()?;
        let record = self.kit.record().clone();
        let muted = paint(self.colors.muted_foreground, 1.0);
        let mut card = div()
            .flex()
            .flex_col()
            .gap(px(t::SPACE_8))
            .w(px(WIDTH))
            .p(px(t::SPACE_12))
            .text_size(px(t::TEXT_UI))
            .child(
                div()
                    .font_weight(FontWeight(f32::from(t::WEIGHT_MEDIUM)))
                    .child(format!("Reset {} to its defaults?", confirm.page)),
            );
        let mut list = div()
            .flex()
            .flex_col()
            .gap(px(t::SPACE_2))
            .text_color(muted);
        for (index, (row, value, default)) in confirm.lines.iter().enumerate() {
            let mut fields = Map::new();
            fields.insert("row".into(), json!(row));
            fields.insert("value".into(), json!(value));
            fields.insert("default".into(), json!(default));
            list = list.child(
                div()
                    .relative()
                    .child(format!("{row}: {value} back to {default}"))
                    .child(record.landmark_with_fields("reset-confirm-line", index as u32, fields)),
            );
        }
        let count = confirm.lines.len();
        card = card
            .child(list)
            .child(div().text_color(muted).child(if count == 1 {
                "Only this setting changes; your own data stays.".to_owned()
            } else {
                format!("Only these {count} settings change; your own data stays.")
            }));
        let cancel_this = cx.entity();
        let cancel = Control::new(Kind::Button, CANCEL_ID, "Cancel")
            .group(BUTTONS)
            .on_click(move |window, cx| {
                cancel_this.update(cx, |this, cx| this.close_popover(window, cx))
            });
        let reset_this = cx.entity();
        let reset = Control::new(Kind::Button, RESET_ID, "Reset page")
            .primary()
            .group(BUTTONS)
            .on_click(move |window, cx| {
                reset_this.update(cx, |this, cx| this.reset_page(window, cx))
            });
        card = card.child(
            div()
                .flex()
                .justify_end()
                .gap(px(t::SPACE_8))
                .child(self.kit.build(SCREEN, cancel, window, cx))
                .child(self.kit.build(SCREEN, reset, window, cx)),
        );
        let closer = cx.entity();
        let card = self.popover.element(
            &self.kit,
            &self.colors,
            card.into_any_element(),
            |_, _, _| {},
            move |window, cx| closer.update(cx, |this, cx| this.close_popover(window, cx)),
            window,
        )?;
        let backdrop = cx.entity();
        let dismiss = move |window: &mut Window, cx: &mut App| {
            backdrop.update(cx, |this, cx| this.close_popover(window, cx));
        };
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .occlude()
                .on_mouse_down(MouseButton::Left, move |_, window, cx| dismiss(window, cx))
                .child(card)
                .into_any_element(),
        )
    }

    /// Reset page: the popover closes, giving the keyboard back to Settings, and the page's settings go.
    fn reset_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_popover(window, cx);
        if let Some(confirm) = self.reset_confirm.take() {
            self.store_settings(&confirm.changes, cx);
        }
    }
}
