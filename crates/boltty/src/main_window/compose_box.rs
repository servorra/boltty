//! The compose box under a pane (pane/compose.rs holds its draft and rules): drawn in the command input's place at
//! the bottom of the pane, so the terminal gets shorter while it is open, as in the approved compose mockup
//! (mockups/compose-box.html). Its header names where the text goes, the text is in the terminal font with spelling
//! marks, the spelling bar counts them or says why spelling is off, and the footer holds the note, the keys and the
//! send button. Also the routes that open it: Ctrl+Shift+Enter, the palette, the right-click menu and the agent
//! strip's Compose button, and the draft chip of a closed box.
//!
//! Landmarks: `compose-box` (one per pane, by reading order) with to, text, bytes, note, hint, spell, keyboard and
//! shown_rows; `compose-mark` (one per marked word in view) with word.

use std::{cell::Cell, rc::Rc};

use gpui::{
    AnyElement, Context, CursorStyle, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Styled, Window, canvas, div, px,
};
use serde_json::{Value, json};

use super::{MainWindow, SCREEN};
use crate::control_record::{ControlRecord, RoundedSurface};
use crate::{
    control_look::paint,
    controls::{Control, Group, Kind, interface_font},
    pane::{ComposeShown, FindShown, TerminalPane},
    settings::Page,
    text_field::{Look, Tell},
    tokens as t,
};

/// Control ids of the boxes' buttons: [`IDS_PER_PANE`] per pane, by reading order.
const COMPOSE_IDS: u32 = 9700;
const IDS_PER_PANE: u32 = 32;
/// The box's buttons, the suggestion list's rows, and a closed box's chip.
const GROUP: Group = Group::horizontal("compose");
const SUGGESTION_GROUP: Group = Group::vertical("compose-suggestions");
const CHIP_GROUP: Group = Group::horizontal("compose-chip");
/// Control id of the strip's Compose button and the chip, per pane.
const STRIP_ID: u32 = 9690;
const CHIP_ID: u32 = 9695;
/// The find field's width in the box's header.
const FIND_WIDTH: f32 = 220.0;
/// How strongly find's other matches are drawn, against the current one's selection colour.
const FAINT_MATCH: f32 = 0.45;

/// The landmark text holds at most this many characters of the draft.
const LANDMARK_TEXT: usize = 4096;

/// The landmark of the find field in the box that has the keyboard, with what the record says of a field.
const FIND_LANDMARK: &str = "compose-find-input";

/// The start of a frame: no box's find field is recorded yet.
pub(super) fn find_unrecorded(record: &ControlRecord) {
    record.landmark_absent(FIND_LANDMARK, 0);
}

impl MainWindow {
    /// Ctrl+Shift+Enter (Action::OpenCompose): opens, focuses or closes the box over the pane with the keyboard. An
    /// editor pane has none, by any route. The planted fault `compose-key-to-pane` also sends the chord's Enter on.
    pub(super) fn compose_chord(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editor_has_focus(window, cx) {
            return;
        }
        let Some(pane) = self.focused_pane(window, cx) else {
            return;
        };
        self.open_compose(&pane, true, window, cx);
        if self.kit.record().faults().compose_key_to_pane() {
            let _ = self.client.input(&pane, b"\r");
        }
    }

    /// Opens the box over pane `id` (or gives it the keyboard; with `close_if_keys`, closes a box that has it). A
    /// pane too low for a box gets a notice instead.
    pub(super) fn open_compose(
        &mut self,
        id: &str,
        close_if_keys: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.panes.get(id).map(|pane| pane.0.clone()) else {
            return;
        };
        match pane.update(cx, |pane, cx| {
            pane.compose_toggle(close_if_keys, window, cx)
        }) {
            Ok(()) => {}
            Err(why) => self.notice = Some(why),
        }
        cx.notify();
    }

    /// The strip's Compose button over pane `id`: "Compose", or "Compose · draft" while a closed box keeps one.
    pub(super) fn compose_strip_button(
        &self,
        id: &str,
        index: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let pane = self.panes.get(id)?.0.clone();
        let label = if pane.read(cx).compose_chip().is_some() {
            "Compose · draft"
        } else {
            "Compose"
        };
        let me = cx.entity().downgrade();
        let pane_id = id.to_owned();
        let mut button = Control::new(Kind::Button, STRIP_ID + index * 1000, label);
        // As high as the Blocks / Terminal switcher beside it; the planted `compose-taller-than-switcher` keeps the
        // outlined button's own height.
        let faults = self.kit.record().faults();
        if !faults.is("compose-taller-than-switcher") {
            button = button.height(t::TAB_HEIGHT);
        }
        let button = button
            .group(crate::pane::agent::STRIP_GROUP)
            .on_click(move |window, cx| {
                let pane_id = pane_id.clone();
                let _ = me.update(cx, |this, cx| {
                    this.open_compose(&pane_id, false, window, cx)
                });
            });
        Some(self.kit.build(SCREEN, button, window, cx))
    }

