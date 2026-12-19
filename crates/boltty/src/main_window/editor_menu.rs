//! The editor's menu: a right-click in an editor pane's text opens it at the pointer, in the window's popover. Its
//! items are the editor's own (`EditorView::menu_items`, VS Code's menu as the model): Go to definition, Rename
//! symbol and Code actions… from the file's language server, greyed with the reason when the server does not offer
//! them; Select all occurrences and Toggle line comment; Cut, Copy and Paste; Select all. Each runs what its key does.
//!
//! Esc, or a press outside the menu, closes it and gives the keyboard back to the editor; a backdrop under the
//! popover takes that press, so it does not also move the cursor.

use boltty_state::{keys::Chord, list_selection::ListKey};
use gpui::{
    AnyElement, App, Context, Entity, InteractiveElement, IntoElement, MouseButton, ParentElement, Pixels, Point,
    Styled, Window, div, px,
};
use serde_json::json;

use super::{MainWindow, chord_of};
use crate::{
    control_look::paint,
    controls::{Control, Group, Kind},
    editor_pane::{EditorView, MenuItem},
    icons::Icon,
    popover::{Opener, Placement},
    tokens as t,
};

/// The menu's screen name in the control record.
pub(super) const SCREEN: &str = "editor-menu";
const ROWS: Group = Group::vertical("editor-menu-rows");
/// Item ids in the record: the first item's, counting on down the menu.
const FIRST_ROW_ID: u32 = 1;

/// The open menu's editor and items.
#[derive(Default)]
pub(super) struct EditorMenu {
    open: Option<(Entity<EditorView>, Vec<MenuItem>)>,
}

/// Each item's icon: every menu item with a verb gets one (the design rulebook's icon rule).
fn icon_of(chord: &str) -> Icon {
    match chord {
        "f12" => Icon::ExternalLink,
        "f2" | "ctrl+/" => Icon::Edit,
        "ctrl+." => Icon::More,
        "ctrl+shift+l" => Icon::Search,
        "ctrl+x" => Icon::Eraser,
        "ctrl+c" => Icon::Copy,
        "ctrl+v" => Icon::Paste,
        _ => Icon::SelectAll,
    }
}

impl MainWindow {
    /// Opens the menu over editor `view` at a point in the window. The editor has the keyboard, so the menu gives it
    /// back there when it closes.
    pub(super) fn open_editor_menu(
        &mut self,
        view: &Entity<EditorView>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let items = view.read(cx).menu_items();
        let opener = Opener { pane: None, ..Opener::point(at, String::new()) };
        self.popover.open(SCREEN, opener, Placement::Beside, window, cx);
        self.popover.resize_list(items.len());
        self.editor_menu.open = Some((view.clone(), items));
        cx.notify();
    }

