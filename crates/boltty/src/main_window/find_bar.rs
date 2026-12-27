//! The pane's find bar: Ctrl+Shift+F opens it over the focused pane's top right corner, a popover holding a field
//! ("Find in this pane", the match count at its right end) and three icon buttons: previous match, next match and
//! close. Typing looks for the text in the pane's history and screen and marks every match, the current one in the
//! selection colour; Enter goes to the next match, Shift+Enter to the previous one; Esc closes the bar, takes the
//! marks away and gives the keyboard back to the pane. The search itself is `boltty_state::pane_find`.

use boltty_state::{
    field_paste::Rule,
    keys::{Action, Key, action_for},
    line_field::LineField,
    pane_find::{PaneFind, QUERY_LIMIT, extended},
};
use gpui::{
    AnyElement, Context, IntoElement, KeyDownEvent, ParentElement, Styled, Window,
    div, point, px,
};

use super::{MainWindow, chord_of};
use crate::{
    control_look::paint,
    controls::{Control, Group, Kind},
    icons::Icon,
    popover::{Opener, Placement},
    text_field::{Look, TextField},
    tokens as t,
};

/// The bar's screen name in the control record.
pub(super) const SCREEN: &str = "find-bar";
const FIELD_ID: u32 = 1;
const PREVIOUS_ID: u32 = 2;
const NEXT_ID: u32 = 3;
const CLOSE_ID: u32 = 4;
const BUTTONS: Group = Group::horizontal("find");
const PLACEHOLDER: &str = "Find in this pane";

/// The open bar: its field, and what was found for it in which pane.
pub(super) struct FindBar {
    model: PaneFind,
    field: TextField,
}

impl MainWindow {
    /// Ctrl+Shift+F opens the bar on the focused pane. True when the key was it.
    pub(super) fn find_bar_key(
        &mut self,
        chord: boltty_state::keys::Chord,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if action_for(chord) != Some(Action::FindInScrollback) {
            return false;
        }
        if self.popover.screen() == Some(SCREEN) {
            return true;
        }
        let Some(pane) = self.focused_pane(window, cx) else {
            return true;
        };
        let Some([x, y, w, _]) = self
            .panes
            .get(&pane)
            .and_then(|(entity, _)| entity.read(cx).grid_area())
        else {
            return true;
        };
        // The point the bar opens below: its left edge, the gap above its top.
        let at = point(
            px(x + w - t::FIND_BAR_INSET - t::FIND_BAR_WIDTH),
            px(y + t::FIND_BAR_INSET - t::POPOVER_OPENER_GAP),
        );
        self.popover.open(
            SCREEN,
            Opener::point(at, pane.clone()),
            Placement::Beside,
            window,
            cx,
        );
        self.find = Some(FindBar {
            model: PaneFind::new(pane),
            field: TextField::new(LineField::new(Rule::search(QUERY_LIMIT))),
        });
        cx.notify();
        true
    }

    /// Called every frame: the bar's landmarks are empty unless drawn, and a bar closed some other way (Esc, a click
    /// outside, another popover) takes its marks off the pane.
    pub(super) fn find_bar_frame(&mut self, cx: &mut Context<Self>) {
        let record = self.kit.record();
        record.landmark_absent("find-match", 0);
        record.landmark_absent("find-count", 0);
        if self.popover.screen() == Some(SCREEN) {
            return;
        }
        if let Some(find) = self.find.take()
            && let Some((pane, _)) = self.panes.get(find.model.pane())
        {
            pane.update(cx, |pane, cx| pane.show_found(Vec::new(), cx));
        }
    }

    /// A key the bar's own focus or its field gets: Enter and Shift+Enter, the rest is the field's.
    fn find_bar_typed(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.find.as_ref().map(|find| find.field.clone()) else {
            return;
        };
        if !(self.popover.holds_keyboard(window) || field.focus(cx).is_focused(window)) {
            return;
        }
        let chord = chord_of(&event.keystroke);
        if let Some(chord) = chord.filter(|chord| chord.key == Key::Enter && !chord.mods.ctrl && !chord.mods.alt) {
            cx.stop_propagation();
            self.find_bar_step(chord.mods.shift, cx);
            return;
        }
        let before = field.text();
        let Some(told) = field.key(event, cx) else {
            return;
        };
        cx.stop_propagation();
        if self.field_told(told, cx) {
            self.find_bar_search(cx);
        } else if field.text() == before
            && let Some(typed) = event.keystroke.key_char.as_deref().filter(|_| !event.keystroke.modifiers.control)
            && let Err(full) = extended(&before, typed)
        {
            // A letter that no longer fits is said, not dropped silently.
            self.notice = Some(full);
        }
    }

