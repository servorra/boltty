//! The terminal fallback of the agent view (Marc, Y41 C and Y47 A), for agent tools without the Agent Client Protocol:
//! a strip over a pane that runs an agent tool (its name, place and state), and a question bar when the agent's
//! permission hook asks something (`boltty-cli hook ask`, see hook.rs). The bar answers through the hook: a click
//! sends the chosen option to the session server, and nothing is ever typed into the pane. Post-AI mode shows
//! neither.

use std::collections::BTreeMap;

use gpui::{AnyElement, Context, FontWeight, IntoElement, ParentElement, Styled, Window, div, px};
use serde_json::{Value, json};

use super::{MainWindow, SCREEN};
use crate::{
    control_look::paint,
    controls::{Control, Group, Kind, interface_font},
    tokens as t,
};

/// Control ids of the question bar's buttons, one per option.
const QUESTION_IDS: u32 = 9500;
/// The arrow-key group of the question bar's buttons.
const QUESTION_GROUP: Group = Group::horizontal("agent-question");

/// What the session server says about agents in panes (`look_state`): the panes whose agent tool runs now, by pane
/// id with the tool's name, and the open questions, oldest first.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct AgentLook {
    pub(super) panes: BTreeMap<String, String>,
    pub(super) questions: Vec<Question>,
    /// The panes holding rights over their own session (`pane_commands`).
    pub(super) grants: Vec<String>,
    /// `pane_commands` as the server applies it (empty when it does not say), and a looser value from the config
    /// file waiting for a yes.
    pub(super) pane_commands: (String, Option<String>),
    /// The config file turned `attach_forward_clipboard` on, and that waits for a yes.
    pub(super) clipboard_pending: bool,
    /// Sessions a pane's command started, by their id: the pane they came from.
    pub(super) started_from: BTreeMap<String, String>,
    /// How many sessions have a title and no handle (0 from a server that does not say).
    pub(super) without_handle: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Question {
    pub(super) id: u64,
    pub(super) pane: String,
    pub(super) text: String,
    pub(super) options: Vec<String>,
    /// For a question of a pane's own commands: the parts its card shows (sessions.rs).
    pub(super) card: Option<Value>,
}

/// Reads the agent panes and questions from a `look_state` reply; an unreadable part is left empty.
pub(super) fn read_agent_look(look: &Value) -> AgentLook {
    let panes = look["agent_panes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|pane| pane["running"].as_bool() == Some(true))
        .filter_map(|pane| {
            Some((
                pane["tab_id"].as_str()?.to_owned(),
                pane["name"].as_str()?.to_owned(),
            ))
        })
        .collect();
    let questions = look["questions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|question| {
            Some(Question {
                id: question["question_id"].as_u64()?,
                pane: question["tab_id"].as_str()?.to_owned(),
                text: question["text"].as_str()?.to_owned(),
                options: question["options"]
                    .as_array()?
                    .iter()
                    .map(|option| option.as_str().map(str::to_owned))
                    .collect::<Option<_>>()?,
                card: question.get("card").cloned(),
            })
        })
        .collect();
    let grants = look["pane_grants"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|pane| pane.as_str().map(str::to_owned))
        .collect();
    let pane_commands = (
        // Empty from a server older than pane commands: nothing is known of it.
        look["pane_commands"]["effective"].as_str().unwrap_or_default().to_owned(),
        look["pane_commands"]["pending"].as_str().map(str::to_owned),
    );
    let started_from = look["started_from"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(id, pane)| Some((id.clone(), pane.as_str()?.to_owned())))
        .collect();
    let clipboard_pending = look["pane_commands"]["forward_clipboard_pending"] == true;
    let without_handle = look["without_handle"].as_u64().unwrap_or(0);
    AgentLook { panes, questions, grants, pane_commands, clipboard_pending, started_from, without_handle }
}

