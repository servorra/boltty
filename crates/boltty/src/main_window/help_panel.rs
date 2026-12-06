//! The help panel (AI help): a column of its own between the panes and the tools panel that shows the focused pane's
//! conversation with the model, shared with Ask, and a composer for questions.
//!
//! Answers are text. Commands in them become cards with Put in input and Copy, never Run: Put in input puts the
//! command into the pane's input, where only Enter runs it. Control bytes in an answer are drawn as their pictures
//! (␛, ␇) and never reach a terminal. "Ask about this" on a block opens the panel with that block attached. Post-AI
//! mode shows none of it.

use std::collections::HashMap;

use boltty_state::keys::Key;
use gpui::{
    AnyElement, ClipboardItem, Context, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent,
    ParentElement, Styled, Window, div, px,
};
use serde_json::{Value, json};

use super::{MainWindow, SCREEN, chord_of, paint};
use crate::control_record::RoundedSurface;
use crate::{
    controls::{Control, Group, Kind, interface_font},
    icons::Icon,
    pane::ask::Outcome,
    tokens as t,
};

/// Control ids of the panel: its header's buttons, the composer, then three per card.
const HELP_IDS: u32 = 8000;
const NEW_ID: u32 = HELP_IDS;
const CLOSE_ID: u32 = HELP_IDS + 1;
const COMPOSER_ID: u32 = HELP_IDS + 2;
const CARD_IDS: u32 = HELP_IDS + 10;
/// The title bar's button.
pub(super) const HELP_BUTTON_ID: u32 = HELP_IDS + 499;
/// What Enter with nothing typed asks about an attached block.
const WHY_FAILED: &str = "Why did this fail?";
const WHAT_MEANS: &str = "What does this output mean?";
/// Each card's group for the record and the arrows; cards past the last share its group.
const CARD_GROUPS: [&str; 32] = [
    "help-card:0",
    "help-card:1",
    "help-card:2",
    "help-card:3",
    "help-card:4",
    "help-card:5",
    "help-card:6",
    "help-card:7",
    "help-card:8",
    "help-card:9",
    "help-card:10",
    "help-card:11",
    "help-card:12",
    "help-card:13",
    "help-card:14",
    "help-card:15",
    "help-card:16",
    "help-card:17",
    "help-card:18",
    "help-card:19",
    "help-card:20",
    "help-card:21",
    "help-card:22",
    "help-card:23",
    "help-card:24",
    "help-card:25",
    "help-card:26",
    "help-card:27",
    "help-card:28",
    "help-card:29",
    "help-card:30",
    "help-card:31",
];
/// How often an answer that is still coming in is looked at.
const POLL_MS: u64 = 150;

/// A block "Ask about this" attached to the next question.
#[derive(Clone, Debug)]
struct Attached {
    pane: String,
    block: String,
    command: String,
    exit: Option<i64>,
}

/// The panel's state in the window.
#[derive(Default)]
pub(super) struct HelpPanel {
    pub(super) open: bool,
    composer: String,
    field: Option<FocusHandle>,
    attached: Option<Attached>,
    /// Each pane's conversation as last fetched from the session server.
    threads: HashMap<String, Vec<Value>>,
    /// The pane whose conversation the panel shows.
    shown: Option<String>,
    /// How many row and card landmarks the last frame wrote, so fewer can be written absent.
    drawn: (u32, u32),
}

/// An answer's text as the panel draws it: control bytes as their pictures, so none can act on a terminal.
fn pictured(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\n' => '\n',
            '\u{7f}' => '\u{2421}',
            c if (c as u32) < 0x20 => char::from_u32(0x2400 + c as u32).unwrap_or('\u{fffd}'),
            c => c,
        })
        .collect()
}

/// One stretch of an answer as the panel draws it: prose, or a fenced block's command, drawn as a card.
#[derive(Debug, PartialEq, Eq)]
enum Segment {
    Prose(String),
    Command(String),
}

