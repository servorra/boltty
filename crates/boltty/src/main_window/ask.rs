//! Ask in the window: the model chip, the rows under the input (waiting, the explanation of a proposed command, a
//! notice with its buttons), and the question's way to the session server and back.
//!
//! The window sends the question with `ai_ask`, follows the answer's turn with `ai_conversation` off its thread,
//! and turns the finished answer into what the input shows (`ask_help_view::parse_ask`). The server builds what is
//! sent, masked; the window never sees a key. Nothing here runs a command: a proposal goes into the input, where only
//! Enter runs it.

use std::time::Duration;

use boltty_state::{
    ai_config::AiConfig,
    ai_help_view::{CODING_NOTICE, NO_COMMAND, Parsed, parse_ask, parse_proposed},
};
use gpui::{AnyElement, Context, Entity, IntoElement, ParentElement, Styled, Window, div, px};
use serde_json::{Value, json};

use super::{MainWindow, SCREEN, paint};
use crate::{
    controls::{Control, Group, Kind, interface_font},
    pane::{
        InputShown, TerminalPane,
        ask::{Asking, NoticeButton, Outcome},
    },
    tokens as t,
};

/// The notice buttons' ids: ten per pane.
const NOTICE_IDS: u32 = 8500;
/// How often the window looks at a streaming answer.
const POLL: Duration = Duration::from_millis(100);
/// What "Ask for a command anyway" adds to the question.
const ANYWAY: &str = "\n\nAnswer with COMMAND even if it is coding work.";
/// The longest part of an answer quoted in "The answer held no command".
const QUOTE_MAX: usize = 200;

/// A finished answer as the server's conversation holds it.
struct Answer {
    state: String,
    text: String,
    error: Option<String>,
    /// The command (and its explanation) the model put in the input through its propose tool.
    proposed: Option<(String, Option<String>)>,
    /// The window-full notice of the conversation (its text), when the question was not sent for it.
    notice: Option<String>,
    /// The turns of the conversation as last fetched, to keep what the panel and the line under the input show.
    turns: Option<Vec<Value>>,
    cache: Value,
}

impl MainWindow {
    /// Whether the input offers Ask: not in Post-AI mode (the planted faults `postai-ask-segment` and
    /// `postai-calls-model` offer it there too).
    pub(super) fn ask_offered(&self) -> bool {
        let faults = self.kit.record().faults();
        self.ai_controls_drawn() || faults.postai_ask_segment() || faults.postai_calls_model()
    }

    /// Whether Ask can be used here: offered, and not in a remote window, where it is shown greyed.
    pub(super) fn ask_usable(&self) -> bool {
        self.ask_offered() && self.remote.is_none() && self.light_reason().is_none()
    }

    fn ai(&self) -> AiConfig {
        self.settings
            .config()
            .map(|config| config.ai.clone())
            .unwrap_or_default()
    }

    /// The model that answers Ask in a pane: the chip's choice, else Ask's own, else the default.
    fn ask_model(&self, asking: &Asking) -> Option<String> {
        let ai = self.ai();
        asking
            .model
            .clone()
            .or(ai.ask_model)
            .or(ai.default)
            .or_else(|| ai.models.first().map(|m| m.name.clone()))
    }

    /// Ctrl+Shift+K: the focused pane's input to Ask and back.
    pub(super) fn toggle_ask(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.ask_usable() {
            return;
        }
        let Some(id) = self.focused_pane(window, cx) else {
            return;
        };
        if let Some((pane, ..)) = self.panes.get(&id) {
            pane.update(cx, |pane, cx| {
                let on = !pane.in_ask();
                pane.set_ask_mode(on, cx);
            });
        }
    }