    /// The field's text changed: its matches are looked for.
    fn find_bar_search(&mut self, cx: &mut Context<Self>) {
        let Some(find) = self.find.as_mut() else {
            return;
        };
        let result = find.model.find(&self.client, find.field.text());
        self.find_bar_answered(result, cx);
    }

    /// The previous or next match, from the bar's buttons.
    fn find_bar_step(&mut self, backwards: bool, cx: &mut Context<Self>) {
        let Some(find) = self.find.as_mut() else {
            return;
        };
        let result = find.model.step(&self.client, backwards);
        self.find_bar_answered(result, cx);
    }

    /// After the server answered: the pane shows the matches, or the window its notice.
    fn find_bar_answered(&mut self, result: Result<(), String>, cx: &mut Context<Self>) {
        self.notice = result.err();
        if let Some(find) = &self.find
            && let Some((pane, _)) = self.panes.get(find.model.pane())
        {
            let runs = find.model.found().runs.clone();
            pane.update(cx, |pane, cx| pane.show_found(runs, cx));
        }
        cx.notify();
    }

    /// The bar, in its popover.
    pub(super) fn find_bar(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let Some(find) = self.find.as_ref() else {
            self.close_popover(window, cx);
            return None;
        };
        let own = find.field.focus(cx);
        let hair = t::hairline(window.scale_factor());
        let buttons = 3.0;
        let field_width = t::FIND_BAR_WIDTH
            - 2.0 * (hair + t::POPOVER_PADDING)
            - buttons * (t::FIND_BAR_GAP + t::ICON_BUTTON_HEIGHT_BAR);
        let field = Control::new(Kind::Field, FIELD_ID, find.model.query().to_owned())
            .focus(own)
            .width(field_width);
        let field = self.find_field(find, field, window, cx);
        let mut bar = div()
            .flex()
            .items_center()
            .gap(px(t::FIND_BAR_GAP))
            .p(px(t::POPOVER_PADDING))
            .child(self.kit.build(SCREEN, field, window, cx));
        for (id, label, icon) in [
            (PREVIOUS_ID, "Previous", Icon::ChevronUp),
            (NEXT_ID, "Next", Icon::ChevronDown),
            (CLOSE_ID, "Close", Icon::Close),
        ] {
            let this = cx.entity();
            let button = Control::new(Kind::IconButton, id, label)
                .icon(icon)
                .group(BUTTONS)
                .on_click(move |window, cx| {
                    this.update(cx, |this, cx| match id {
                        CLOSE_ID => this.close_popover(window, cx),
                        _ => this.find_bar_step(id == PREVIOUS_ID, cx),
                    });
                });
            bar = bar.child(self.kit.build(SCREEN, button, window, cx));
        }
        let keys = cx.entity();
        let closer = cx.entity();
        self.popover.element(
            &self.kit,
            &self.colors,
            bar.into_any_element(),
            move |event, window, cx| {
                keys.update(cx, |this, cx| this.find_bar_typed(event, window, cx));
            },
            move |window, cx| closer.update(cx, |this, cx| this.close_popover(window, cx)),
            window,
        )
    }

    /// The field: the text (or the placeholder) with its caret, and the count at its right end.
    fn find_field(&self, find: &FindBar, control: Control, window: &Window, cx: &Context<Self>) -> Control {
        let count = find.model.count_label();
        let colors = &self.colors;
        let look = Look {
            caret: (t::hairline(window.scale_factor()), t::CARET_HEIGHT),
            placeholder: Some((PLACEHOLDER.into(), colors.muted_foreground)),
            ..Look::new("find", SCREEN, Some(FIELD_ID), colors, self.kit.record())
        }
        .typed_with(Some(find.field.focus(cx)))
        .typed_with(self.popover.own_focus());
        let tell = Self::field_tell(cx, |this, _, cx| this.find_bar_search(cx));
        let muted = paint(colors.muted_foreground, 1.0);
        let landmark = self.kit.record().landmark_with_text("find-count", 0, count.clone());
        find.field.clone().into_control_with(control, look, tell, |field| {
            div()
                .flex()
                .items_center()
                .w_full()
                .text_size(px(t::TEXT_UI))
                .child(div().flex_1().min_w_0().child(field))
                .child(
                    div()
                        .relative()
                        .flex_none()
                        .whitespace_nowrap()
                        .text_color(muted)
                        .child(count)
                        .child(landmark),
                )
                .into_any_element()
        })
    }
}