/// An answer split into its prose and its fenced blocks, in order. The fence lines themselves are not drawn: each
/// block becomes a card where it stood. An empty block is dropped, and a fence that never closes runs to the end of
/// the answer, as in CommonMark (a model's answer often ends without its closing fence).
fn segments_of(text: &str) -> Vec<Segment> {
    fn push(segments: &mut Vec<Segment>, lines: &[&str], make: fn(String) -> Segment) {
        let text = lines.join("\n").trim().to_owned();
        if !text.is_empty() {
            segments.push(make(text));
        }
    }
    let lines: Vec<&str> = text.lines().collect();
    let mut segments = Vec::new();
    let mut prose_from = 0;
    let mut open: Option<usize> = None;
    for (at, line) in lines.iter().enumerate() {
        if !line.trim_start().starts_with("```") {
            continue;
        }
        match open.take() {
            Some(start) => {
                push(&mut segments, &lines[start + 1..at], Segment::Command);
                prose_from = at + 1;
            }
            None => {
                push(&mut segments, &lines[prose_from..at], Segment::Prose);
                open = Some(at);
            }
        }
    }
    match open {
        Some(start) => push(&mut segments, &lines[start + 1..], Segment::Command),
        None => push(&mut segments, &lines[prose_from..], Segment::Prose),
    }
    segments
}

impl MainWindow {
    /// Whether the panel may show: not in Post-AI mode (the planted fault `postai-shows-help` shows it there).
    pub(super) fn help_offered(&self) -> bool {
        !self.post_ai || self.kit.record().faults().postai_shows_help()
    }

    /// The panel's width while it is open, for the panes' room; 0 while closed.
    pub(super) fn help_width(&self) -> f32 {
        if !(self.help.open && self.help_offered()) {
            return 0.0;
        }
        if self.kit.record().faults().help_panel_260() {
            260.0
        } else {
            t::HELP_PANEL_WIDTH
        }
    }

    /// Ctrl+Shift+H and the title bar's button: the panel opens with the keyboard in its composer, or closes and
    /// gives the keyboard back to the pane.
    pub(super) fn toggle_help(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.help_offered() || self.remote.is_some() {
            return;
        }
        self.help.open = !self.help.open;
        if self.help.open {
            self.focus_composer(window, cx);
        } else if let Some(id) = self.focused_pane(window, cx)
            && let Some((pane, ..)) = self.panes.get(&id)
        {
            let handle = pane.read(cx).focus_handle().clone();
            window.focus(&handle, cx);
        }
        cx.notify();
    }

    /// Opens the panel without moving the keyboard (an Ask answer that holds several commands).
    pub(super) fn open_help(&mut self, cx: &mut Context<Self>) {
        if self.help_offered() {
            self.help.open = true;
            self.help.shown = None;
            cx.notify();
        }
    }

    /// "Ask about this" on a block: the panel opens with the block attached and the keyboard in the composer.
    pub(super) fn ask_about(
        &mut self,
        pane: &str,
        block: String,
        command: String,
        exit: Option<i64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.help_offered() {
            return;
        }
        self.help.open = true;
        self.help.attached = Some(Attached {
            pane: pane.to_owned(),
            block,
            command,
            exit,
        });
        self.focus_composer(window, cx);
        cx.notify();
    }

    /// Whether the composer has the keyboard.
    pub(super) fn help_focused(&self, window: &Window) -> bool {
        self.help
            .field
            .as_ref()
            .is_some_and(|field| field.is_focused(window))
    }