    /// The model chip, at the left of the switch: the answering model's name; a click takes the next model.
    pub(super) fn ask_chip(
        &self,
        id: &str,
        control_id: u32,
        asking: &Asking,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut model = self.ask_model(asking).unwrap_or_else(|| "No model".into());
        // The planted `chip-short-name` shows the provider's model id alone, not the full name.
        if self.kit.record().faults().is("chip-short-name")
            && let Some(entry) = self.ai().models.iter().find(|m| m.name == model)
        {
            model = entry.model.clone();
        }
        let names: Vec<String> = self.ai().models.iter().map(|m| m.name.clone()).collect();
        let entity = self.panes.get(id).map(|(entity, ..)| entity.clone());
        let current = model.clone();
        let mut chip = Control::new(Kind::Chip, control_id, model.clone())
            .group(Group::horizontal("ask-input"))
            .on_click(move |_, cx| {
                let at = names.iter().position(|name| *name == current);
                let next = at.map_or(0, |at| (at + 1) % names.len().max(1));
                if let (Some(entity), Some(name)) = (&entity, names.get(next)) {
                    entity.update(cx, |pane, cx| pane.set_ask_model(Some(name.clone()), cx));
                }
            });
        if self.kit.record().faults().ask_chip_out_of_tab_order() {
            chip = chip.inside(false);
        }
        let mut fields = serde_json::Map::new();
        fields.insert("model".into(), json!(model));
        fields.insert("dot".into(), json!(asking.dot.name()));
        div()
            .relative()
            .flex_none()
            .child(self.kit.build(SCREEN, chip, window, cx))
            .child(
                div().absolute().inset_0().child(
                    self.kit
                        .record()
                        .landmark_with_fields("ask-chip", 0, fields),
                ),
            )
            .into_any_element()
    }

    /// The rows under the input: "Working out a command" while a question waits, the model's explanation under a
    /// proposed command, or a notice with its buttons. Their landmarks are written by the pane that speaks for the
    /// window, and written absent there when they do not show.
    pub(super) fn ask_rows(
        &self,
        id: &str,
        place: u32,
        shown: &InputShown,
        speaks: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let record = self.kit.record().clone();
        let mut rows = Vec::new();
        let asking = &shown.asking;
        let line = |text: String| {
            div()
                .relative()
                .flex()
                .items_center()
                .gap(px(t::SPACE_6))
                .min_h(px(t::CHIP_HEIGHT))
                .font_family(interface_font())
                .text_size(px(t::TEXT_UI))
                .text_color(paint(self.colors.muted_foreground, 1.0))
                .child(div().min_w_0().child(text))
        };
        let waiting = asking.waiting && shown.ask;
        // A rate-limited question waits and says so, with how long.
        match self.help.ask_waits.get(id).copied().filter(|_| waiting) {
            Some(seconds) => {
                let text = super::help_panel::wait_text(seconds);
                let mut row = line(format!("{text} · Esc cancels"));
                if speaks {
                    let mut fields = serde_json::Map::new();
                    fields.insert("text".into(), json!(text));
                    fields.insert("seconds".into(), json!(seconds));
                    fields.insert("feature".into(), json!("ask"));
                    row = row.child(div().absolute().inset_0().child(record.landmark_with_fields("ai-wait", 0, fields)));
                }
                rows.push(row.into_any_element());
            }
            None if speaks => record.landmark_absent("ai-wait", 0),
            None => {}
        }
        // What was compacted since the question was asked, as the panel's line says it.
        // A compaction a help panel question made is that panel's line, not Ask's.
        match self.help.ask_compacted.get(id).cloned().filter(|(.., feature)| !waiting && feature == "ask") {
            Some((compaction, text, _)) => {
                rows.push(self.compaction_line(Some(id.to_owned()), 0, compaction, text, "ask", window, cx));
            }
            None if speaks => record.landmark_absent("ai-compaction-line", 0),
            None => {}
        }
        if waiting {
            let text = "Working out a command".to_owned();
            let mut row = line(format!("{text} · Esc cancels"));
            if speaks {
                row = row.child(div().absolute().inset_0().child(record.landmark_with_text(
                    "ask-waiting",
                    0,
                    text,
                )));
            }
            rows.push(row.into_any_element());
        } else if speaks {
            record.landmark_absent("ask-waiting", 0);
        }
        match (&asking.explain, &asking.proposed) {
            (Some(explain), Some(_)) => {
                let model = self.ask_model(asking).unwrap_or_default();
                let mut row = line(format!("{model}: {explain}"));
                if speaks {
                    row = row.child(div().absolute().inset_0().child(record.landmark_with_text(
                        "ask-explain",
                        0,
                        explain.clone(),
                    )));
                }
                rows.push(row.into_any_element());
            }
            _ if speaks => record.landmark_absent("ask-explain", 0),
            _ => {}
        }
        match &asking.notice {
            Some((text, buttons)) if !waiting => {
                let mut row = line(text.clone()).flex_wrap();
                for (at, button) in buttons.iter().enumerate() {
                    row = row.child(self.notice_button(
                        id,
                        place,
                        at as u32,
                        button.clone(),
                        window,
                        cx,
                    ));
                }
                if speaks {
                    row = row.child(div().absolute().inset_0().child(record.landmark_with_text(
                        "ask-notice",
                        0,
                        text.clone(),
                    )));
                    // The window-full notice has its own landmark, the one the panel's has.
                    if buttons.contains(&NoticeButton::CompactNow) {
                        let mut fields = serde_json::Map::new();
                        fields.insert("text".into(), json!(text));
                        fields.insert("button".into(), json!("Compact now"));
                        fields.insert("feature".into(), json!("ask"));
                        row = row.child(div().absolute().inset_0().child(record.landmark_with_fields("ai-notice", 0, fields)));
                    } else {
                        record.landmark_absent("ai-notice", 0);
                    }
                }
                rows.push(row.into_any_element());
            }
            _ if speaks => {
                record.landmark_absent("ask-notice", 0);
                record.landmark_absent("ai-notice", 0);
            }
            _ => {}
        }
        rows
    }

