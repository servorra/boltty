//! The editor's outline (editor mockup, the "Outline" moment): the breadcrumb's symbols at the caret and the outline
//! menu, Go to symbol. Both come from the file's Tree-sitter symbols (`boltty_syntax::Symbol`); a file without a tree
//! has neither.

use gpui::{
    AnyElement, Context, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent,
    ParentElement, Styled, Window, div, px,
};
use serde_json::{Value, json};

use super::{EditorView, SCREEN, escaped, shown_path};
use crate::{
    control_look::paint,
    controls::{Control, Kind},
    grid_element::colour,
    text_field::{Look, TextField},
    tokens as t,
};

/// The breadcrumb's symbol parts: 20 per pane from here.
const CRUMB_IDS: u32 = 27_000;
/// The outline menu's filter field and rows: 2,000 per pane from here.
const OUTLINE_IDS: u32 = 30_000;
/// The filter's name, which stands in it while it is empty.
const FILTER: &str = "Filter symbols";
/// The line under the menu's rows.
const OUTLINE_FOOTER: &str = "Ctrl+Shift+. opens this from the keyboard";
/// The most rows the menu draws.
const OUTLINE_ROWS: usize = 1_999;

/// The open outline menu: what is typed and the chosen symbol (an index into the tab's symbols).
pub(super) struct OutlineMenu {
    filter: TextField,
    chosen: usize,
    pub(super) focus: FocusHandle,
}

impl EditorView {
    /// The symbols holding the caret, outermost first (the planted `crumbs-outer-only` keeps the first).
    fn crumb_symbols(&self) -> Vec<usize> {
        let tab = self.tab();
        let rope = tab.editor.document().rope();
        let caret = rope.char_to_byte(tab.editor.primary().min(rope.len_chars()));
        let mut holding: Vec<usize> = tab
            .symbols
            .iter()
            .enumerate()
            .filter(|(_, s)| s.bytes.start <= caret && caret <= s.bytes.end)
            .map(|(i, _)| i)
            .collect();
        if self.faults.is("crumbs-outer-only") {
            holding.truncate(1);
        }
        holding
    }