    /// The menu's items inside the popover, over a backdrop that takes a press outside it.
    pub(super) fn editor_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Some((_, items)) = &self.editor_menu.open else {
            // The popover was opened under this name without a menu: nothing to show, so it closes.
            self.close_popover(window, cx);
            return None;
        };
        let selected = self.popover.selected_row().filter(|_| self.popover.holds_keyboard(window));
        let scale = window.scale_factor();
        let mut rows = div()
            .flex()
            .flex_col()
            .w(px(t::MENU_WIDTH))
            .p(px(t::POPOVER_PADDING))
            .text_size(px(t::TEXT_UI));
        let mut section = 0;
        for (index, item) in items.iter().enumerate() {
            if item.section != section {
                section = item.section;
                rows = rows.child(
                    div()
                        .flex_none()
                        .my(px(t::SPACE_4))
                        .h(px(t::hairline(scale)))
                        .bg(paint(self.colors.border, 1.0)),
                );
            }
            let this = cx.entity();
            let mut control = Control::new(Kind::MenuItem, FIRST_ROW_ID + index as u32, item.label)
                .icon(icon_of(item.chord))
                .group(ROWS)
                .enabled(item.enabled())
                .checked(selected == Some(index))
                .keys(item.keys)
                .record_field("reason", json!(item.reason))
                .record_field("section", json!(item.section))
                .on_click(move |window, cx| {
                    this.update(cx, |this, cx| this.pick_editor_item(index, window, cx));
                });
            if let Some(reason) = &item.reason {
                control = control.tooltip(reason.clone());
            }
            rows = rows.child(self.kit.build(SCREEN, control, window, cx));
        }
        // Why the language server's items are greyed, once under the menu, in the words each item carries.
        let mut reasons: Vec<&str> = Vec::new();
        for reason in items.iter().filter_map(|item| item.reason.as_deref()) {
            if !reasons.contains(&reason) {
                reasons.push(reason);
            }
        }
        for reason in reasons {
            rows = rows.child(
                div()
                    .flex_none()
                    .px(px(t::SPACE_8))
                    .pt(px(t::SPACE_4))
                    .text_size(px(t::TEXT_DESCRIPTION))
                    .text_color(paint(self.colors.muted_foreground, 1.0))
                    .child(reason.to_owned()),
            );
        }
        let keys = cx.entity();
        let closer = cx.entity();
        let card = self.popover.element(
            &self.kit,
            &self.colors,
            rows.into_any_element(),
            move |event, window, cx| {
                let Some(chord) = chord_of(&event.keystroke) else {
                    return;
                };
                keys.update(cx, |this, cx| this.editor_menu_key(chord, window, cx));
            },
            move |window, cx| closer.update(cx, |this, cx| this.close_editor_menu(window, cx)),
            window,
        )?;
        let backdrop = cx.entity();
        let dismiss = move |window: &mut Window, cx: &mut App| {
            backdrop.update(cx, |this, cx| this.close_editor_menu(window, cx));
        };
        let dismiss_left = dismiss.clone();
        let dismiss_middle = dismiss.clone();
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .occlude()
                .on_mouse_down(MouseButton::Left, move |_, window, cx| dismiss_left(window, cx))
                .on_mouse_down(MouseButton::Middle, move |_, window, cx| dismiss_middle(window, cx))
                .on_mouse_down(MouseButton::Right, move |_, window, cx| dismiss(window, cx))
                .child(card)
                .into_any_element(),
        )
    }

    /// Whether Esc in the open editor menu is kept from closing it (the planted `editor-menu-esc-keeps-open`).
    pub(super) fn editor_menu_keeps_escape(&self, chord: Chord) -> bool {
        self.popover.screen() == Some(SCREEN)
            && chord.key == boltty_state::keys::Key::Escape
            && self.kit.record().faults().is("editor-menu-esc-keeps-open")
    }

    /// A key the menu's own focus gets: the arrows move its selection, Enter runs the selected item.
    fn editor_menu_key(&mut self, chord: Chord, window: &mut Window, cx: &mut Context<Self>) {
        match self.popover.list_key(chord) {
            ListKey::Moved => {
                cx.stop_propagation();
                cx.notify();
            }
            ListKey::Pick(index) => {
                cx.stop_propagation();
                self.pick_editor_item(index, window, cx);
            }
            ListKey::Ignored => {}
        }
    }

    fn close_editor_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor_menu.open = None;
        if self.popover.screen() == Some(SCREEN) {
            self.close_popover(window, cx);
        }
    }

    /// Closes the menu, which gives the keyboard back to the editor, then runs the item there.
    fn pick_editor_item(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((view, items)) = self.editor_menu.open.take() else {
            return;
        };
        if self.popover.screen() == Some(SCREEN) {
            self.close_popover(window, cx);
        }
        let Some(item) = items.get(index).filter(|item| item.enabled()) else {
            return;
        };
        view.update(cx, |editor, cx| editor.run_menu_item(item, window, cx));
        cx.notify();
    }
}