    fn notice_button(
        &self,
        id: &str,
        place: u32,
        at: u32,
        button: NoticeButton,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let this = cx.entity();
        let pane = id.to_owned();
        let control = Control::new(
            Kind::ButtonSmall,
            NOTICE_IDS + place * 10 + at,
            button.label(),
        )
        .group(Group::horizontal("ask-notice"))
        .on_click(move |window, cx| {
            let (pane, button) = (pane.clone(), button.clone());
            this.update(cx, |this, cx| this.notice_chosen(&pane, button, window, cx));
        });
        self.kit.build(SCREEN, control, window, cx)
    }

    fn notice_chosen(
        &mut self,
        id: &str,
        button: NoticeButton,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(entity) = self.panes.get(id).map(|(entity, ..)| entity.clone()) else {
            return;
        };
        match button {
            NoticeButton::Retry => entity.update(cx, |pane, cx| pane.ask_again(false, cx)),
            NoticeButton::AskAnyway => entity.update(cx, |pane, cx| pane.ask_again(true, cx)),
            NoticeButton::ChooseModel => {
                let names: Vec<String> = self.ai().models.iter().map(|m| m.name.clone()).collect();
                let current = entity
                    .read(cx)
                    .asking()
                    .and_then(|asking| self.ask_model(asking));
                let at = names.iter().position(|name| Some(name) == current.as_ref());
                if let Some(name) = names
                    .get(at.map_or(0, |at| (at + 1) % names.len().max(1)))
                    .cloned()
                {
                    entity.update(cx, |pane, cx| pane.set_ask_model(Some(name), cx));
                }
            }
            NoticeButton::CompactNow => self.compact_now(id.to_owned(), cx),
            // Models, keys and sign-ins are on Accounts & models.
            NoticeButton::Settings => self.open_accounts(window, cx),
            NoticeButton::AddAgent => {
                if !self.settings.is_open() {
                    self.toggle_settings(window, cx);
                }
            }
            NoticeButton::StartAgent { tool, .. } => {
                entity.update(cx, |pane, cx| pane.ask_to_agent(tool, cx));
                let handle = entity.read(cx).focus_handle().clone();
                window.focus(&handle, cx);
            }
        }
    }