    /// The breadcrumb: the file's path folder by folder, then the symbols holding the caret, each a control that
    /// opens the outline menu on it.
    pub(super) fn breadcrumb(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let path = shown_path(&self.tab().path)
            .split('/')
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" \u{203a} ");
        let symbols = self.crumb_symbols();
        let crumbs: Vec<String> = symbols.iter().map(|&i| self.tab().symbols[i].crumb()).collect();
        let mut text = escaped(&path);
        let mut row = div()
            .relative()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(t::SPACE_4))
            .h(px(t::EDITOR_BREADCRUMB_HEIGHT))
            .px(px(t::SPACE_12))
            .overflow_hidden()
            .whitespace_nowrap()
            .font_family(crate::controls::interface_font())
            .text_size(px(t::EDITOR_BREADCRUMB_TEXT))
            .text_color(paint(self.colors.muted_foreground, 1.0))
            .child(text.clone());
        for (n, (&index, crumb)) in symbols.iter().zip(&crumbs).enumerate().take(20) {
            text.push_str(" \u{203a} ");
            text.push_str(&escaped(crumb));
            let symbol = &self.tab().symbols[index];
            let keyword = symbol.keyword.clone();
            let name = symbol.name.clone();
            let this = cx.entity();
            let content = div()
                .flex()
                .gap(px(t::SPACE_4))
                .font_family(self.text.family.clone())
                .text_color(colour(self.syntax.keyword))
                .child(escaped(&keyword))
                .child(div().text_color(paint(self.colors.foreground, 1.0)).child(escaped(&name)));
            let control = Control::new(Kind::EditorBarItem, CRUMB_IDS + 20 * self.slot + n as u32, crumb.clone())
                .content(content)
                .on_click(move |window, cx| {
                    this.update(cx, |this, cx| this.open_outline(Some(index), window, cx));
                });
            row = row.child(div().text_color(paint(self.colors.muted_foreground, 1.0)).child("\u{203a}"));
            row = row.child(self.kit.build(SCREEN, control, window, cx));
        }
        row.child(self.kit.record().landmark_with_text("editor-breadcrumb", self.slot, text)).into_any_element()
    }

    /// Opens the outline menu with `chosen` (else the caret's innermost symbol) chosen; with no symbols the bar
    /// says there is no outline.
    pub(super) fn open_outline(&mut self, chosen: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.tab_mut().restructure(true);
        if self.tab().symbols.is_empty() {
            self.outline_note = Some("No outline for this file".to_owned());
            cx.notify();
            return;
        }
        let chosen = chosen.or_else(|| self.crumb_symbols().last().copied()).unwrap_or(0);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.outline = Some(OutlineMenu { filter: TextField::default(), chosen, focus });
        cx.notify();
    }

    pub(super) fn close_outline(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.outline = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// The symbols the menu lists now: their indexes, filtered by name with case ignored (the planted
    /// `outline-filter-case` keeps case).
    fn outline_rows(&self) -> Vec<usize> {
        let Some(menu) = &self.outline else { return Vec::new() };
        let keep_case = self.faults.is("outline-filter-case");
        let filter = menu.filter.text();
        let wanted = if keep_case { filter } else { filter.to_lowercase() };
        self.tab()
            .symbols
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                let name = s.menu_name();
                if keep_case { name.contains(&wanted) } else { name.to_lowercase().contains(&wanted) }
            })
            .map(|(i, _)| i)
            .take(OUTLINE_ROWS)
            .collect()
    }

    /// A key while the menu has the keyboard.
    pub(super) fn outline_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let m = &keystroke.modifiers;
        let rows = self.outline_rows();
        let Some(menu) = self.outline.as_mut() else { return };
        let at = rows.iter().position(|&i| i == menu.chosen);
        // The list's ends: while the field holds text only with Ctrl.
        let ends = !m.alt && !m.shift && !m.platform && (m.control || menu.filter.is_empty());
        match (m.control || m.alt, keystroke.key.as_str()) {
            (_, "home") if ends => menu.chosen = rows.first().copied().unwrap_or(menu.chosen),
            (_, "end") if ends => menu.chosen = rows.last().copied().unwrap_or(menu.chosen),
            (false, "escape") => self.close_outline(window, cx),
            (false, "enter") => {
                let chosen = at.map(|_| menu.chosen).or_else(|| rows.first().copied());
                self.close_outline(window, cx);
                if let Some(index) = chosen {
                    self.go_to_symbol(index, cx);
                }
            }
            (false, "up") => {
                if let Some(at) = at.filter(|&at| at > 0) {
                    menu.chosen = rows[at - 1];
                }
            }
            (false, "down") => match at {
                Some(at) if at + 1 < rows.len() => menu.chosen = rows[at + 1],
                None if !rows.is_empty() => menu.chosen = rows[0],
                _ => {}
            },
            (chord, _) => match menu.filter.clone().key(event, cx) {
                Some(told) => {
                    if self.field_told(told, cx) {
                        self.chosen_to_first();
                    }
                }
                None if chord => return,
                None => {}
            },
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// After the filter changed: the chosen row is the first one left.
    fn chosen_to_first(&mut self) {
        let first = self.outline_rows().first().copied();
        if let (Some(menu), Some(first)) = (self.outline.as_mut(), first) {
            menu.chosen = first;
        }
    }

    /// Puts the caret at a symbol's name, opening the folds that hide it (the planted `menu-enter-no-unfold` leaves
    /// them shut).
    fn go_to_symbol(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(symbol) = self.tab().symbols.get(index).cloned() else { return };
        let rope = self.tab().editor.document().rope();
        let line = (symbol.name_line - 1).min(rope.len_lines().saturating_sub(1));
        let at = (rope.line_to_char(line) + symbol.name_col - 1).min(rope.len_chars());
        self.tab_mut().editor.set_selections(&[(at, at)]);
        self.no_reveal = self.faults.is("menu-enter-no-unfold");
        self.changed(cx);
    }

    /// The menu, at the top of the code under the breadcrumb.
    pub(super) fn outline_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let record = self.kit.record();
        let Some(menu) = &self.outline else {
            record.landmark_absent("outline-menu", self.slot);
            return None;
        };
        let filter = menu.filter.clone();
        let chosen = menu.chosen;
        let focus = menu.focus.clone();
        let rows = self.outline_rows();
        let colours = self.syntax;
        let base = OUTLINE_IDS + 2_000 * self.slot;
        let look = Look {
            placeholder: Some((FILTER.into(), self.colors.muted_foreground)),
            ..Look::new("ed-outline", SCREEN, Some(base), &self.colors, record)
        }
        .typed_with(Some(focus.clone()));
        let field = Control::new(Kind::Field, base, FILTER).height(t::OUTLINE_ROW_HEIGHT).focus(focus.clone());
        let field = filter.clone().into_control(field, look, Self::field_tell(cx, Self::chosen_to_first));
        let mut list = div().flex().flex_col();
        let mut record_rows: Vec<Value> = Vec::new();
        let mut chosen_at = Value::Null;
        for (n, &index) in rows.iter().enumerate() {
            let symbol = self.tab().symbols[index].clone();
            let name = symbol.menu_name();
            record_rows.push(json!([symbol.kind.to_string(), name, symbol.first, symbol.depth]));
            if index == chosen {
                chosen_at = json!(n);
            }
            let ink = match symbol.kind {
                'm' => colours.function,
                'f' => colours.constant,
                'k' => colours.keyword,
                _ => colours.type_,
            };
            let content = div()
                .flex()
                .items_center()
                .w_full()
                .gap(px(t::SPACE_8))
                .pl(px(if symbol.depth > 0 { t::OUTLINE_INDENT } else { 0.0 }))
                .child(
                    div()
                        .flex_none()
                        .w(px(t::OUTLINE_BADGE))
                        .h(px(t::OUTLINE_BADGE))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(t::painted_now(t::RADIUS_SMALL)))
                        .bg(paint(self.colors.muted, 1.0))
                        .text_color(colour(ink))
                        .font_family(self.text.family.clone())
                        .child(symbol.kind.to_string()),
                )
                .child(div().flex_1().min_w_0().overflow_hidden().child(escaped(&name)))
                .child(div().flex_none().text_color(paint(self.colors.muted_foreground, 1.0)).child(symbol.first.to_string()));
            let this = cx.entity();
            let row = Control::new(Kind::MenuItem, base + 1 + n as u32, name.clone())
                .height(t::OUTLINE_ROW_HEIGHT)
                .content(content)
                .on_click(move |window, cx| {
                    this.update(cx, |this, cx| {
                        this.close_outline(window, cx);
                        this.go_to_symbol(index, cx);
                    });
                });
            let built = self.kit.build(SCREEN, row, window, cx);
            // The chosen row: the menu's highlight behind it.
            let mut holder = div().rounded(px(t::painted_now(t::RADIUS_SMALL)));
            if index == chosen {
                holder = holder.bg(paint(self.colors.accent, 1.0));
            }
            list = list.child(holder.child(built));
        }
        let mut fields = serde_json::Map::new();
        fields.insert("rows".into(), Value::from(record_rows));
        fields.insert("chosen".into(), chosen_at);
        fields.insert("filter".into(), json!(filter.text()));
        fields.insert("footer".into(), json!(OUTLINE_FOOTER));
        let keys = cx.entity();
        Some(
            crate::popover::keeps_mouse(div().id("outline-menu"))
                .track_focus(&focus)
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    keys.update(cx, |this, cx| this.outline_key(event, window, cx));
                })
                .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, window, cx| this.close_outline(window, cx)))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .absolute()
                .top_0()
                .left(px(t::EDITOR_GUTTER_WIDTH))
                .w(px(t::OUTLINE_MENU_WIDTH))
                .p(px(t::SPACE_4))
                .flex()
                .flex_col()
                .bg(paint(self.colors.background, 1.0))
                .border_1()
                .border_color(paint(self.colors.border, 1.0))
                .rounded(px(t::painted_now(t::RADIUS_MEDIUM)))
                .font_family(crate::controls::interface_font())
                .text_size(px(t::TEXT_UI))
                .child(self.kit.build(SCREEN, field, window, cx))
                .child(list)
                .child(
                    div()
                        .mt(px(t::SPACE_4))
                        .pt(px(t::SPACE_6))
                        .px(px(t::SPACE_8))
                        .border_t_1()
                        .border_color(paint(self.colors.border, 1.0))
                        .text_size(px(t::TEXT_DESCRIPTION))
                        .text_color(paint(self.colors.muted_foreground, 1.0))
                        .child(OUTLINE_FOOTER),
                )
                .child(record.surface("outline-menu", t::radius_now(t::RADIUS_MEDIUM)))
                .child(record.landmark_with_fields("outline-menu", self.slot, fields))
                .into_any_element(),
        )
    }
}
