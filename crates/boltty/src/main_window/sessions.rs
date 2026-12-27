//! Named sessions in the window (mockups/sessions.html, "Attached elsewhere"): the window is a client of its own to
//! the session server, with its own current tab, focus and detached sessions.
//!
//! A session another client detached from this window is covered by "Detached", with a Show here button that takes
//! it back; the shells keep running. A pane the server keeps at another client's size (the rule of "Size with several
//! clients") is drawn at that size and says so in a line under it. A side tab counts the other clients showing it, and
//! its menu can copy the command that attaches to it from a terminal and detach the other clients.

use boltty_core::{SharedPaneSize, shell_quote};
use gpui::{
    AnyElement, ClipboardItem, Context, FontWeight, InteractiveElement, IntoElement, ParentElement, Styled, Window,
    div, px, svg,
};
use serde_json::{Map, Value, json};

use super::{MainWindow, SCREEN, side_tabs::escape};
use crate::control_record::RoundedSurface;
use crate::{
    control_look::paint,
    controls::{Control, Group, Kind, interface_font},
    icons::Icon,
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

/// The question card's buttons and its group.
pub(super) const QUESTION: Group = Group::horizontal("pane-question");
const QUESTION_IDS: u32 = 9920;
/// The grant chip's Take back, one per pane drawn.
const GRANT: Group = Group::horizontal("pane-grant");
const GRANT_IDS: u32 = 9930;
/// The banner's Keep and Allow.
const LOOSEN: Group = Group::horizontal("pane-commands-loosen");
const LOOSEN_IDS: u32 = 9960;
/// The clipboard banner's Keep it off and Allow.
const CLIPBOARD_LOOSEN: Group = Group::horizontal("clipboard-loosen");
const CLIPBOARD_LOOSEN_IDS: u32 = 9964;

/// `pane_commands`' values as Settings names them.
pub(crate) fn pane_commands_label(value: &str) -> &'static str {
    match value {
        "verbs" => "Basic actions only",
        "ask_every_time" => "Ask every time",
        "off" => "Nothing",
        _ => "Basic actions; ask for more",
    }
}

/// Why "Detach other clients" is greyed out with `detached_window = "never"`.
pub(super) const NEVER_DETACH: &str = "Off in Settings: Detached windows is Never";

impl MainWindow {
    /// The record's `session-client` line, measured on the panes' area: the id this window's connection gave itself as
    /// a client of the server (empty while the server keeps no views per client, or after a bare reconnect), and the
    /// window group it holds (empty when none).
    pub(super) fn session_client_record(&self) -> AnyElement {
        let mut fields = Map::new();
        fields.insert("client".into(), json!(self.client.client_id().unwrap_or_default()));
        fields.insert("window".into(), json!(self.client.window().unwrap_or_default()));
        self.kit.record().landmark_with_fields("session-client", 0, fields)
    }