    /// Enter in Ask mode: the question goes to the session server, and the answer comes back to the pane.
    pub(super) fn ask_question(
        &mut self,
        id: &str,
        question: String,
        anyway: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(entity) = self.panes.get(id).map(|(entity, ..)| entity.clone()) else {
            return;
        };
        if !self.ask_usable() {
            entity.update(cx, |pane, cx| pane.ask_done(Outcome::Cancelled, cx));
            return;
        }
        let model = entity
            .read(cx)
            .asking()
            .and_then(|asking| asking.model.clone());
        let client = self.client.clone();
        let tab = id.to_owned();
        // A new question starts without the last one's compaction line.
        self.help.ask_compacted.remove(id);
        let text = if anyway {
            format!("{question}{ANYWAY}")
        } else {
            question.clone()
        };
        cx.spawn_in(window, async move |this, cx| {
            let background = cx.background_executor().clone();
            let asked = client.exchange(
                4,
                "ai_ask",
                &json!({"tab_id": tab, "feature": "ask", "text": text, "attach": null, "branch": null,
                        "model": model}),
            );
            let answer = match asked {
                Err(error) => Answer { state: "failed".into(), text: String::new(), error: Some(error.message), proposed: None, notice: None, turns: None, cache: Value::Null },
                Ok(reply) => {
                    let turn = reply["turn"].as_u64().unwrap_or(0) as usize;
                    loop {
                        background.timer(POLL).await;
                        let Ok(reply) = client.exchange(4, "ai_conversation", &json!({"tab_id": tab})) else {
                            break Answer { state: "failed".into(), text: String::new(), error: None, proposed: None, notice: None, turns: None, cache: Value::Null };
                        };
                        let item = &reply["turns"][turn];
                        let state = item["state"].as_str().unwrap_or("failed");
                        // A rate-limited answer waits: the line under the input says so while it does.
                        let waiting = (state == "waiting")
                            .then(|| item["wait"]["seconds_left"].as_u64().unwrap_or(0));
                        let _ = this.update(cx, |this, cx| {
                            match waiting {
                                Some(seconds) => this.help.ask_waits.insert(tab.clone(), seconds),
                                None => this.help.ask_waits.remove(&tab),
                            };
                            cx.notify();
                        });
                        if state != "streaming" && state != "waiting" {
                            break Answer {
                                state: state.to_owned(),
                                text: item["text"].as_str().unwrap_or_default().to_owned(),
                                error: item["error"].as_str().map(str::to_owned),
                                proposed: item["proposed"].as_str().map(|command| (command.to_owned(), None)),
                                notice: None,
                                turns: reply["turns"].as_array().cloned(),
                                cache: reply["cache"].clone(),
                            };
                        }
                    }
                }
            };
            // A question the window kept back: the conversation says why (the context window is full).
            let mut answer = answer;
            if answer.state == "failed"
                && let Ok(reply) = client.exchange(4, "ai_compactions", &json!({"tab_id": tab}))
            {
                answer.notice = reply["notice"]["text"].as_str().map(str::to_owned);
            }
            let _ = this.update_in(cx, |this, window, cx| this.answered(&entity, answer, window, cx));
        })
        .detach();
    }

    /// Esc while a question waits: the server stops the answer.
    pub(super) fn ask_cancel(&mut self, id: &str, cx: &mut Context<Self>) {
        let client = self.client.clone();
        let tab = id.to_owned();
        cx.background_executor()
            .spawn(async move {
                let _ = client.exchange(4, "ai_cancel", &json!({"tab_id": tab}));
            })
            .detach();
    }

