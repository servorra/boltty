//! Settings' font menu: the Terminal font row's button opens it under itself, in the window's popover over Settings.
//! It lists the installed monospace fonts and the bundled ones (`crate::fonts`), the font in use selected; the arrows
//! move the selection, and Enter or a click writes the chosen family to the settings file, which applies it at once.

use boltty_state::keys::Chord;
use boltty_state::list_selection::ListKey;
use gpui::{
    AnyElement, App, Context, InteractiveElement, IntoElement, MouseButton, ParentElement, Styled,
    Window, div, px,
};
use serde_json::json;

use super::{MainWindow, chord_of};
use crate::{
    control_look::paint,
    controls::{Control, Group, Kind},
    popover::{Opener, Placement},
    settings::{self, pages::editor::SAME_AS_TERMINAL},
    tokens as t,
};

/// The menu's screen name in the control record.
pub(super) const SCREEN: &str = "font-menu";
const ROWS: Group = Group::vertical("font-menu-rows");
/// Row ids in the record: the first family's, counting on down the menu.
const FIRST_ROW_ID: u32 = 1;
/// The editor's font setting, whose menu starts with "Same as terminal".
const EDITOR_KEY: &str = "editor_font_family";

impl MainWindow {
    /// Opens the menu under the Settings control `opener`, the font in use selected. Under the
    /// `font-menu-drops-family` planted fault the first family is left out.
    ///
    /// `key` is the setting it writes: `font_family` (the terminal's), or `editor_font_family`, whose menu starts with
    /// "Same as terminal", which takes the key out of the file.
    pub(super) fn open_font_menu(
        &mut self,
        opener: u32,
        key: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(opener) = Opener::control(&self.kit, settings::SCREEN, opener) else {
            return;
        };
        let mut families = crate::fonts::monospace_families();
        if self.kit.record().faults().font_menu_drops_family() && !families.is_empty() {
            families.remove(0);
        }
        let current = if key == EDITOR_KEY {
            families.insert(0, SAME_AS_TERMINAL.to_owned());
            self.settings
                .config()
                .and_then(|config| config.editor.font_family.clone())
                .unwrap_or_else(|| SAME_AS_TERMINAL.to_owned())
        } else {
            self.text.family.to_string()
        };
        self.font_menu_key = key;
        self.font_menu_current.clone_from(&current);
        let selected = families.iter().position(|family| *family == current);
        self.popover
            .open(SCREEN, opener, Placement::Beside, window, cx);
        self.popover.restart_list(families.len());
        if let Some(row) = selected {
            self.popover.select_row(row);
        }
        self.font_families = families;
        cx.notify();
    }

    /// The menu's rows in the popover, over a backdrop that closes it on a press outside.
    pub(super) fn font_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let selected = self.popover.selected_row();
        let current = self.font_menu_current.clone();
        let mut rows = div()
            .flex()
            .flex_col()
            .w(px(t::MENU_WIDTH))
            .p(px(t::POPOVER_PADDING))
            .text_size(px(t::TEXT_UI));
        for (index, family) in self.font_families.iter().enumerate() {
            let this = cx.entity();
            // The font in use is the checked row; the row the arrows have reached is highlighted behind it.
            let control = Control::new(Kind::MenuItem, FIRST_ROW_ID + index as u32, family.clone())
                .group(ROWS)
                .checked(*family == current)
                .on_click(move |window, cx| {
                    this.update(cx, |this, cx| this.pick_font(index, window, cx));
                });
            let row_radius = t::radius(t::RADIUS_ROW, window.scale_factor());
            let mut row = div()
                .rounded(px(t::painted(row_radius, t::RADIUS_ROW)))
                .child(self.kit.record().surface("font-menu", row_radius))
                .child(self.kit.build(SCREEN, control, window, cx));
            if selected == Some(index) {
                row = row.bg(paint(self.colors.accent, 1.0));
            }
            rows = rows.child(row);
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
                keys.update(cx, |this, cx| this.font_menu_key(chord, window, cx));
            },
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

    /// A key the menu's own focus gets: the arrows move its selection, Enter writes the selected family.
    fn font_menu_key(&mut self, chord: Chord, window: &mut Window, cx: &mut Context<Self>) {
        match self.popover.list_key(chord) {
            ListKey::Moved => {
                cx.stop_propagation();
                cx.notify();
            }
            ListKey::Pick(index) => {
                cx.stop_propagation();
                self.pick_font(index, window, cx);
            }
            ListKey::Ignored => {}
        }
    }

    /// Closes the menu, which gives the keyboard back to Settings, and writes the family.
    fn pick_font(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.close_popover(window, cx);
        if let Some(family) = self.font_families.get(index).cloned() {
            // "Same as terminal" takes the editor's key out of the file.
            let value = (family != SAME_AS_TERMINAL || self.font_menu_key != EDITOR_KEY)
                .then(|| json!(family));
            self.store_settings(&vec![(self.font_menu_key, value)], cx);
        }
    }
}