    /// Gives Settings what its rows show of the server's sessions: the `pane_commands` value it applies and how many
    /// sessions have no handle. The planted fault `handles-uncounted` leaves the count out.
    pub(super) fn share_session_state(&mut self) {
        let applied = Some(self.status.agent.pane_commands.0.clone()).filter(|applied| !applied.is_empty());
        self.settings.set_pane_commands_applied(applied);
        let counted = !self.kit.record().faults().is("handles-uncounted");
        self.settings.set_without_handle(if counted { self.status.agent.without_handle } else { 0 });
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

    /// Called before each frame: when the question whose card had the keyboard is gone (answered, or its time was up),
    /// the pane gets the keyboard back; a question that comes after it does not take it over.
    pub(super) fn settle_question(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.shown_question().filter(|question| question.card.is_some()).map(|question| question.id);
        let gone = self.question_drawn.is_some() && self.question_drawn != shown;
        self.question_drawn = shown;
        if gone
            && self.kit.has_focus_in(QUESTION_IDS..QUESTION_IDS + 2, window)
            && !self.kit.record().faults().is("question-keeps-keyboard")
        {
            self.focus_active_pane(window, cx);
        }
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
            crate::popover::keeps_mouse(div())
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

    /// The card of a question a pane's own command asks (mockups/sessions.html, "Rules: questions in the window"):
    /// Boltty's, under the grid, naming the program and its process as the server sees them. Don't allow comes first.
    pub(super) fn pane_question_card(
        &self,
        question: &super::agent_fallback::Question,
        card: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let record = self.kit.record();
        let colors = &self.colors;
        let text = |key: &str| card[key].as_str().unwrap_or_default().to_owned();
        let program = text("program");
        let process = card["pid"].as_u64().map_or_else(String::new, |pid| format!(" (process {pid})"));
        let name = text("name");
        let kind = text("kind");
        let title = match kind.as_str() {
            "access" => format!("{program}{process} wants to control the session \u{201c}{}\u{201d}", text("session")),
            "list" => format!("{program}{process} wants your session names"),
            "rename_own" => format!("{program}{process} wants to rename this tab to \u{201c}{name}\u{201d}"),
            "new" => format!("{program}{process} wants to create the session \u{201c}{name}\u{201d}"),
            "switch" => format!("{program}{process} wants to move this window to \u{201c}{name}\u{201d}"),
            _ => format!("{program}{process} wants to detach this window"),
        };
        let body: Vec<String> = match kind.as_str() {
            "access" => vec![
                "Every program in this pane could then read the other panes of this session, type into them, and \
                 split panes and close them."
                    .into(),
                "It can never type into this pane, reach another session, change permissions or AI features, or \
                 update the server."
                    .into(),
                "An agent running in this pane gets this too. Panes added to the session later are included. It lasts \
                 until you take it back, or the pane closes."
                    .into(),
            ],
            "list" => vec!["Names and ids only. No titles, folders or contents.".into()],
            "rename_own" => vec!["Only this pane's tab.".into()],
            "new" => {
                let command = card["argv"]
                    .as_array()
                    .map(|argv| argv.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" "))
                    .filter(|command| !command.is_empty())
                    .unwrap_or_else(|| "your shell".into());
                let folder = card["cwd"].as_str().unwrap_or("its folder").to_owned();
                vec![format!(
                    "It would run {command} in {folder}. The new session gets no Agent access, and the command that \
                     asked gets none over it."
                )]
            }
            "switch" => vec!["Asked only while this pane has the keyboard; otherwise refused with no question.".into()],
            _ => vec!["The shells keep running.".into()],
        };
        let yes = if kind == "access" { "Allow" } else { "Allow once" };
        let answer = |option: &'static str, place: u32, label: &'static str| {
            let client = self.client.clone();
            let id = question.id;
            Control::new(Kind::Button, QUESTION_IDS + place, label).group(QUESTION).on_click(move |_, cx| {
                let client = client.clone();
                cx.background_executor()
                    .spawn(async move {
                        let _ = client.exchange(3, "question_answer", &json!({"question_id": id, "option": option}));
                    })
                    .detach();
            })
        };
        let no = answer("deny", 0, "Don't allow").primary();
        let allow = answer("allow", 1, yes);
        let mut body_column = div().flex().flex_col().gap(px(t::SPACE_4));
        for line in &body {
            body_column = body_column.child(div().child(escape(line)));
        }
        // The countdown from the moment this window first drew the question; the card is drawn again each second.
        let left = {
            let mut seen = self.question_seen.borrow_mut();
            seen.retain(|id, _| self.status.agent.questions.iter().any(|q| q.id == *id));
            let new = !seen.contains_key(&question.id);
            let first = *seen.entry(question.id).or_insert_with(std::time::Instant::now);
            // The planted fault `card-takes-keys` gives the card the keyboard as it shows.
            if new && record.faults().is("card-takes-keys") {
                cx.defer_in(window, |this, window, cx| this.kit.focus_first(SCREEN, QUESTION, window, cx));
            }
            60u64.saturating_sub(first.elapsed().as_secs())
        };
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_secs(1)).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
        // Esc gives the keyboard back to the pane and leaves the question open.
        let giver = cx.entity();
        let mut fields = Map::new();
        fields.insert("kind".into(), json!(kind));
        fields.insert("title".into(), json!(title));
        fields.insert("text".into(), json!(body.join(" ")));
        let head = format!("No answer means no: {left} s");
        fields.insert("head".into(), json!(head));
        div()
            .relative()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(t::SPACE_8))
            .mx(px(t::SPACE_8))
            .mb(px(t::SPACE_8))
            .p(px(t::SPACE_12))
            .on_key_down(move |event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    giver.update(cx, |this, cx| this.focus_active_pane(window, cx));
                }
            })
            .rounded_surface(record, "pane-question", t::RADIUS_LARGE)
            .border_1()
            .border_color(paint(colors.agent, 1.0))
            .bg(paint(colors.card, 1.0))
            .font_family(interface_font())
            .text_size(px(t::TEXT_UI))
            .text_color(paint(colors.foreground, 1.0))
            .child(
                div()
                    .flex()
                    .gap(px(t::SPACE_8))
                    .text_size(px(t::TEXT_STATUS))
                    .text_color(paint(colors.muted_foreground, 1.0))
                    .child(div().text_color(paint(colors.agent, 1.0)).child("Boltty asks"))
                    .child(div().flex_1().child("for a command in this pane"))
                    .child(div().child(head)),
            )
            .child(
                div()
                    .font_weight(FontWeight(f32::from(t::WEIGHT_DIALOG_TITLE)))
                    .text_size(px(t::TEXT_TITLE))
                    .child(escape(&title)),
            )
            .child(body_column)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(t::SPACE_8))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(t::TEXT_STATUS))
                            .text_color(paint(colors.muted_foreground, 1.0))
                            .child("Your keys still go to the pane. Ctrl+Shift+F6 gives this card the keyboard."),
                    )
                    .child(self.kit.build(SCREEN, no, window, cx))
                    .child(self.kit.build(SCREEN, allow, window, cx)),
            )
            .child(record.landmark_with_fields("pane-question", 0, fields))
            .into_any_element()
    }

    /// The mark on pane `id` while it holds rights over its own session, with Take back; None otherwise.
    pub(super) fn grant_chip(
        &self,
        id: &str,
        index: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let record = self.kit.record();
        if !self.status.agent.grants.iter().any(|pane| pane == id) {
            record.landmark_absent("pane-grant", index);
            return None;
        }
        let colors = &self.colors;
        let client = self.client.clone();
        let pane = id.to_owned();
        let take_back = Control::new(Kind::Button, GRANT_IDS + index, "Take back").group(GRANT).on_click(move |_, _| {
            let _ = client.exchange(3, "session_access_end", &json!({"tab_id": pane}));
        });
        let mut fields = Map::new();
        fields.insert("pane".into(), json!(id));
        fields.insert("text".into(), json!("Controls this session"));
        Some(
            crate::popover::keeps_mouse(div())
                .absolute()
                .top(px(t::SPACE_4))
                .right(px(t::SPACE_8))
                .flex()
                .items_center()
                .gap(px(t::SPACE_8))
                .px(px(t::SPACE_8))
                .py(px(t::SPACE_4))
                .rounded_surface(record, "pane-grant", t::RADIUS_LARGE)
                .border_1()
                .border_color(paint(colors.agent, 1.0))
                .bg(paint(colors.card, 1.0))
                .font_family(interface_font())
                .text_size(px(t::TEXT_STATUS))
                .text_color(paint(colors.agent, 1.0))
                .child("Controls this session")
                .child(self.kit.build(SCREEN, take_back, window, cx))
                .child(record.landmark_with_fields("pane-grant", index, fields))
                .into_any_element(),
        )
    }

    /// The line under the title bar while the config file asks to let commands in panes do more: Keep writes the old
    /// value back into the file, Allow confirms the new one. No pane can answer it.
    pub(super) fn loosen_banner(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let record = self.kit.record();
        let (effective, pending) = self.status.agent.pane_commands.clone();
        let Some(pending) = pending else {
            record.landmark_absent("pane-commands-loosen", 0);
            return None;
        };
        let (now, asked) = (pane_commands_label(&effective), pane_commands_label(&pending));
        let text = format!(
            "The settings file asks to let commands in panes do more: Commands typed in a pane, from \u{201c}{now}\u{201d} \
             to \u{201c}{asked}\u{201d}. It stays \u{201c}{now}\u{201d} until you answer."
        );
        let colors = &self.colors;
        let keeper = cx.entity();
        let old = effective.clone();
        let keep = Control::new(Kind::Button, LOOSEN_IDS, format!("Keep \u{201c}{now}\u{201d}"))
            .group(LOOSEN)
            .primary()
            .on_click(move |_, cx| {
                let old = old.clone();
                keeper.update(cx, |this, cx| {
                    // The planted fault `keep-not-written` leaves the file as it is.
                    if !this.kit.record().faults().is("keep-not-written") {
                        this.store_settings(&vec![("pane_commands", Some(json!(old)))], cx);
                    }
                });
            });
        let client = self.client.clone();
        let allow = Control::new(Kind::Button, LOOSEN_IDS + 1, "Allow").group(LOOSEN).on_click(move |_, _| {
            let _ = client.exchange(3, "pane_commands_confirm", &json!({"value": pending}));
        });
        let mut fields = Map::new();
        fields.insert("text".into(), json!(text));
        Some(
            div()
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(t::SPACE_8))
                .px(px(t::SPACE_12))
                .py(px(t::SPACE_4))
                .bg(paint(colors.card, 1.0))
                .border_b_1()
                .border_color(paint(colors.border, 1.0))
                .font_family(interface_font())
                .text_size(px(t::TEXT_UI))
                .text_color(paint(colors.foreground, 1.0))
                .child(div().flex_1().min_w_0().child(text))
                .child(self.kit.build(SCREEN, keep, window, cx))
                .child(self.kit.build(SCREEN, allow, window, cx))
                .child(record.landmark_with_fields("pane-commands-loosen", 0, fields))
                .into_any_element(),
        )
    }

    /// The line under the title bar while the config file asks to pass programs' copies on to the terminals attached
    /// with `boltty-cli attach`: Keep it off writes off back into the file, Allow confirms it. No pane can answer it.
    pub(super) fn clipboard_banner(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let record = self.kit.record();
        if !self.status.agent.clipboard_pending {
            record.landmark_absent("clipboard-loosen", 0);
            return None;
        }
        let title = "The settings file asks to pass copies to your outer terminal";
        let text = "A program in a pane could then put text on the clipboard of the terminal you attach from. It stays \
                    off until you answer.";
        let colors = &self.colors;
        let keeper = cx.entity();
        let keep = Control::new(Kind::Button, CLIPBOARD_LOOSEN_IDS, "Keep it off")
            .group(CLIPBOARD_LOOSEN)
            .primary()
            .on_click(move |_, cx| {
                keeper.update(cx, |this, cx| {
                    // The planted fault `keep-not-written` leaves the file as it is.
                    if !this.kit.record().faults().is("keep-not-written") {
                        this.store_settings(&vec![("attach_forward_clipboard", Some(json!(false)))], cx);
                    }
                });
            });
        let client = self.client.clone();
        let allow = Control::new(Kind::Button, CLIPBOARD_LOOSEN_IDS + 1, "Allow").group(CLIPBOARD_LOOSEN).on_click(
            move |_, _| {
                let _ = client.exchange(3, "pane_commands_confirm", &json!({"forward_clipboard": true}));
            },
        );
        let mut fields = Map::new();
        fields.insert("title".into(), json!(title));
        fields.insert("text".into(), json!(text));
        Some(
            div()
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(t::SPACE_8))
                .px(px(t::SPACE_12))
                .py(px(t::SPACE_4))
                .bg(paint(colors.card, 1.0))
                .border_b_1()
                .border_color(paint(colors.border, 1.0))
                .font_family(interface_font())
                .text_size(px(t::TEXT_UI))
                .text_color(paint(colors.foreground, 1.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(div().font_weight(FontWeight(f32::from(t::WEIGHT_MEDIUM))).child(title))
                        .child(div().text_color(paint(colors.muted_foreground, 1.0)).child(text)),
                )
                .child(self.kit.build(SCREEN, keep, window, cx))
                .child(self.kit.build(SCREEN, allow, window, cx))
                .child(record.landmark_with_fields("clipboard-loosen", 0, fields))
                .into_any_element(),
        )
    }

    /// The pane a session's command came from, when a command in a pane started tab `index`.
    pub(super) fn tab_started_from(&self, index: usize) -> Option<String> {
        let group = self.workspace.groups.get(index)?;
        self.status.agent.started_from.iter().find(|(id, _)| group.layout.contains(id)).map(|(_, pane)| pane.clone())
    }

    /// Whether a pane of tab `index` holds rights over the session.
    pub(super) fn tab_grant(&self, index: usize) -> bool {
        self.workspace
            .groups
            .get(index)
            .is_some_and(|group| self.status.agent.grants.iter().any(|pane| group.layout.contains(pane)))
    }

    /// The title of the tab that holds pane `pane` (a session's source), or the pane's id once it has closed.
    fn started_from_title(&self, pane: &str) -> String {
        self.workspace
            .groups
            .iter()
            .position(|group| group.layout.contains(pane))
            .map_or_else(|| pane.to_owned(), |tab| self.tab_title(tab))
    }

    /// Hashes [`Self::started_from_title`] into `hasher`, for cheap side-tab cache keys.
    pub(super) fn started_from_title_hash(&self, pane: &str, hasher: &mut impl std::hash::Hasher) {
        use std::hash::Hash as _;
        self.started_from_title(pane).hash(hasher);
    }

    /// The marks on tab `index`'s second line in the side tabs: the other clients showing it, and the session a
    /// command in a pane started it from. (A grant is marked on its pane, "Controls this session".)
    pub(super) fn session_marks(&self, index: usize) -> Vec<AnyElement> {
        let colors = &self.colors;
        let mark = |icon: Icon, text: String, ink| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(t::SPACE_2))
                .font_family(interface_font())
                .text_size(px(t::SIDE_STATE_TEXT))
                .text_color(paint(ink, 1.0))
                .child(svg().flex_none().data(icon.svg()).size(px(t::SIDE_SUB_ICON_SIZE)).text_color(paint(ink, 1.0)))
                .child(text)
                .into_any_element()
        };
        self.session_mark_texts(index)
            .into_iter()
            .map(|(icon, text)| mark(icon, text, colors.muted_foreground))
            .collect()
    }

    /// The texts of tab `index`'s session marks, in the order they are drawn, with their icons; the side-tab-row
    /// record writes the texts as its `marks` field.
    pub(super) fn session_mark_texts(&self, index: usize) -> Vec<(Icon, String)> {
        let mut marks = Vec::new();
        let others = self.tab_clients(index);
        if others > 0 {
            marks.push((Icon::Terminal, others.to_string()));
        }
        if let Some(pane) = self.tab_started_from(index) {
            marks.push((Icon::Link, format!("from {}", self.started_from_title(&pane))));
        }
        marks
    }

    /// The `marks` field of tab `index`'s side-tab-row record.
    pub(super) fn session_marks_field(&self, index: usize) -> serde_json::Value {
        json!(self.session_mark_texts(index).into_iter().map(|(_, text)| text).collect::<Vec<_>>())
    }

    /// The line above the panes of a session that a command in a pane started: which pane, so a session with a made-up
    /// name is never taken for one of yours.
    pub(super) fn started_from_line(&self) -> Option<AnyElement> {
        let record = self.kit.record();
        let Some(pane) = self.tab_started_from(self.workspace.active) else {
            record.landmark_absent("started-from", 0);
            return None;
        };
        let source = self.started_from_title(&pane);
        let text = format!("Started from a command in {source}. Agent access is off.");
        let colors = &self.colors;
        let mut fields = Map::new();
        fields.insert("text".into(), json!(text));
        fields.insert("pane".into(), json!(pane));
        Some(
            div()
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .px(px(t::SPACE_12))
                .py(px(t::SPACE_4))
                .bg(paint(colors.card, 1.0))
                .border_b_1()
                .border_color(paint(colors.border, 1.0))
                .font_family(interface_font())
                .text_size(px(t::TEXT_STATUS))
                .text_color(paint(colors.muted_foreground, 1.0))
                .child("Started from a command in ")
                .child(div().font_weight(FontWeight(f32::from(t::WEIGHT_DIALOG_TITLE))).child(escape(&source)))
                .child(". Agent access is off.")
                .child(record.landmark_with_fields("started-from", 0, fields))
                .into_any_element(),
        )
    }
}