    fn focus_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let field = self
            .help
            .field
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        window.focus(&field, cx);
    }

    /// The title bar's button for the panel; none in Post-AI mode.
    pub(super) fn help_button(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.help_offered() {
            return None;
        }
        let this = cx.entity();
        let mut button = Control::new(Kind::IconButton, HELP_BUTTON_ID, "Help panel")
            .icon(Icon::Message)
            .checked(self.help.open)
            .on_click(move |window, cx| this.update(cx, |this, cx| this.toggle_help(window, cx)));
        if let Some(reason) = self.remote_refuses_action(boltty_state::keys::Action::ToggleHelp) {
            button = button.enabled(false).tooltip(reason);
        }
        Some(self.kit.build(SCREEN, button, window, cx))
    }

    /// The pane the panel follows: the focused one (the planted fault `panel-window-wide` keeps the first it showed).
    fn help_pane(&self, window: &Window, cx: &gpui::App) -> Option<String> {
        if self.kit.record().faults().panel_window_wide()
            && let Some(shown) = &self.help.shown
        {
            return Some(shown.clone());
        }
        self.focused_pane(window, cx)
    }

    /// Fetches a pane's conversation; again shortly while an answer is still coming in.
    fn help_fetch(&mut self, pane: String, window: &mut Window, cx: &mut Context<Self>) {
        let client = self.client.clone();
        cx.spawn_in(window, async move |this, cx| {
            let background = cx.background_executor().clone();
            loop {
                let pane_id = pane.clone();
                let client = client.clone();
                let reply = background
                    .spawn(async move {
                        client.exchange(4, "ai_conversation", &json!({"tab_id": pane_id}))
                    })
                    .await;
                let turns: Vec<Value> = reply
                    .ok()
                    .and_then(|reply| reply["turns"].as_array().cloned())
                    .unwrap_or_default();
                let streaming = turns
                    .last()
                    .is_some_and(|turn| turn["state"] == "streaming");
                let keep = this
                    .update(cx, |this, cx| {
                        this.help.threads.insert(pane.clone(), turns);
                        cx.notify();
                        this.help.open
                    })
                    .unwrap_or(false);
                if !(streaming && keep) {
                    break;
                }
                background
                    .timer(std::time::Duration::from_millis(POLL_MS))
                    .await;
            }
        })
        .detach();
    }

    /// Enter in the composer: the question (or, with a block attached and nothing typed, the block's own question)
    /// goes to the session server for the pane the panel follows.
    fn help_send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pane) = self.help_pane(window, cx) else {
            return;
        };
        let attached = self
            .help
            .attached
            .take()
            .filter(|attached| attached.pane == pane);
        let typed = std::mem::take(&mut self.help.composer).trim().to_owned();
        let question = match (&attached, typed.is_empty()) {
            (_, false) => typed,
            (Some(block), true) if block.exit.unwrap_or(0) != 0 => WHY_FAILED.to_owned(),
            (Some(_), true) => WHAT_MEANS.to_owned(),
            (None, true) => return,
        };
        let attach = attached
            .filter(|_| !self.kit.record().faults().ask_about_unattached())
            .map(|attached| attached.block);
        let client = self.client.clone();
        let tab = pane.clone();
        cx.spawn_in(window, async move |this, cx| {
            let asked = cx
                .background_executor()
                .spawn(async move {
                    client.exchange(
                        4,
                        "ai_ask",
                        &json!({"tab_id": tab, "feature": "panel", "text": question, "attach": attach,
                                "branch": null, "model": null}),
                    )
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                if let Err(error) = asked {
                    this.notice = Some(format!("AI help: {}", error.message));
                }
                this.help_fetch(pane, window, cx);
            });
        })
        .detach();
        cx.notify();
    }

    /// A key while the composer has the keyboard: typed text, Backspace, Enter sends, Esc gives the keyboard back.
    fn help_typed(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = self.help.field.clone() else {
            return;
        };
        if !field.is_focused(window) {
            return;
        }
        let Some(chord) = chord_of(&event.keystroke) else {
            return;
        };
        let plain = !chord.mods.ctrl && !chord.mods.alt;
        match chord.key {
            Key::Enter if plain && !chord.mods.shift => self.help_send(window, cx),
            Key::Escape => {
                if let Some(id) = self.focused_pane(window, cx)
                    && let Some((pane, ..)) = self.panes.get(&id)
                {
                    let handle = pane.read(cx).focus_handle().clone();
                    window.focus(&handle, cx);
                }
            }
            Key::Backspace => {
                self.help.composer.pop();
            }
            _ => match event.keystroke.key_char.clone().filter(|_| plain) {
                Some(text) => self.help.composer.push_str(&text),
                None => return,
            },
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// The panel's column, or None while it is closed (its landmarks written absent then).
    pub(super) fn help_column(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let record = self.kit.record().clone();
        let width = self.help_width();
        if width == 0.0 {
            // A panel that went away with the keyboard in its composer (Post-AI mode came on) gives it to the pane.
            if self
                .help
                .field
                .as_ref()
                .is_some_and(|field| field.is_focused(window))
                && let Some(id) = self.focused_pane(window, cx)
                && let Some((pane, ..)) = self.panes.get(&id)
            {
                let handle = pane.read(cx).focus_handle().clone();
                window.focus(&handle, cx);
            }
            record.landmark_absent("help-panel", 0);
            record.landmark_absent("help-composer", 0);
            for index in 0..self.help.drawn.0 {
                record.landmark_absent("help-row", index);
            }
            for index in 0..self.help.drawn.1 {
                record.landmark_absent("help-card", index);
            }
            self.help.drawn = (0, 0);
            return None;
        }
        let pane = self.help_pane(window, cx);
        if pane.is_some() && pane != self.help.shown {
            self.help.shown = pane.clone();
            if let Some(pane) = pane.clone() {
                self.help_fetch(pane, window, cx);
            }
        }
        let faults = record.faults();
        let colors = self.colors.clone();
        let turns = pane
            .as_ref()
            .and_then(|pane| self.help.threads.get(pane))
            .cloned()
            .unwrap_or_default();
        let ai = self
            .settings
            .config()
            .map(|config| config.ai.clone())
            .unwrap_or_default();
        let model = ai
            .panel_model
            .clone()
            .or(ai.default.clone())
            .unwrap_or_default();

        // The header: the panel's name and model, a new conversation, and Close.
        let this = cx.entity();
        let (clear_this, close_this) = (this.clone(), this.clone());
        let clear_pane = pane.clone();
        let new = Control::new(Kind::IconButton, NEW_ID, "New conversation for this pane")
            .icon(Icon::Reset)
            .group(Group::horizontal("help-panel"))
            .on_click(move |window, cx| {
                let pane = clear_pane.clone();
                clear_this.update(cx, |this, cx| {
                    if let Some(pane) = pane {
                        let _ = this
                            .client
                            .exchange(4, "ai_clear", &json!({"tab_id": pane}));
                        this.help_fetch(pane, window, cx);
                    }
                });
            });
        let close = Control::new(Kind::IconButton, CLOSE_ID, "Close (Ctrl+Shift+H)")
            .icon(Icon::Close)
            .group(Group::horizontal("help-panel"))
            .on_click(move |window, cx| {
                close_this.update(cx, |this, cx| this.toggle_help(window, cx))
            });
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(t::SPACE_6))
            .h(px(t::TITLE_BAR_HEIGHT))
            .px(px(t::SPACE_8))
            .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child("Help"))
            .child(
                div()
                    .text_color(paint(colors.muted_foreground, 1.0))
                    .child(model),
            )
            .child(div().flex_1())
            .child(self.kit.build(SCREEN, new, window, cx))
            .child(self.kit.build(SCREEN, close, window, cx));

        // The thread: each message, what went with a question, and the cards of an answer.
        let context_lines = ai.number("ai_context_lines").unwrap_or(50);
        let mut thread = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(px(t::SPACE_8))
            .p(px(t::SPACE_8));
        let mut card_index = 0u32;
        for (index, turn) in turns.iter().enumerate() {
            let user = turn["role"] == "user";
            let raw = turn["text"].as_str().unwrap_or_default().to_owned();
            let shown = |text: &str| {
                if faults.help_raw_control_bytes() {
                    text.to_owned()
                } else {
                    pictured(text)
                }
            };
            // An answer draws as its prose with a card in place of each fenced block; the planted
            // `help-fence-lines` draws the raw answer, fences and commands included, above the cards, and
            // `cards-after-prose` draws all the prose first, then all the cards.
            let mut segments: Vec<Segment> = if user {
                Vec::new()
            } else if faults.help_fence_lines() {
                std::iter::once(Segment::Prose(shown(&raw)))
                    .chain(
                        segments_of(&raw)
                            .into_iter()
                            .filter(|segment| matches!(segment, Segment::Command(_))),
                    )
                    .collect()
            } else {
                segments_of(&raw)
                    .into_iter()
                    .map(|segment| match segment {
                        Segment::Prose(prose) => Segment::Prose(shown(&prose)),
                        command => command,
                    })
                    .collect()
            };
            let text = if user {
                raw.clone()
            } else {
                segments
                    .iter()
                    .filter_map(|segment| match segment {
                        Segment::Prose(prose) => Some(prose.as_str()),
                        Segment::Command(_) => None,
                    })
                    .collect::<Vec<_>>()
                    .join("\n\n")
            };
            if faults.cards_after_prose() {
                segments.sort_by_key(|segment| matches!(segment, Segment::Command(_)));
            }
            // The answer's pieces in drawn order, top to bottom: each prose stretch, and each card by its index.
            let mut next_card = card_index;
            let parts: Vec<Value> = segments
                .iter()
                .map(|segment| match segment {
                    Segment::Prose(prose) => json!({"kind": "prose", "text": prose}),
                    Segment::Command(_) => {
                        next_card += 1;
                        json!({"kind": "card", "index": next_card - 1})
                    }
                })
                .collect();
            let mut fields = serde_json::Map::new();
            if !user {
                fields.insert("parts".into(), json!(parts));
            }
            fields.insert(
                "role".into(),
                json!(if user { "user" } else { "assistant" }),
            );
            fields.insert("text".into(), json!(text));
            fields.insert("model".into(), turn["model"].clone());
            // A question draws as typed; an answer draws as its prose and cards (below), then any error.
            let mut lines = if user { vec![text.clone()] } else { Vec::new() };
            if user {
                let sent = &turn["sent"];
                let mut what = if sent["block"].is_string() {
                    format!(
                        "Output of {}",
                        sent["block_command"].as_str().unwrap_or("a block")
                    )
                } else if sent["lines"].as_u64().unwrap_or(0) > 0 {
                    format!("Last {context_lines} lines of this pane")
                } else {
                    String::new()
                };
                if faults.sent_line_missing() {
                    what.clear();
                }
                let hidden = match sent["secrets_hidden"].as_u64().unwrap_or(0) {
                    0 => String::new(),
                    1 => "1 secret hidden from the model".to_owned(),
                    n => format!("{n} secrets hidden from the model"),
                };
                lines.extend(
                    [what.clone(), hidden.clone()]
                        .into_iter()
                        .filter(|line| !line.is_empty()),
                );
                fields.insert("sent".into(), json!(what));
                fields.insert("hidden".into(), json!(hidden));
            } else if let Some(error) = turn["error"].as_str() {
                lines.push(error.to_owned());
            }
            let mut row = div()
                .relative()
                .flex()
                .flex_col()
                .gap(px(t::SPACE_2))
                .p(px(t::SPACE_8))
                .rounded_surface(self.kit.record(), "help-card", t::RADIUS_MEDIUM)
                .border(px(t::BORDER_WIDTH))
                .border_color(paint(colors.border, 1.0))
                .text_size(px(t::TEXT_UI))
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .child(record.landmark_with_fields("help-row", index as u32, fields)),
                );
            for segment in segments {
                row = match segment {
                    Segment::Prose(prose) => row.child(div().child(prose)),
                    Segment::Command(command) => {
                        let card = self.help_card(pane.clone(), card_index, command, window, cx);
                        card_index += 1;
                        row.child(card)
                    }
                };
            }
            let row = row.children(lines.into_iter().map(|line| div().child(line)));
            thread = thread.child(row);
        }
        for index in turns.len() as u32..self.help.drawn.0 {
            record.landmark_absent("help-row", index);
        }
        for index in card_index..self.help.drawn.1 {
            record.landmark_absent("help-card", index);
        }
        self.help.drawn = (turns.len() as u32, card_index);

        // The composer: a field that takes the panel's questions.
        let field = self
            .help
            .field
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        let focused = field.is_focused(window);
        let attached = self
            .help
            .attached
            .as_ref()
            .filter(|a| Some(&a.pane) == pane.as_ref());
        let shown = if self.help.composer.is_empty() {
            "Ask a follow-up".to_owned()
        } else {
            self.help.composer.clone()
        };
        let composer_field = Control::new(Kind::Field, COMPOSER_ID, self.help.composer.clone())
            .focus(field)
            .field_text(self.help.composer.clone())
            .content(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(shown),
            );
        let mut composer_fields = serde_json::Map::new();
        composer_fields.insert("focused".into(), json!(focused));
        let typer = cx.entity();
        let composer = div()
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(t::SPACE_6))
            .p(px(t::SPACE_8))
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                typer.update(cx, |this, cx| this.help_typed(event, window, cx));
            })
            .children(attached.map(|a| {
                div()
                    .text_size(px(t::TEXT_STATUS))
                    .text_color(paint(colors.muted_foreground, 1.0))
                    .child(format!("Output of {}", a.command))
            }))
            .child(self.kit.build(SCREEN, composer_field, window, cx))
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .child(record.landmark_with_fields("help-composer", 0, composer_fields)),
            );

        Some(
            div()
                .relative()
                .flex()
                .flex_col()
                .flex_none()
                .w(px(width))
                .h_full()
                .min_h_0()
                .overflow_hidden()
                .font_family(interface_font())
                .child(header)
                .child(thread)
                .child(composer)
                .child(record.landmark("help-panel", 0))
                .into_any_element(),
        )
    }

    /// A command card: the command, Put in input and Copy (never Run).
    fn help_card(
        &self,
        pane: Option<String>,
        index: u32,
        command: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let faults = self.kit.record().faults();
        let group = Group::horizontal(CARD_GROUPS[(index as usize).min(CARD_GROUPS.len() - 1)]);
        let (put_this, copy_text) = (cx.entity(), command.clone());
        let put_command = command.clone();
        let put_pane = pane.clone();
        let runs = faults.put_in_input_runs() || faults.panel_runs_card();
        let mut put = Control::new(Kind::ButtonSmall, CARD_IDS + 3 * index, "Put in input")
            .group(group)
            .on_click(move |window, cx| {
                let (pane, command) = (put_pane.clone(), put_command.clone());
                put_this.update(cx, |this, cx| {
                    this.put_in_input(pane, command, runs, window, cx)
                });
            });
        let mut copy = Control::new(Kind::ButtonSmall, CARD_IDS + 3 * index + 1, "Copy")
            .group(group)
            .on_click(move |_, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(copy_text.clone()))
            });
        if faults.help_card_out_of_tab_order() {
            put = put.inside(false);
            copy = copy.inside(false);
        }
        let mut buttons = div()
            .flex()
            .gap(px(t::SPACE_6))
            .child(self.kit.build(SCREEN, put, window, cx))
            .child(self.kit.build(SCREEN, copy, window, cx));
        if faults.help_run_button() {
            let (run_this, run_pane, run_command) = (cx.entity(), pane.clone(), command.clone());
            let run = Control::new(Kind::ButtonSmall, CARD_IDS + 3 * index + 2, "Run")
                .group(group)
                .on_click(move |window, cx| {
                    let (pane, command) = (run_pane.clone(), run_command.clone());
                    run_this.update(cx, |this, cx| {
                        this.put_in_input(pane, command, true, window, cx)
                    });
                });
            buttons = buttons.child(self.kit.build(SCREEN, run, window, cx));
        }
        let mut fields = serde_json::Map::new();
        fields.insert("command".into(), json!(command));
        div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(t::SPACE_6))
            .p(px(t::SPACE_6))
            .rounded_surface(self.kit.record(), "help-card", t::RADIUS_MEDIUM)
            .bg(paint(self.colors.card, 1.0))
            .child(
                div()
                    .font_family(self.text.family.clone())
                    .text_size(px(t::TEXT_UI))
                    .child(pictured(&command)),
            )
            .child(buttons)
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .child(
                        self.kit
                            .record()
                            .landmark_with_fields("help-card", index, fields),
                    ),
            )
            .into_any_element()
    }

    /// Put in input: the command goes into the pane's input in Shell mode, where Enter runs it. The planted faults
    /// `put-in-input-runs` and `panel-runs-card` (`run`) send it to the shell at once.
    fn put_in_input(
        &mut self,
        pane: Option<String>,
        command: String,
        run: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = pane else { return };
        let Some(entity) = self.panes.get(&id).map(|(entity, ..)| entity.clone()) else {
            return;
        };
        entity.update(cx, |pane, cx| {
            pane.ask_done(
                Outcome::Command {
                    command: command.clone(),
                    explain: None,
                },
                cx,
            )
        });
        if run {
            let _ = self.client.input(&id, format!("{command}\r").as_bytes());
        }
        let handle = entity.read(cx).focus_handle().clone();
        window.focus(&handle, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_bytes_are_drawn_as_their_pictures() {
        assert_eq!(
            pictured("a\u{1b}[31mb\u{7}c\nd"),
            "a\u{241b}[31mb\u{2407}c\nd"
        );
    }

    #[test]
    fn each_fenced_block_is_a_card_in_place_of_its_fences() {
        let answer = "Install it:\n\n```bash\nsudo pacman -S --needed openssl\n```\n\nThen:\n\n```bash\ncargo build -j 8\n```\n\n```\n```\nDone.\n```sh\nunclosed";
        assert_eq!(
            segments_of(answer),
            vec![
                Segment::Prose("Install it:".into()),
                Segment::Command("sudo pacman -S --needed openssl".into()),
                Segment::Prose("Then:".into()),
                Segment::Command("cargo build -j 8".into()),
                Segment::Prose("Done.".into()),
                Segment::Command("unclosed".into()),
            ]
        );
    }
}
