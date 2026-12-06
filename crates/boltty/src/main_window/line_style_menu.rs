//! The line style picker: the menu under the "Line style" button at the head of the side tabs and of the tools panel's
//! Files tab. It lists the styles its list offers, ticks the one in use, marks the default, and says how L steps
//! through them. A pick is saved to that list's own setting.

use boltty_state::config::LineStyle;
use boltty_state::{keys::Chord, list_selection::ListKey};
use gpui::{
    AnyElement, App, Context, InteractiveElement, IntoElement, MouseButton, ParentElement, Styled,
    Window, div, px, svg,
};
use serde_json::{Map, json};

use super::{MainWindow, SCREEN, chord_of};
use crate::{
    control_look::paint,
    controls::{Control, Group, Kind},
    icons::Icon,
    popover::{Opener, Placement},
    tokens as t,
};

/// The picker's screen name in the control record.
pub(super) const MENU_SCREEN: &str = "line-style";
const ROWS: Group = Group::vertical("line-style-rows");
/// Row ids in the record: the first style's, counting on down the menu.
const FIRST_ROW_ID: u32 = 1;

/// A list drawn with hierarchy lines, each with a style of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LineList {
    SideTabs,
    Files,
}

impl LineList {
    fn offered(self) -> &'static [LineStyle] {
        match self {
            LineList::SideTabs => LineStyle::SIDE_TABS,
            LineList::Files => LineStyle::FILES_TREE,
        }
    }

    fn setting(self) -> &'static str {
        match self {
            LineList::SideTabs => "side_tab_lines",
            LineList::Files => "files_tree_lines",
        }
    }

    /// The list's name in the record.
    fn name(self) -> &'static str {
        match self {
            LineList::SideTabs => "side-tabs",
            LineList::Files => "files",
        }
    }

    fn heading(self) -> &'static str {
        match self {
            LineList::SideTabs => "Side tab lines",
            LineList::Files => "Files tree lines",
        }
    }

    /// The footer's second line: when L steps through the styles.
    fn keyboard_words(self) -> &'static str {
        match self {
            LineList::SideTabs => "while the side tabs have the keyboard",
            LineList::Files => "while the tree has the keyboard",
        }
    }
}

impl MainWindow {
    /// Opens the picker for `list` beside the main window's control `opener_id`, the button that was pressed.
    pub(super) fn open_line_style(
        &mut self,
        list: LineList,
        opener_id: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(opener) = Opener::control(&self.kit, SCREEN, opener_id) else {
            return;
        };
        self.popover
            .open(MENU_SCREEN, opener, Placement::Beside, window, cx);
        self.popover.resize_list(list.offered().len());
        self.tools.line_menu = Some(list);
        cx.notify();
    }

    fn line_style_now(&self, list: LineList) -> LineStyle {
        match list {
            LineList::SideTabs => self.tools.lines.side_tabs,
            LineList::Files => self.tools.lines.files_tree,
        }
    }

    /// The picker in the popover, over a backdrop that closes it on a press outside.
    pub(super) fn line_style_menu(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let list = self.tools.line_menu?;
        let now = self.line_style_now(list);
        let mut fields = Map::new();
        fields.insert("list".to_owned(), json!(list.name()));
        self.kit.record().set_screen_fields(MENU_SCREEN, fields);
        let selected = self.popover.selected_row();
        let words = || {
            div()
                .px(px(t::SPACE_8))
                .text_size(px(t::TEXT_DESCRIPTION))
                .text_color(paint(self.colors.muted_foreground, 1.0))
        };
        let mut rows = div()
            .flex()
            .flex_col()
            .w(px(t::LINE_STYLE_MENU_WIDTH))
            .p(px(t::POPOVER_PADDING))
            .text_size(px(t::TEXT_UI))
            .child(words().py(px(t::SPACE_4)).child(list.heading()));
        for (index, style) in list.offered().iter().copied().enumerate() {
            let this = cx.entity();
            let mut tick = div().flex_none().size(px(t::ICON_SIZE_BAR));
            if style == now {
                tick = tick.child(
                    svg()
                        .data(Icon::Check.svg())
                        .size(px(t::ICON_SIZE_BAR))
                        .text_color(paint(self.colors.foreground, 1.0)),
                );
            }
            let mut control =
                Control::new(Kind::MenuItem, FIRST_ROW_ID + index as u32, style.label())
                    .group(ROWS)
                    .checked(style == now)
                    .leading(tick)
                    .on_click(move |window, cx| {
                        this.update(cx, |this, cx| this.pick_line_style(index, window, cx));
                    });
            if style == LineStyle::default() {
                control = control.detail("default");
            }
            let row_radius = t::radius(t::RADIUS_ROW, window.scale_factor());
            let mut row = div()
                .rounded(px(t::painted(row_radius, t::RADIUS_ROW)))
                .child(self.kit.record().surface("line-style-menu", row_radius))
                .child(self.kit.build(MENU_SCREEN, control, window, cx));
            if selected == Some(index) {
                row = row.bg(paint(self.colors.accent, 1.0));
            }
            rows = rows.child(row);
        }
        let footer = div()
            .flex()
            .flex_col()
            .mt(px(t::SPACE_4))
            .pt(px(t::SPACE_6))
            .pb(px(t::SPACE_2))
            .border_t(px(t::hairline(window.scale_factor())))
            .border_color(paint(self.colors.border, 1.0))
            .child(words().child("L next, Shift+L back,"))
            .child(words().child(list.keyboard_words()));
        let rows = rows.child(footer);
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
                keys.update(cx, |this, cx| this.line_style_menu_key(chord, window, cx));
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

    /// A key the picker's own focus gets: the arrows move its selection, Enter picks the selected style.
    fn line_style_menu_key(&mut self, chord: Chord, window: &mut Window, cx: &mut Context<Self>) {
        match self.popover.list_key(chord) {
            ListKey::Moved => {
                cx.stop_propagation();
                cx.notify();
            }
            ListKey::Pick(index) => {
                cx.stop_propagation();
                self.pick_line_style(index, window, cx);
            }
            ListKey::Ignored => {}
        }
    }

    /// Closes the picker and saves the style at `index` as its list's setting.
    fn pick_line_style(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.close_popover(window, cx);
        let Some(list) = self.tools.line_menu.take() else {
            return;
        };
        let Some(style) = list.offered().get(index).copied() else {
            return;
        };
        let faults = self.kit.record().faults();
        // The planted `picker-no-write` fault draws the side tabs' pick without saving it.
        if list == LineList::SideTabs && faults.picker_no_write() {
            self.tools.lines.side_tabs = style;
            cx.notify();
            return;
        }
        // The planted `files-picker-writes-side` fault saves the Files tab's pick as the side tabs' style.
        let setting = if list == LineList::Files && faults.files_picker_writes_side() {
            LineList::SideTabs.setting()
        } else {
            list.setting()
        };
        self.store_settings(&vec![(setting, Some(json!(style.name())))], cx);
    }
}
