//! Reopen closed window… and End its shells… (mockups/instances-windows.html, "Closed windows" and "End its
//! shells").
//!
//! The list is a dialog over the dimmed window: the closed windows, newest first, each with its title, its tab count
//! and first tab names, when it closed, and the buttons Reopen and End its shells…. Up and Down choose a row, Enter
//! reopens it, Escape or a press outside closes the list. Reopen starts a window for it (windows.rs).
//!
//! End its shells… asks first, in the window's close question card: the title names the count and the window, the
//! rows its tabs. The keyboard starts on Keep it, so Enter and Escape keep, and the list comes back. End N shells
//! (drawn as a danger button) ends them as closing the tabs by hand does, and the closed window goes away.

use std::collections::HashMap;

use gpui::{
    AnyElement, Context, FocusHandle, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, MouseButton,
    ParentElement, Styled, Window, div, px,
};
use serde_json::json;

use super::{MainWindow, SCREEN as MAIN_SCREEN, close_question, side_tabs::escape, windows::tabs_words};
use crate::control_record::{RoundedSurface, Via};
use crate::{
    control_look::paint,
    controls::{Control, Group, Kind, interface_font},
    request_log, tokens as t,
};

/// The list's screen name in the control record.
pub(super) const SCREEN: &str = "closed-windows";
/// The list's width, logical px.
const LIST_WIDTH: f32 = 540.0;
/// The question's width, logical px.
const ASK_WIDTH: f32 = 480.0;
/// Control ids: each row's two buttons, two per row from here.
const FIRST_ROW_ID: u32 = 1;
/// The question's buttons (the close question's group, so the arrows step between them).
const KEEP_ID: u32 = close_question::ASK_IDS + 20;
const END_ID: u32 = close_question::ASK_IDS + 21;
/// How many tab names a row names before "and N more".
const NAMES_SHOWN: usize = 3;
const INTRO: &str = "Closed windows keep their tabs, and their shells keep running.";
const FOOTER: &str = "\u{2191} \u{2193} choose \u{b7} Enter reopens \u{b7} Esc closes";
const EMPTY: &str = "No closed windows.";

/// The open list: its keyboard, what had the keyboard before, the chosen row, the tabs' names by tab id, and the
/// closed window whose End its shells… question is up.
pub(super) struct ClosedDialog {
    focus: FocusHandle,
    give_back: Option<FocusHandle>,
    selected: usize,
    names: HashMap<String, String>,
    ending: Option<String>,
    /// The question's keyboard goes to Keep it after its first frame.
    focus_keep: bool,
}

