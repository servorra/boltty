//! Named sessions in the window (mockups/sessions.html, "Attached elsewhere"): the window is a client of its own to
//! the session server, with its own current tab, focus and detached sessions.
//!
//! A session another client detached from this window is covered by "Detached", with a Show here button that takes
//! it back; the shells keep running. A pane the server keeps at another client's size (the rule of "Size with several
//! clients") is drawn at that size and says so in a line under it. A side tab counts the other clients showing it, and
//! its menu can copy the command that attaches to it from a terminal and detach the other clients.

use boltty_core::{SharedPaneSize, shell_quote};
use gpui::{
    AnyElement, ClipboardItem, Context, FontWeight, IntoElement, ParentElement, Styled, Window,
    div, px,
};
use serde_json::{Map, Value, json};

use super::{MainWindow, SCREEN, side_tabs::escape};
use crate::{
    control_look::paint,
    controls::{Control, Group, Kind, interface_font},
    request_log, tokens as t,
};

/// The cover's button, its own group.
const DETACHED: Group = Group::horizontal("detached");
/// The size note's button.
const SIZE_NOTE: Group = Group::horizontal("pane-size-note");
/// Control id of the cover's Show here.
const SHOW_HERE_ID: u32 = 9900;
/// Control ids of the size notes' Detach other clients, one per pane drawn.
const NOTE_IDS: u32 = 9910;

/// Why "Detach other clients" is greyed out with `detached_window = "never"`.
pub(super) const NEVER_DETACH: &str = "Off in Settings: Detached windows is Never";

impl MainWindow {
    /// The record's `session-client` line, measured on the panes' area: the id this window gives itself as a client of
    /// the server (empty while the server keeps no views per client).
    pub(super) fn session_client_record(&self) -> AnyElement {
        let mut fields = Map::new();
        fields.insert("client".into(), json!(self.client.client_id().unwrap_or_default()));
        self.kit.record().landmark_with_fields("session-client", 0, fields)
    }

    /// The id of tab `index` as a session: its first pane.
    fn session_id(&self, index: usize) -> Option<String> {
        self.workspace.groups.get(index).and_then(|group| group.layout.leaves().into_iter().next())
    }

    /// Whether tab `index` is detached from this window.
    pub(super) fn tab_detached(&self, index: usize) -> bool {
        let Some(group) = self.workspace.groups.get(index) else { return false };
        self.client
            .session_view()
            .is_some_and(|view| view.detached.iter().any(|id| group.layout.contains(id)))
    }

    /// How many other clients show tab `index` (0 from a server without client views).
    pub(super) fn tab_clients(&self, index: usize) -> u64 {
        self.client.session_view().and_then(|view| view.clients.get(index).copied()).unwrap_or(0)
    }

    /// The cover over the shown tab when it is detached from this window, in the panes' place; None otherwise, and
    /// the cover's landmark is written absent.
    pub(super) fn detached_cover(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let record = self.kit.record();
        let index = self.workspace.active;
        if !self.tab_detached(index) {
            record.landmark_absent("detached-cover", 0);
            return None;
        }
        let colors = &self.colors;
        let title = format!("Detached from \u{201c}{}\u{201d}", self.tab_title(index));
        let text = "Another client detached this window from the session. The shells keep running.";
        let id = self.session_id(index)?;
        let entity = cx.entity();
        let show = Control::new(Kind::Button, SHOW_HERE_ID, "Show here")
            .group(DETACHED)
            .primary()
            .on_click(move |_, cx| {
                entity.update(cx, |this, cx| this.show_here(&id, cx));
            });
        let mut fields = Map::new();
        fields.insert("text".into(), json!(format!("{title}. {text}")));
        Some(
            div()
                .relative()
                .flex()
                .flex_1()
                .flex_col()
                .gap(px(t::SPACE_8))
                .items_center()
                .justify_center()
                .p(px(t::SPACE_16))
                .bg(paint(colors.background, 1.0))
                .font_family(interface_font())
                .text_size(px(t::TEXT_UI))
                .text_color(paint(colors.muted_foreground, 1.0))
                .child(
                    div()
                        .font_weight(FontWeight(f32::from(t::WEIGHT_DIALOG_TITLE)))
                        .text_color(paint(colors.foreground, 1.0))
                        .child(escape(&title)),
                )
                .child(div().child(text))
                .child(self.kit.build(SCREEN, show, window, cx))
                .child(record.landmark_with_fields("detached-cover", 0, fields))
                .into_any_element(),
        )
    }