    /// The finished answer, as the input shows it.
    fn answered(
        &mut self,
        entity: &Entity<TerminalPane>,
        answer: Answer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let faults = self.kit.record().faults();
        let asking = entity.read(cx).asking().cloned().unwrap_or_default();
        if !asking.waiting {
            // Esc took the question back while the answer was on its way.
            return;
        }
        let pane = pane_of(self, entity);
        self.help.ask_waits.remove(&pane);
        if let Some(turns) = answer.turns.clone() {
            self.note_conversation(&pane, turns, answer.cache.clone(), None);
        }
        let outcome = match answer.state.as_str() {
            "cancelled" => Outcome::Cancelled,
            "failed" if answer.notice.is_some() => Outcome::Notice {
                text: answer.notice.clone().unwrap_or_default(),
                buttons: vec![NoticeButton::CompactNow, NoticeButton::ChooseModel],
                answered: false,
            },
            "failed" => Outcome::Notice {
                text: self.failure_text(&asking, answer.error.as_deref()),
                buttons: vec![
                    NoticeButton::Retry,
                    NoticeButton::ChooseModel,
                    NoticeButton::Settings,
                ],
                answered: false,
            },
            _ if answer.proposed.is_some() => {
                let (command, explain) = answer.proposed.clone().unwrap_or_default();
                match parse_proposed(&command, explain.as_deref()) {
                    Parsed::Command { command, explain } => Outcome::Command { command, explain },
                    other => Outcome::Notice {
                        text: other.message().unwrap_or(NO_COMMAND).to_owned(),
                        buttons: Vec::new(),
                        answered: true,
                    },
                }
            }
            _ => match parse_ask(&answer.text) {
                Parsed::Command { command, explain } => Outcome::Command { command, explain },
                Parsed::Coding { .. } => {
                    let agent = self.default_agent();
                    if faults.coding_starts_agent()
                        && let Some(NoticeButton::StartAgent { tool, .. }) = &agent
                    {
                        let tool = *tool;
                        let question = asking.question.clone().unwrap_or_default();
                        entity.update(cx, |pane, cx| pane.ask_to_agent(tool, cx));
                        let id = self
                            .panes
                            .iter()
                            .find(|(_, (pane, ..))| pane == entity)
                            .map(|(id, _)| id.clone());
                        if let Some(id) = id {
                            self.start_agent_from_input(&id, question, false, window, cx);
                        }
                        return;
                    }
                    Outcome::Notice {
                        text: CODING_NOTICE.to_owned(),
                        buttons: vec![
                            agent.unwrap_or(NoticeButton::AddAgent),
                            NoticeButton::AskAnyway,
                        ],
                        answered: true,
                    }
                }
                Parsed::Several => Outcome::Panel,
                Parsed::NoCommand if faults.ask_puts_prose() => Outcome::Command {
                    command: answer.text.trim().to_owned(),
                    explain: None,
                },
                Parsed::NoCommand => {
                    let quote: String = answer.text.trim().chars().take(QUOTE_MAX).collect();
                    let text = if quote.is_empty() {
                        NO_COMMAND.to_owned()
                    } else {
                        format!("{NO_COMMAND}: {quote}")
                    };
                    Outcome::Notice {
                        text,
                        buttons: Vec::new(),
                        answered: true,
                    }
                }
                parsed => Outcome::Notice {
                    text: parsed.message().unwrap_or(NO_COMMAND).to_owned(),
                    buttons: Vec::new(),
                    answered: true,
                },
            },
        };
        entity.update(cx, |pane, cx| pane.ask_done(outcome, cx));
    }

    /// What a model that did not answer says: what failed and how to fix it (Y33).
    fn failure_text(&self, asking: &Asking, error: Option<&str>) -> String {
        let name = self.ask_model(asking).unwrap_or_else(|| "The model".into());
        let ai = self.ai();
        let server = ai
            .models
            .iter()
            .find(|m| m.name == name)
            .and_then(|m| m.server.clone());
        let error = error.unwrap_or("it gave no reason").trim_end_matches('.');
        if error.starts_with("Nothing is listening at") {
            let hint = match server.as_deref() {
                Some("lmstudio") => {
                    "Start the server in LM Studio (Developer, then Start Server), or choose another model."
                }
                Some("ollama") => "Start Ollama (ollama serve), or choose another model.",
                _ => "Start the model's server, or choose another model.",
            };
            return format!("{name} did not answer. {error}. {hint}");
        }
        format!("{name} did not answer. {error}.")
    }

    /// The agent "Start ... in Agent mode" offers: the first tool with an acp_command, else the first tool.
    fn default_agent(&self) -> Option<NoticeButton> {
        let tools = &self.agent_programs;
        let tool = tools
            .iter()
            .position(|tool| tool.acp_command.is_some())
            .or((!tools.is_empty()).then_some(0))?;
        Some(NoticeButton::StartAgent {
            tool,
            name: tools[tool].name.clone(),
        })
    }
}

/// The pane a pane entity belongs to is not kept in it; the window maps ids to entities, so look it up.
fn pane_of(window: &MainWindow, entity: &Entity<TerminalPane>) -> String {
    window
        .panes
        .iter()
        .find(|(_, (pane, ..))| pane == entity)
        .map(|(id, _)| id.clone())
        .unwrap_or_default()
}