    /// A closed box's chip on the input of pane `id` ("Draft · 2 lines"), which opens the box; none while open, empty
    /// or where the agent strip shows the draft.
    pub(super) fn compose_chip(
        &self,
        id: &str,
        index: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.status.agent.panes.contains_key(id) && !self.post_ai {
            return None;
        }
        let label = self.panes.get(id)?.0.read(cx).compose_chip()?;
        let me = cx.entity().downgrade();
        let pane_id = id.to_owned();
        let chip = Control::new(Kind::Button, CHIP_ID + index * 1000, label)
            .group(CHIP_GROUP)
            .on_click(move |window, cx| {
                let pane_id = pane_id.clone();
                let _ = me.update(cx, |this, cx| {
                    this.open_compose(&pane_id, false, window, cx)
                });
            });
        Some(self.kit.build(SCREEN, chip, window, cx))
    }

    /// A press anywhere in the window: every open box loses its keyboard ring (the box's own press gives it back).
    pub(super) fn compose_press_anywhere(&mut self, cx: &mut Context<Self>) {
        for (pane, _) in self.panes.values() {
            if pane.read(cx).compose_open() {
                pane.update(cx, |pane, _| pane.compose_click_outside());
            }
        }
    }

    /// Whether pane `id` has its box open (it is drawn in place of the input).
    pub(super) fn compose_is_open(&self, id: &str, cx: &gpui::App) -> bool {
        self.panes
            .get(id)
            .is_some_and(|pane| pane.0.read(cx).compose_open())
    }

    /// A canvas that writes pane `id`'s height each frame, which sizes its box.
    pub(super) fn compose_measure(&self, id: &str, cx: &gpui::App) -> Option<AnyElement> {
        let cell = self.panes.get(id)?.0.read(cx).compose_pane_height();
        Some(
            canvas(
                move |bounds, _, _| cell.set(f32::from(bounds.size.height)),
                |_, (), _, _| {},
            )
            .absolute()
            .size_full()
            .into_any_element(),
        )
    }