    /// Show here: the session is this window's again, and its current tab.
    fn show_here(&mut self, id: &str, cx: &mut Context<Self>) {
        match request_log::exchange(&self.client, 3, "session_show", &json!({"tab_id": id})) {
            Ok(reply) => {
                if let Ok(workspace) = self.client.workspace_from(reply) {
                    self.workspace = workspace;
                }
            }
            Err(error) => self.notice = Some(format!("showing the session here: {}", error.message)),
        }
        cx.notify();
    }

    /// Detach other clients: every other client showing tab `index` is detached from it.
    pub(super) fn detach_other_clients(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(id) = self.session_id(index) else { return };
        if let Err(error) = request_log::exchange(&self.client, 3, "session_detach_others", &json!({"tab_id": id})) {
            self.notice = Some(format!("detaching the other clients: {}", error.message));
        }
        cx.notify();
    }

    /// Copy attach command: the command that attaches to tab `index` from a terminal, quoted for the user's shell.
    pub(super) fn copy_attach_command(&mut self, index: usize, cx: &mut Context<Self>) {
        let name = self.workspace.groups.get(index).and_then(|group| group.name.clone());
        let Some(name) = name.or_else(|| self.session_id(index)) else { return };
        let command = format!("boltty-cli attach {}", shell_quote::for_users_shell(&name));
        cx.write_to_clipboard(ClipboardItem::new_string(command));
    }

    /// The fields of pane `id`'s landmark: the grid this window gives it (`grid`) and the size it has now (`size`),
    /// each as [rows, cols].
    pub(super) fn pane_size_fields(&self, id: &str, cx: &Context<Self>) -> Map<String, Value> {
        let mut fields = Map::new();
        if let Some((pane, _)) = self.panes.get(id) {
            let pane = pane.read(cx);
            let (rows, cols) = pane.size_sent();
            fields.insert("grid".into(), json!([rows, cols]));
            if let Some((rows, cols)) = pane.shown_size() {
                fields.insert("size".into(), json!([rows, cols]));
            }
        }
        fields
    }

    /// The line under pane `id` while the server keeps it at another client's size: that size, why, and Detach other
    /// clients. None while the pane has this window's grid, and the note's landmark is written absent.
    pub(super) fn pane_size_note(
        &self,
        id: &str,
        index: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let record = self.kit.record();
        let sizes = self.panes.get(id).map(|(pane, _)| {
            let pane = pane.read(cx);
            (pane.size_sent(), pane.shown_size())
        });
        let Some((grid, Some(size))) = sizes.filter(|(grid, _)| grid.0 > 0 && grid.1 > 0) else {
            record.landmark_absent("pane-size-note", index);
            return None;
        };
        if size == grid {
            record.landmark_absent("pane-size-note", index);
            return None;
        }
        let (rows, cols) = size;
        let why = match self.live.shared_pane_size {
            SharedPaneSize::Latest => "the size of another client, which typed last. Type here to take this window's size.",
            SharedPaneSize::Smallest => "the smallest client's size. Set by \u{201c}Size with several clients: Smallest\u{201d}.",
            SharedPaneSize::Largest => "the largest client's size. Set by \u{201c}Size with several clients: Largest\u{201d}.",
        };
        let text = format!("{cols} \u{d7} {rows}: {why}");
        let colors = &self.colors;
        let tab = self.workspace.groups.iter().position(|group| group.layout.contains(id));
        let entity = cx.entity();
        let detach = Control::new(Kind::Button, NOTE_IDS + index, "Detach other clients")
            .group(SIZE_NOTE)
            .enabled(self.live.detach_others)
            .on_click(move |_, cx| {
                if let Some(tab) = tab {
                    entity.update(cx, |this, cx| this.detach_other_clients(tab, cx));
                }
            });
        let mut fields = Map::new();
        fields.insert("text".into(), json!(text));
        fields.insert("rows".into(), json!(rows));
        fields.insert("cols".into(), json!(cols));
        Some(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .flex()
                .items_center()
                .gap(px(t::SPACE_8))
                .px(px(t::SPACE_12))
                .py(px(t::SPACE_4))
                .border_t_1()
                .border_color(paint(colors.border, 1.0))
                .bg(paint(colors.card, 1.0))
                .font_family(interface_font())
                .text_size(px(t::TEXT_STATUS))
                .text_color(paint(colors.foreground, 1.0))
                .child(div().flex_1().min_w_0().child(text))
                .children(self.live.session_menu_entries.then(|| self.kit.build(SCREEN, detach, window, cx)))
                .child(record.landmark_with_fields("pane-size-note", index, fields))
                .into_any_element(),
        )
    }
}