/// Each tab's name by tab id, from the server's `session_list`; an unnamed tab is "untitled".
fn tab_names(client: &boltty_api::Client) -> HashMap<String, String> {
    let reply = request_log::exchange(client, 3, "session_list", &json!({})).unwrap_or_default();
    reply["sessions"]
        .as_array()
        .map(|sessions| {
            sessions
                .iter()
                .filter_map(|session| {
                    let id = session["tab_id"].as_str()?.to_owned();
                    let name = session["name"].as_str().unwrap_or("untitled").to_owned();
                    Some((id, name))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A row's buttons' group, `closed-window:<id>`; each name is made once for the window's life.
fn row_group(id: &str) -> Group {
    thread_local! {
        static NAMES: std::cell::RefCell<HashMap<String, &'static str>> = std::cell::RefCell::default();
    }
    let name = NAMES.with(|names| {
        *names
            .borrow_mut()
            .entry(id.to_owned())
            .or_insert_with(|| Box::leak(format!("closed-window:{id}").into_boxed_str()))
    });
    Group::horizontal(name)
}

/// "closed just now", "closed 14 min ago", "closed 3 h ago", "closed 2 days ago".
fn when_words(closed_at: Option<u64>) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let ago = now.saturating_sub(closed_at.unwrap_or(now));
    match ago {
        0..60 => "closed just now".to_owned(),
        60..3600 => format!("closed {} min ago", ago / 60),
        3600..86_400 => format!("closed {} h ago", ago / 3600),
        _ if ago / 86_400 == 1 => "closed 1 day ago".to_owned(),
        _ => format!("closed {} days ago", ago / 86_400),
    }
}

/// The first names and "and N more".
fn names_words(names: &[String]) -> String {
    if names.len() > NAMES_SHOWN {
        format!("{} and {} more", names[..NAMES_SHOWN].join(", "), names.len() - NAMES_SHOWN)
    } else {
        names.join(", ")
    }
}

impl MainWindow {
    /// Opens the list of closed windows, with the keyboard; what had it gets it back when the list closes.
    pub(super) fn open_closed_windows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.windows.refresh(&self.client);
        let focus = cx.focus_handle();
        let give_back = window.focused(cx);
        window.focus(&focus, cx);
        self.closed_dialog = Some(ClosedDialog {
            focus,
            give_back,
            selected: 0,
            names: tab_names(&self.client),
            ending: None,
            focus_keep: false,
        });
        cx.notify();
    }

    /// Closes the list (and any question over it) and gives the keyboard back.
    fn close_closed_windows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(dialog) = self.closed_dialog.take() {
            if let Some(handle) = dialog.give_back {
                window.focus(&handle, cx);
            }
            cx.notify();
        }
    }

    /// A key while the list or its question is up: the list's keys, Escape; every key stays with the dialog. True
    /// when the dialog is up.
    pub(super) fn closed_windows_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(dialog) = self.closed_dialog.as_mut() else {
            return false;
        };
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        let focused = self.kit.focused_control(window).map(|(_, id, _)| id);
        if dialog.ending.is_some() {
            // The question's two buttons: Tab and the arrows go from one to the other, Enter and Space press the one
            // with the keyboard (Keep it when neither has it), Escape keeps.
            match key {
                "escape" => self.keep_closed_window(window, cx),
                "tab" | "left" | "right" | "up" | "down" | "f6" => {
                    let to = usize::from(focused == Some(KEEP_ID) && key != "f6");
                    self.kit.focus_in_group(MAIN_SCREEN, close_question::GROUP, to, window, cx);
                }
                "enter" | "space" if focused == Some(END_ID) => {
                    let label = self.end_label();
                    self.kit.record().activate(MAIN_SCREEN, END_ID, &label, Via::Key);
                    self.end_closed_window(window, cx);
                }
                "enter" | "space" => {
                    if focused == Some(KEEP_ID) {
                        self.kit.record().activate(MAIN_SCREEN, KEEP_ID, "Keep it", Via::Key);
                    }
                    self.keep_closed_window(window, cx);
                }
                _ => return true,
            }
            cx.stop_propagation();
            cx.notify();
            return true;
        }
        let count = self.windows.closed().len();
        // A button of the list with the keyboard: its row and whether it is End its shells….
        let button = focused
            .and_then(|id| id.checked_sub(FIRST_ROW_ID))
            .map(|offset| (offset as usize / 2, offset % 2 == 1))
            .filter(|(row, _)| *row < count);
        match key {
            "escape" => self.close_closed_windows(window, cx),
            "tab" => {
                if !self.kit.focus_step(!mods.shift, window, cx) {
                    self.kit.focus_first_control(window, cx);
                }
            }
            "f6" if mods.control => {
                self.kit.focus_first_control(window, cx);
            }
            // Left and Right go between a row's two buttons.
            "left" | "right" if button.is_some() => {
                let Some((row, end)) = button else {
                    return true;
                };
                let Some(group) = self.windows.closed().get(row).map(|group| row_group(&group.id)) else {
                    return true;
                };
                self.kit.focus_in_group(SCREEN, group, usize::from(!end), window, cx);
            }
            "up" if count > 0 => {
                dialog.selected = (dialog.selected + count - 1) % count;
            }
            "down" if count > 0 => {
                dialog.selected = (dialog.selected + 1) % count;
            }
            "enter" | "space" if button.is_some() => {
                let Some((row, end)) = button else {
                    return true;
                };
                let Some(id) = self.windows.closed().get(row).map(|group| group.id.clone()) else {
                    return true;
                };
                let control = FIRST_ROW_ID + 2 * row as u32 + u32::from(end);
                let label = if end { "End its shells\u{2026}" } else { "Reopen" };
                self.kit.record().activate(SCREEN, control, label, Via::Key);
                if end {
                    self.ask_end_closed_window(&id, cx);
                } else {
                    self.reopen_from_list(&id, window, cx);
                }
            }
            "enter" => {
                let chosen = self.windows.closed().get(dialog.selected).map(|group| group.id.clone());
                if let Some(id) = chosen {
                    self.close_closed_windows(window, cx);
                    self.reopen_window(&id, cx);
                }
            }
            _ => return true,
        }
        cx.stop_propagation();
        cx.notify();
        true
    }

    /// End N shells's label for the question up now.
    fn end_label(&self) -> String {
        let shells = self
            .closed_dialog
            .as_ref()
            .and_then(|dialog| dialog.ending.as_ref())
            .and_then(|id| self.windows.groups.iter().find(|group| group.id == *id))
            .map_or(0, |group| group.tabs.len());
        if shells == 1 { "End 1 shell".to_owned() } else { format!("End {shells} shells") }
    }

    /// Reopen on a row: the list closes and the window is started.
    fn reopen_from_list(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.close_closed_windows(window, cx);
        self.reopen_window(id, cx);
    }

    /// End its shells… on a row: the question comes up over the list, which waits under it.
    fn ask_end_closed_window(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(dialog) = self.closed_dialog.as_mut() {
            dialog.ending = Some(id.to_owned());
            dialog.focus_keep = true;
            cx.notify();
        }
    }

    /// Keep it, Enter or Escape on the question: nothing ends, and the list has the keyboard again.
    fn keep_closed_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(dialog) = self.closed_dialog.as_mut() {
            dialog.ending = None;
            window.focus(&dialog.focus, cx);
            cx.notify();
        }
    }

    /// End N shells: the closed window's shells end and it goes away; the list stays open on what is left.
    fn end_closed_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.closed_dialog.as_mut().and_then(|dialog| dialog.ending.take()) else {
            return;
        };
        self.end_window(&id, cx);
        if let Some(dialog) = self.closed_dialog.as_mut() {
            dialog.selected = dialog.selected.min(self.windows.closed().len().saturating_sub(1));
            window.focus(&dialog.focus, cx);
        }
    }

    /// Before a frame: the question's keyboard goes to Keep it once its first frame has made the button.
    pub(super) fn closed_windows_frame(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.closed_dialog.as_mut().filter(|dialog| dialog.focus_keep) else {
            return;
        };
        dialog.focus_keep = false;
        // The planted fault `end-shells-wrong-focus` starts the question on End N shells.
        let wrong = self.kit.record().faults().is("end-shells-wrong-focus");
        cx.defer_in(window, move |this, window, cx| {
            if wrong {
                this.kit.focus_in_group(MAIN_SCREEN, close_question::GROUP, 1, window, cx);
            } else {
                this.kit.focus_first(MAIN_SCREEN, close_question::GROUP, window, cx);
            }
        });
    }

    /// Whether End its shells…'s question is up: the window's close question card is this one's then.
    pub(super) fn ending_closed_window(&self) -> bool {
        self.closed_dialog.as_ref().is_some_and(|dialog| dialog.ending.is_some())
    }

    /// The list, or the question over the dimmed window; nothing while the list is closed.
    pub(super) fn closed_windows_layer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let record = self.kit.record().clone();
        let Some(dialog) = self.closed_dialog.as_ref() else {
            record.landmark_absent("closed-windows", 0);
            return None;
        };
        let scale = window.scale_factor();
        let hair = t::hairline(scale);
        let colors = self.colors.clone();
        let (card, width) = match dialog.ending.clone() {
            Some(id) => (self.end_question(&id, window, cx)?, ASK_WIDTH),
            None => {
                // Tab walks the list's buttons only, never the window behind it.
                self.kit.trap(SCREEN);
                (self.closed_list(window, cx), LIST_WIDTH)
            }
        };
        let focus = self.closed_dialog.as_ref()?.focus.clone();
        let panel = div()
            .relative()
            .flex()
            .flex_col()
            .w(px(width))
            .max_w_full()
            .track_focus(&focus)
            .occlude()
            .border(px(hair))
            .border_color(paint(colors.border, 1.0))
            .bg(paint(colors.card, 1.0))
            .font_family(interface_font())
            .text_size(px(t::TEXT_UI))
            .text_color(paint(colors.foreground, 1.0))
            .child(card);
        // Measured from a wrapper with no edge of its own, so the list's box holds its border too (540 wide).
        let measured = if self.closed_dialog.as_ref().is_some_and(|dialog| dialog.ending.is_none()) {
            Some(self.kit.record().landmark("closed-windows", 0))
        } else {
            // The question over the list is up: the list waits under it, not drawn.
            self.kit.record().landmark_absent("closed-windows", 0);
            None
        };
        let panel = div().relative().flex_none().child(panel).children(measured);
        let closer = cx.entity();
        let scrim = div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .bg(paint([0, 0, 0, 255], t::SETTINGS_SCRIM_OPACITY))
            .occlude()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                closer.update(cx, |this, cx| {
                    if this.ending_closed_window() {
                        this.keep_closed_window(window, cx);
                    } else {
                        this.close_closed_windows(window, cx);
                    }
                });
            });
        let viewport = window.viewport_size();
        let whole = |value: f32| (value * scale).round() / scale;
        let left = whole((f32::from(viewport.width) - width) / 2.0).max(0.0);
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

    /// The list's card: its title, the intro, a row per closed window and the footer.
    fn closed_list(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let record = self.kit.record();
        let colors = &self.colors;
        let muted = paint(colors.muted_foreground, 1.0);
        let dialog = self.closed_dialog.as_ref().expect("the list is open");
        let mut list = div().flex().flex_col().gap(px(t::SPACE_4));
        let closed = self.windows.closed();
        if closed.is_empty() {
            list = list.child(div().px(px(t::SPACE_8)).text_color(muted).child(EMPTY));
        }
        for (index, group) in closed.iter().enumerate() {
            let names: Vec<String> = group
                .tabs
                .iter()
                .map(|tab| dialog.names.get(tab).cloned().unwrap_or_else(|| "untitled".to_owned()))
                .collect();
            let selected = index == dialog.selected;
            let when = when_words(group.closed_at);
            let buttons = row_group(&group.id);
            let reopen = {
                let entity = cx.entity();
                let id = group.id.clone();
                let mut control = Control::new(Kind::Button, FIRST_ROW_ID + 2 * index as u32, "Reopen")
                    .group(buttons)
                    .on_click(move |window, cx| {
                        entity.update(cx, |this, cx| this.reopen_from_list(&id, window, cx));
                    });
                if selected {
                    control = control.primary();
                }
                control
            };
            let end = {
                let entity = cx.entity();
                let id = group.id.clone();
                Control::new(Kind::Button, FIRST_ROW_ID + 2 * index as u32 + 1, "End its shells\u{2026}")
                    .group(buttons)
                    .on_click(move |_, cx| {
                        entity.update(cx, |this, cx| this.ask_end_closed_window(&id, cx));
                    })
            };
            let mut fields = serde_json::Map::new();
            fields.insert("window_id".into(), json!(group.id));
            fields.insert("title".into(), json!(group.title));
            fields.insert("tabs".into(), json!(group.tabs.len()));
            fields.insert("tab_names".into(), json!(names));
            fields.insert("when".into(), json!(when));
            fields.insert("selected".into(), json!(selected));
            let what = div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .font_weight(FontWeight(f32::from(t::WEIGHT_MEDIUM)))
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(escape(&group.title)),
                )
                .child(
                    div()
                        .text_color(muted)
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(escape(&format!("{}: {}", group.tab_count(), names_words(&names)))),
                );
            let mut row = div()
                .relative()
                .flex()
                .items_center()
                .gap(px(t::SPACE_8))
                .px(px(t::SPACE_8))
                .py(px(t::SPACE_4))
                .rounded(px(t::RADIUS_ROW))
                .child(what)
                .child(div().flex_none().text_color(muted).whitespace_nowrap().child(when))
                .child(self.kit.build(SCREEN, reopen, window, cx))
                .child(self.kit.build(SCREEN, end, window, cx))
                .child(record.landmark_with_fields("closed-window-row", index as u32, fields));
            if selected {
                row = row.bg(paint(colors.accent, 1.0));
            }
            list = list.child(row);
        }
        div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(t::SPACE_8))
            .p(px(t::SPACE_8))
            .rounded_surface(record, "closed-windows", t::RADIUS_LARGE)
            .child(
                div()
                    .px(px(t::SPACE_8))
                    .pt(px(t::SPACE_4))
                    .font_weight(FontWeight(f32::from(t::WEIGHT_DIALOG_TITLE)))
                    .text_size(px(t::TEXT_TITLE))
                    .child("Reopen closed window"),
            )
            .child(div().px(px(t::SPACE_8)).text_color(muted).child(INTRO))
            .child(list)
            .child(
                div()
                    .px(px(t::SPACE_8))
                    .pt(px(t::SPACE_8))
                    .border_t(px(t::hairline(window.scale_factor())))
                    .border_color(paint(colors.border, 1.0))
                    .text_color(muted)
                    .child(FOOTER),
            )
            .into_any_element()
    }

    /// End its shells…'s question for closed window `id`: the close question card's landmark, with Keep it (primary)
    /// and End N shells (danger) in the close question's group on the main window.
    fn end_question(&self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let record = self.kit.record();
        let colors = &self.colors;
        let dialog = self.closed_dialog.as_ref()?;
        let group = self.windows.groups.iter().find(|group| group.id == id)?;
        let shells = group.tabs.len();
        let title = format!(
            "End {} in the closed window \"{}\"?",
            if shells == 1 { "1 shell".to_owned() } else { format!("{shells} shells") },
            group.title
        );
        let rows: Vec<String> = group
            .tabs
            .iter()
            .map(|tab| dialog.names.get(tab).cloned().unwrap_or_else(|| "untitled".to_owned()))
            .collect();
        let text = format!("This closes its {} as closing them by hand does. Nothing else changes.", tabs_words(shells));
        let keep = {
            let entity = cx.entity();
            Control::new(Kind::Button, KEEP_ID, "Keep it")
                .group(close_question::GROUP)
                .primary()
                .on_click(move |window, cx| entity.update(cx, |this, cx| this.keep_closed_window(window, cx)))
        };
        let end = {
            let entity = cx.entity();
            let label = if shells == 1 { "End 1 shell".to_owned() } else { format!("End {shells} shells") };
            let mut control = Control::new(Kind::Button, END_ID, label)
                .group(close_question::GROUP)
                .on_click(move |window, cx| entity.update(cx, |this, cx| this.end_closed_window(window, cx)));
            // The planted fault `end-shells-not-danger` draws it as a plain button.
            if !record.faults().is("end-shells-not-danger") {
                control = control.danger();
            }
            control
        };
        let muted = paint(colors.muted_foreground, 1.0);
        let mut card = div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(t::SPACE_8))
            .p(px(t::SPACE_16))
            .rounded_surface(record, "close-question", t::RADIUS_LARGE)
            .child(
                div()
                    .font_weight(FontWeight(f32::from(t::WEIGHT_DIALOG_TITLE)))
                    .text_size(px(t::TEXT_TITLE))
                    .child(escape(&title)),
            );
        for row in &rows {
            card = card.child(
                div().whitespace_nowrap().min_w_0().overflow_hidden().text_ellipsis().child(escape(row)),
            );
        }
        let fields = json!({"title": title, "text": text, "rows": rows});
        Some(
            card.child(div().text_color(muted).child(escape(&text)))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(t::SPACE_8))
                        .pt(px(t::SPACE_4))
                        .child(self.kit.build(MAIN_SCREEN, keep, window, cx))
                        .child(self.kit.build(MAIN_SCREEN, end, window, cx)),
                )
                .child(record.landmark_with_fields(
                    "close-question",
                    0,
                    fields.as_object().cloned().unwrap_or_default(),
                ))
                .into_any_element(),
        )
    }
}