    /// The box under pane `id` (reading-order `index`) while it is open; its landmark is written absent otherwise.
    /// The planted fault `compose-covers-terminal` lays it over the terminal, which then keeps its rows.
    pub(super) fn compose_box(
        &self,
        id: &str,
        index: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let record = self.kit.record();
        // The planted fault `corner-literal` keeps the box at Default's radius whatever the step.
        let box_radius = if record.faults().is("corner-literal") {
            t::RADIUS_LARGE
        } else {
            t::radius(t::RADIUS_LARGE, window.scale_factor())
        };
        let pane = self.panes.get(id)?.0.clone();
        let Some(shown) = pane.update(cx, |pane, _| pane.compose_shown(window)) else {
            record.landmark_absent("compose-box", index);
            return None;
        };
        let (cell_width, line) = pane
            .read(cx)
            .cell_size()
            .unwrap_or((8.0, self.line_height()));
        let ids = COMPOSE_IDS + index * IDS_PER_PANE;
        let muted = paint(self.colors.muted_foreground, 1.0);
        let hair = t::hairline(window.scale_factor());

        // The header: where the text goes, and Close.
        let close_pane = pane.clone();
        let close = Control::new(Kind::Button, ids, "Close")
            .group(GROUP)
            .on_click(move |window, cx| {
                close_pane.update(cx, |pane, cx| pane.compose_close_clicked(window, cx));
            });
        let head = div()
            .flex_none()
            .h(px(crate::pane::compose::HEAD))
            .flex()
            .items_center()
            .gap(px(t::SPACE_8))
            .pl(px(t::COMPOSE_BAR_PAD_LEFT))
            .pr(px(t::COMPOSE_HEAD_PAD_RIGHT))
            .font_family(interface_font())
            .text_size(px(t::TEXT_UI))
            .whitespace_nowrap()
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Compose"),
            )
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .text_color(muted)
                    .child(super::side_tabs::escape(&shown.to)),
            )
            .child(div().flex_1())
            .children(
                shown
                    .find
                    .as_ref()
                    .map(|find| self.compose_find_field(find, &pane, shown.keyboard, window, cx)),
            )
            .child(self.kit.build(SCREEN, close, window, cx));

        // The text: rows in the terminal font, the selection under them, marks and the caret over them.
        let text_bounds = pane.read(cx).compose_text_bounds();
        let body = self.compose_text(&shown, &pane, cell_width, line, Rc::clone(&text_bounds), cx);

        // The spelling bar.
        let spell_bar = shown.spell.clone().map(|text| {
            let mut bar = div()
                .flex_none()
                .h(px(crate::pane::compose::SPELL_BAR))
                .flex()
                .items_center()
                .gap(px(t::SPACE_8))
                .pl(px(t::COMPOSE_BAR_PAD_LEFT))
                .pr(px(t::COMPOSE_BAR_PAD_RIGHT))
                .border_t(px(hair))
                .border_color(paint(self.colors.border, 1.0))
                .font_family(interface_font())
                .text_size(px(t::TEXT_STATUS))
                .text_color(if shown.spell_off {
                    muted
                } else {
                    paint(self.colors.err, 1.0)
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(text),
                );
            if shown.spell_off {
                let me = cx.entity().downgrade();
                let settings = Control::new(Kind::Button, ids + 1, "Settings")
                    .group(GROUP)
                    .on_click(move |window, cx| {
                        let _ = me.update(cx, |this, cx| {
                            this.open_settings(window, cx);
                            this.settings.show_page(Page::Editor, window, cx);
                        });
                    });
                bar = bar.child(self.kit.build(SCREEN, settings, window, cx));
            } else {
                let (suggest_pane, add_pane) = (pane.clone(), pane.clone());
                let suggest = Control::new(Kind::Button, ids + 2, "Suggest")
                    .group(GROUP)
                    .on_click(move |window, cx| {
                        suggest_pane
                            .update(cx, |pane, cx| pane.compose_suggest_clicked(window, cx));
                    });
                let add = Control::new(Kind::Button, ids + 3, "Add word")
                    .group(GROUP)
                    .on_click(move |window, cx| {
                        add_pane.update(cx, |pane, cx| pane.compose_add_clicked(window, cx));
                    });
                bar = bar
                    .child(self.kit.build(SCREEN, suggest, window, cx))
                    .child(self.kit.build(SCREEN, add, window, cx));
            }
            bar
        });

        // The footer: the note, the keys and the send button, which reads what it does.
        let send_pane = pane.clone();
        let send = Control::new(Kind::Button, ids + 4, shown.button)
            .group(GROUP)
            .primary()
            .enabled(shown.enabled)
            .on_click(move |window, cx| {
                send_pane.update(cx, |pane, cx| pane.compose_send_clicked(window, cx));
            });
        let foot = div()
            .flex_none()
            .h(px(crate::pane::compose::FOOT))
            .flex()
            .items_center()
            .gap(px(t::SPACE_8))
            .pl(px(t::COMPOSE_BAR_PAD_LEFT))
            .pr(px(t::COMPOSE_BAR_PAD_RIGHT))
            .border_t(px(hair))
            .border_color(paint(self.colors.border, 1.0))
            .font_family(interface_font())
            .text_size(px(t::TEXT_STATUS))
            .text_color(muted)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_color(if shown.held {
                        paint(self.colors.agent, 1.0)
                    } else {
                        muted
                    })
                    .child(shown.note.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .whitespace_nowrap()
                    .child(format!("{} · Ctrl+Enter", shown.hint)),
            )
            .child(self.kit.build(SCREEN, send, window, cx));

        let mut fields = serde_json::Map::new();
        fields.insert("to".into(), json!(shown.to));
        fields.insert(
            "text".into(),
            json!(shown.text.chars().take(LANDMARK_TEXT).collect::<String>()),
        );
        fields.insert("bytes".into(), json!(shown.text.len()));
        fields.insert("note".into(), json!(shown.note));
        fields.insert("hint".into(), json!(shown.hint));
        fields.insert("spell".into(), json!(shown.spell));
        fields.insert("keyboard".into(), json!(shown.keyboard));
        fields.insert("shown_rows".into(), json!(shown.shown_rows));
        fields.insert("cursors".into(), json!(shown.cursors));
        fields.insert("selected".into(), json!(shown.selected));
        fields.insert(
            "caret".into(),
            json!([shown.first_caret.0, shown.first_caret.1]),
        );
        fields.insert(
            "find".into(),
            shown.find.as_ref().map_or(Value::Null, |find| {
                json!({"query": find.query.seen.text, "matches": find.matches, "current": find.current})
            }),
        );
        let scale = window.scale_factor();
        fields.insert(
            "cell".into(),
            json!([(cell_width * scale).round(), (line * scale).round()]),
        );
        fields.insert("top".into(), json!(shown.top));
        fields.insert("wrapped_rows".into(), json!(shown.wrapped_rows));
        // The text area in device pixels as the last frame laid it out: its top left corner is where column 0 of the
        // first shown row starts.
        let text_box = text_bounds.get().map_or(Value::Null, |[x, y, w, h]| {
            json!([
                (x * scale).round(),
                (y * scale).round(),
                (w * scale).round(),
                (h * scale).round()
            ])
        });
        fields.insert("text_box".into(), text_box);

        // Dragging the top edge sets the text rows.
        let grip_pane = pane.clone();
        let rows_now = shown.shown_rows;
        let start: Rc<Cell<Option<(f32, usize)>>> = Rc::default();
        let start_move = Rc::clone(&start);
        let grip = div()
            .absolute()
            .top(px(-t::COMPOSE_GRIP_HEIGHT / 2.0))
            .left_0()
            .right_0()
            .h(px(t::COMPOSE_GRIP_HEIGHT))
            .cursor(CursorStyle::ResizeUpDown)
            .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                start.set(Some((f32::from(event.position.y), rows_now)));
                cx.stop_propagation();
            })
            .on_mouse_move(move |event, _, cx| {
                let Some((y, rows)) = start_move.get() else {
                    return;
                };
                if event.pressed_button != Some(MouseButton::Left) {
                    start_move.set(None);
                    return;
                }
                let delta = ((y - f32::from(event.position.y)) / line).round() as i64;
                let wanted = (rows as i64 + delta).max(1) as usize;
                grip_pane.update(cx, |pane, cx| pane.compose_drag_rows(wanted, cx));
            });

        let ring = if shown.keyboard {
            self.colors.ring
        } else {
            self.colors.input
        };
        let press_pane = pane.clone();
        let mut boxed = div()
            .relative()
            .flex_none()
            .flex()
            .flex_col()
            .mx(px(crate::pane::compose::MARGIN))
            .mb(px(crate::pane::compose::MARGIN))
            .border_1()
            .border_color(paint(ring, 1.0))
            .rounded(px(t::painted(box_radius, t::RADIUS_LARGE)))
            .child(self.kit.record().surface("compose-box", box_radius))
            .bg(paint(self.colors.background, 1.0))
            .text_color(paint(self.colors.foreground, 1.0))
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                press_pane.update(cx, |pane, cx| pane.compose_press(window, cx));
            })
            .child(head)
            .child(body)
            .children(spell_bar)
            .child(foot)
            .child(grip)
            .child(record.landmark_with_fields("compose-box", index, fields));
        if let Some((labels, selected)) = shown.suggestions.clone() {
            boxed = boxed.child(self.compose_suggestions(
                &shown, labels, selected, &pane, cell_width, line, window, cx,
            ));
        }
        if self.kit.record().faults().compose_covers_terminal() {
            return Some(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .child(boxed)
                    .into_any_element(),
            );
        }
        Some(boxed.into_any_element())
    }

    /// The find field in the box's header (Ctrl+F): what it looks for, its caret while the box has the keyboard, and
    /// which match is current, as the pane's find bar says it.
    fn compose_find_field(
        &self,
        find: &FindShown,
        pane: &gpui::Entity<TerminalPane>,
        keyboard: bool,
        window: &Window,
        cx: &gpui::App,
    ) -> AnyElement {
        let colors = &self.colors;
        let count = match (find.query.seen.text.is_empty(), find.matches) {
            (true, _) => String::new(),
            (false, 0) => "No matches".to_owned(),
            (false, matches) => format!("{} of {matches}", find.current),
        };
        // Typed in while the pane has the keyboard for its box; one box at a time has it, and is recorded.
        let record = self.kit.record();
        let focus = keyboard.then(|| pane.read(cx).focus_handle().clone());
        let look = Look {
            landmark: keyboard.then_some(FIND_LANDMARK),
            caret: (t::hairline(window.scale_factor()), t::CARET_HEIGHT),
            gap: t::SPACE_4,
            placeholder: Some(("Find in the draft".into(), colors.muted_foreground)),
            ..Look::new("compose-find", SCREEN, None, colors, record)
        }
        .typed_with(focus);
        let told_pane = pane.downgrade();
        let tell: Tell = Rc::new(move |told, window, cx| {
            let _ = told_pane.update(cx, |pane, cx| {
                // A press with any button in the field is one in its box, which has the keyboard then.
                pane.compose_press(window, cx);
                pane.compose_find_told(told, cx);
            });
        });
        let line = find.query.field.clone().into_line(look, tell);
        div()
            .flex_none()
            .w(px(FIND_WIDTH))
            .h(px(t::COMPOSE_FIND_HEIGHT))
            .flex()
            .items_center()
            .gap(px(t::SPACE_4))
            .px(px(t::SPACE_8))
            .border_1()
            .border_color(paint(
                if keyboard { colors.ring } else { colors.input },
                1.0,
            ))
            .rounded_surface(record, "compose-find", t::RADIUS_SMALL)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .child(line)
                    .children(keyboard.then(|| record.landmark(FIND_LANDMARK, 0))),
            )
            .child(
                div()
                    .flex_none()
                    .whitespace_nowrap()
                    .text_color(paint(colors.muted_foreground, 1.0))
                    .child(count),
            )
            .into_any_element()
    }

    /// The box's text area: rows, selection, marks with their landmarks, and the caret; a click places the caret, a
    /// right click on a mark opens its suggestions, the wheel scrolls.
    fn compose_text(
        &self,
        shown: &ComposeShown,
        pane: &gpui::Entity<TerminalPane>,
        cell_width: f32,
        line: f32,
        bounds_out: Rc<Cell<Option<[f32; 4]>>>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let record = self.kit.record();
        let origin: Rc<Cell<Option<gpui::Point<gpui::Pixels>>>> = Rc::default();
        let keep = Rc::clone(&origin);
        let (press_pane, wheel_pane) = (pane.clone(), pane.clone());
        let press_origin = Rc::clone(&origin);
        let mut area = div()
            .relative()
            .flex_none()
            .h(px(line * shown.shown_rows as f32))
            .overflow_hidden()
            .font_family(self.text.family.clone())
            .text_size(px(self.text.size))
            .line_height(px(line))
            .whitespace_nowrap()
            .cursor(CursorStyle::IBeam)
            .child(
                canvas(
                    move |bounds, _, _| {
                        keep.set(Some(bounds.origin));
                        bounds_out.set(Some([
                            f32::from(bounds.origin.x),
                            f32::from(bounds.origin.y),
                            f32::from(bounds.size.width),
                            f32::from(bounds.size.height),
                        ]));
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                let Some(origin) = press_origin.get() else {
                    return;
                };
                let at = event.position - origin;
                let row = (f32::from(at.y) / line).max(0.0) as usize;
                let col = (f32::from(at.x) / cell_width).round().max(0.0) as usize;
                let (extend, add) = (event.modifiers.shift, event.modifiers.alt);
                press_pane.update(cx, |pane, cx| {
                    pane.compose_click(row, col, extend, add, window, cx)
                });
                cx.stop_propagation();
            })
            .on_scroll_wheel(move |event, window, cx| {
                let delta = event.delta.pixel_delta(px(line));
                let lines = -(f32::from(delta.y) / line).round() as i32;
                if lines != 0 {
                    wheel_pane.update(cx, |pane, cx| pane.compose_scroll(lines, cx));
                }
                let _ = window;
                cx.stop_propagation();
            });
        let selection = crate::grid_element::colour(self.palette.selection);
        for &(row, first, last) in &shown.selection {
            area = area.child(
                div()
                    .absolute()
                    .top(px(row as f32 * line))
                    .left(px(first as f32 * cell_width))
                    .w(px((last - first) as f32 * cell_width))
                    .h(px(line))
                    .bg(selection),
            );
        }
        // Find's matches, the current one in the selection colour and the others fainter.
        for &(row, first, last, current) in &shown.found {
            let colour = crate::grid_element::colour_alpha(
                self.palette.selection,
                if current { 1.0 } else { FAINT_MATCH },
            );
            area = area.child(
                div()
                    .absolute()
                    .top(px(row as f32 * line))
                    .left(px(first as f32 * cell_width))
                    .w(px((last - first) as f32 * cell_width))
                    .h(px(line))
                    .bg(colour),
            );
        }
        for (row, text) in shown.rows.iter().enumerate() {
            area = area.child(
                div()
                    .absolute()
                    .top(px(row as f32 * line))
                    .left_0()
                    .h(px(line))
                    .child(text.clone()),
            );
        }
        let squiggle = paint(self.colors.err, 1.0);
        let start = self.compose_marks.get().0;
        for (place, (word, row, first, last)) in shown.marks.iter().enumerate() {
            let mark_pane = pane.clone();
            let mut fields = serde_json::Map::new();
            fields.insert("word".into(), json!(word));
            let left = *first as f32 * cell_width;
            let width = (last.saturating_sub(*first)).max(1) as f32 * cell_width;
            area = area.child(
                div()
                    .absolute()
                    .top(px(*row as f32 * line))
                    .left(px(left))
                    .w(px(width))
                    .h(px(line))
                    .on_mouse_down(MouseButton::Right, move |_, window, cx| {
                        mark_pane
                            .update(cx, |pane, cx| pane.compose_right_click(place, window, cx));
                        cx.stop_propagation();
                    })
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .bottom(px(t::SPELL_MARK_LIFT))
                            .h(px(t::SPELL_MARK_HEIGHT))
                            .bg(squiggle),
                    )
                    .child(record.landmark_with_fields(
                        "compose-mark",
                        start + place as u32,
                        fields,
                    )),
            );
        }
        let marks = self.compose_marks.get();
        self.compose_marks
            .set((marks.0 + shown.marks.len() as u32, marks.1));
        for &(row, col) in shown.carets.iter().filter(|_| shown.keyboard) {
            area = area.child(
                div()
                    .absolute()
                    .top(px(row as f32 * line + 2.0))
                    .left(px(col as f32 * cell_width))
                    .w(px(t::COMPOSE_CARET_WIDTH))
                    .h(px(line - 4.0))
                    .bg(paint(self.colors.foreground, 1.0)),
            );
        }
        let _ = cx;
        div()
            .flex_none()
            .pt(px(crate::pane::compose::BODY_PAD_TOP))
            .pb(px(crate::pane::compose::BODY_PAD_BOTTOM))
            .px(px(crate::pane::compose::BODY_PAD_X))
            .text_color(paint(self.colors.foreground, 1.0))
            .child(area)
            .into_any_element()
    }

    /// The F7 or right-click list under the word: its corrections, then 'Add "word" to your words'.
    #[allow(clippy::too_many_arguments)]
    fn compose_suggestions(
        &self,
        shown: &ComposeShown,
        labels: Vec<String>,
        selected: usize,
        pane: &gpui::Entity<TerminalPane>,
        cell_width: f32,
        line: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (row, col) = shown.suggest_at;
        let mut list = div()
            .absolute()
            .top(px(crate::pane::compose::HEAD
                + crate::pane::compose::BODY_PAD_TOP
                + (row + 1) as f32 * line))
            .left(px(
                crate::pane::compose::BODY_PAD_X + col as f32 * cell_width
            ))
            .w(px(t::COMPOSE_SPELL_MENU_WIDTH))
            .p(px(t::POPOVER_PADDING))
            .flex()
            .flex_col()
            .rounded_surface(self.kit.record(), "compose-spell", t::RADIUS_LARGE)
            .border_1()
            .border_color(paint(self.colors.border, 1.0))
            .bg(paint(self.colors.card, 1.0))
            .font_family(interface_font())
            .text_size(px(t::TEXT_UI));
        for (place, label) in labels.into_iter().enumerate() {
            let pick_pane = pane.clone();
            let row = Control::new(Kind::MenuItem, COMPOSE_IDS + 500 + place as u32, label)
                .group(SUGGESTION_GROUP)
                .checked(place == selected)
                .on_click(move |_, cx| {
                    pick_pane.update(cx, |pane, cx| pane.compose_pick(place, cx));
                });
            list = list.child(self.kit.build(SCREEN, row, window, cx));
        }
        list.into_any_element()
    }

    /// Writes absent the mark landmarks the last frame drew and this one did not.
    pub(super) fn compose_marks_frame_end(&self) {
        let (now, before) = self.compose_marks.get();
        for index in now..before {
            self.kit.record().landmark_absent("compose-mark", index);
        }
        self.compose_marks.set((0, now));
    }
}