/// An option as its button reads: the first letter in capitals ("yes" is "Yes").
fn option_label(option: &str) -> String {
    let mut chars = option.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// A full-width line `height` px high, drawn as the last child of a column.
fn divider(height: f32, colour: gpui::Hsla) -> gpui::Div {
    div().flex_none().w_full().h(px(height)).bg(colour)
}

impl MainWindow {
    /// The question the bar shows now: the oldest open one asked on a pane of the active tab. None in Post-AI mode
    /// (the planted fault `postai-hook-bar` shows it there too).
    pub(super) fn shown_question(&self) -> Option<&Question> {
        // A question of a pane's own commands shows with AI features off too: the person's answer counts.
        let hook_bars = !self.post_ai || self.kit.record().faults().postai_hook_bar();
        let group = self.workspace.groups.get(self.workspace.active)?;
        self.status
            .agent
            .questions
            .iter()
            .filter(|question| hook_bars || question.card.is_some())
            .find(|question| group.layout.contains(&question.pane))
    }

    /// The strip over pane `id` (reading-order `index`) while its agent tool runs; None for any other pane, and in
    /// Post-AI mode. The planted fault `strip-on-shell` puts a strip over every pane.
    pub(super) fn agent_strip(
        &self,
        id: &str,
        index: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // A pane that shows an ACP agent's Blocks view has that view's strip instead.
        if let Some(strip) = self.agent_blocks_strip(id, index, window, cx) {
            return Some(strip);
        }
        let record = self.kit.record();
        // Only the Blocks view's strip has the switcher; the state chip is written below where a strip shows one.
        record.landmark_absent("agent-switcher", index);
        record.landmark_absent("agent-needs-you", index);
        // A tool with an acp_command runs as an agent session (Blocks), not as a program in the terminal.
        let acp = |name: &str| {
            self.agent_programs
                .iter()
                .any(|tool| tool.name == name && tool.acp_command.is_some())
        };
        let name = match self.status.agent.panes.get(id) {
            Some(name) if !self.post_ai && !acp(name) => name.clone(),
            None if !self.post_ai && record.faults().strip_on_shell() => "Shell".to_owned(),
            _ => {
                record.landmark_absent("agent-strip", index);
                return None;
            }
        };
        let state = self.pane_state(id, cx).label();
        let place = self.pane_place(id).map(super::side_tabs::escape);
        let muted = paint(self.colors.muted_foreground, 1.0);
        // The strip's row and its divider share the 40 px, as in the mockup (box-sizing: border-box). The divider
        // is a child, not a border, so the landmark (which fills the box inside any border) measures all 40.
        let mut strip = div()
            .flex_1()
            .min_h_0()
            .flex()
            .items_center()
            .gap(px(t::SPACE_8))
            .px(px(t::PANE_PADDING))
            .font_family(interface_font())
            .text_size(px(t::TEXT_UI))
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(paint(self.colors.foreground, 1.0))
                    .child(super::side_tabs::escape(&name)),
            );
        if let Some(place) = place {
            strip = strip.child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .text_color(muted)
                    .child(place),
            );
        }
        strip = strip.child(div().flex_1());
        strip = strip.children(self.side_shell_strip_button(id, index, window, cx));
        strip = strip.children(self.compose_strip_button(id, index, window, cx));
        strip = strip.children(self.agent_state_word(&state, index, window));
        // The planted fault `fallback-strip-39` draws the strip a pixel short.
        let height = if record.faults().fallback_strip_39() {
            t::AGENT_STRIP_HEIGHT - 1.0
        } else {
            t::AGENT_STRIP_HEIGHT
        };
        let strip = div()
            .relative()
            .flex_none()
            .flex()
            .flex_col()
            .h(px(height))
            .bg(paint(self.colors.card, 1.0))
            .child(strip)
            .child(divider(
                t::hairline(window.scale_factor()),
                paint(self.colors.border, 1.0),
            ));
        Some(
            strip
                .child(record.landmark_with_text("agent-strip", index, name))
                .into_any_element(),
        )
    }

    /// The question bar on pane `id` when the shown question was asked there: its text and one button per option.
    /// A click answers through the session server; the planted fault `bar-types-key` also types the option's first
    /// letter into the pane.
    pub(super) fn agent_question(
        &self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let question = self
            .shown_question()
            .filter(|question| question.pane == id)?
            .clone();
        if let Some(card) = &question.card {
            return Some(self.pane_question_card(&question, card, window, cx));
        }
        let record = self.kit.record();
        let types_key = record.faults().bar_types_key();
        let mut bar = div()
            .flex()
            .items_center()
            .gap(px(t::SPACE_8))
            .px(px(t::PANE_PADDING))
            .py(px(t::SPACE_8))
            .font_family(interface_font())
            .text_size(px(t::TEXT_UI))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_color(paint(self.colors.foreground, 1.0))
                    .child(super::side_tabs::escape(&question.text)),
            );
        for (place, option) in question.options.iter().enumerate() {
            let client = self.client.clone();
            let (pane, option_name, question_id) =
                (question.pane.clone(), option.clone(), question.id);
            let mut button = Control::new(
                Kind::Button,
                QUESTION_IDS + place as u32,
                option_label(option),
            )
            .group(QUESTION_GROUP)
            .on_click(move |_, cx| {
                let (client, pane, option) = (client.clone(), pane.clone(), option_name.clone());
                cx.background_executor()
                    .spawn(async move {
                        let _ = client.exchange(
                            3,
                            "question_answer",
                            &json!({"question_id": question_id, "option": option}),
                        );
                        if types_key {
                            let key: String = option.chars().take(1).collect();
                            let _ = client.input(&pane, key.as_bytes());
                        }
                    })
                    .detach();
            });
            if place == 0 {
                button = button.primary();
            }
            bar = bar.child(self.kit.build(SCREEN, button, window, cx));
        }
        // As the strip: the divider (in the agent colour) is a child, so the landmark's box holds it.
        let bar = div()
            .relative()
            .flex_none()
            .flex()
            .flex_col()
            .bg(paint(self.colors.card, 1.0))
            .child(bar)
            .child(divider(
                t::hairline(window.scale_factor()),
                paint(self.colors.agent, 1.0),
            ));
        Some(
            bar.child(record.landmark_with_text("agent-question", 0, question.text.clone()))
                .into_any_element(),
        )
    }
}
