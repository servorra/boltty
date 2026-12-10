//! Ask in the input (AI help): the input's third mode, where the text is a question for a model and the answer
//! comes back as one proposed command in the input.
//!
//! The pane keeps what Ask shows: whether a question waits, the proposed command and its explanation, and the
//! notice that stands in for a command. The window asks the session server and hands the outcome back; nothing here
//! runs anything. A proposed command goes into the input in Shell mode, where Enter runs it as typed text would.

use gpui::Context;

use super::{PaneEvent, TerminalPane};

/// The model chip's dot: whether the model answered last time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Dot {
    #[default]
    None,
    Green,
    Red,
}

impl Dot {
    pub fn name(self) -> &'static str {
        match self {
            Dot::None => "none",
            Dot::Green => "green",
            Dot::Red => "red",
        }
    }
}

/// A button of the notice under the input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoticeButton {
    Retry,
    ChooseModel,
    Settings,
    /// Start this agent tool (by its place in the config) in Agent mode with the question as its task.
    StartAgent {
        tool: usize,
        name: String,
    },
    /// No agent is configured: Settings > Agents.
    AddAgent,
    AskAnyway,
    /// Summarise the conversation now, when the context window is full and Auto-compact is off.
    CompactNow,
}

impl NoticeButton {
    pub fn label(&self) -> String {
        match self {
            NoticeButton::Retry => "Retry".into(),
            NoticeButton::ChooseModel => "Choose model".into(),
            NoticeButton::Settings => "Accounts & models".into(),
            NoticeButton::StartAgent { name, .. } => {
                format!("Start {name} in Agent mode with this task")
            }
            NoticeButton::AddAgent => "Add an agent in Settings > Agents".into(),
            NoticeButton::AskAnyway => "Ask for a command anyway".into(),
            NoticeButton::CompactNow => "Compact now".into(),
        }
    }
}

/// What a finished question gives the input, worked out by the window from the model's answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// A command for the input, with the model's one-line explanation.
    Command {
        command: String,
        explain: Option<String>,
    },
    /// A notice instead of a command, with its buttons; `answered` when the model did answer (the dot's colour).
    Notice {
        text: String,
        buttons: Vec<NoticeButton>,
        answered: bool,
    },
    /// The answer belongs in the help panel (several commands).
    Panel,
    /// The question was cancelled: the input stays as it is.
    Cancelled,
}

/// Ask's state in one pane.
#[derive(Clone, Debug, Default)]
pub struct Asking {
    /// The last question asked, for Esc back to it.
    pub question: Option<String>,
    /// A question waits for its answer.
    pub waiting: bool,
    /// The command put into the input, while it is there unchanged.
    pub proposed: Option<String>,
    /// The model's explanation of the proposed command.
    pub explain: Option<String>,
    pub notice: Option<(String, Vec<NoticeButton>)>,
    pub dot: Dot,
    /// The model the chip names for this pane; None for the feature's own.
    pub model: Option<String>,
}

impl TerminalPane {
    /// Puts the input in Ask mode or back in Shell mode.
    pub fn set_ask_mode(&mut self, on: bool, cx: &mut Context<Self>) {
        if let Some(input) = self.input.as_mut()
            && input.ask != on
        {
            input.ask = on;
            if on {
                input.agent = false;
            }
            cx.notify();
        }
    }

    /// Whether the input is in Ask mode.
    pub fn in_ask(&self) -> bool {
        self.input.as_ref().is_some_and(|input| input.ask)
    }

    /// Ask's state, for the window to draw.
    pub fn asking(&self) -> Option<&Asking> {
        self.input.as_ref().map(|input| &input.asking)
    }

    /// The model the chip names now, set by a click on it.
    pub fn set_ask_model(&mut self, model: Option<String>, cx: &mut Context<Self>) {
        if let Some(input) = self.input.as_mut() {
            input.asking.model = model;
            cx.notify();
        }
    }

    /// Enter in Ask mode: the text goes to the window as a question, and stays in the input while it waits.
    pub(super) fn ask_enter(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(input) = self.input.as_mut() else {
            return false;
        };
        if !input.ask {
            return false;
        }
        let question = input.model.text().trim().to_owned();
        if question.is_empty() || input.asking.waiting {
            return true;
        }
        input.asking.question = Some(question.clone());
        input.asking.waiting = true;
        input.asking.notice = None;
        input.asking.explain = None;
        input.asking.proposed = None;
        cx.emit(PaneEvent::Ask {
            question,
            anyway: false,
        });
        cx.notify();
        true
    }

    /// Asks the last question again: Retry, or "Ask for a command anyway" with `anyway`.
    pub fn ask_again(&mut self, anyway: bool, cx: &mut Context<Self>) {
        let Some(input) = self.input.as_mut() else {
            return;
        };
        let Some(question) = input.asking.question.clone() else {
            return;
        };
        input.ask = true;
        input.agent = false;
        input.asking.waiting = true;
        input.asking.notice = None;
        cx.emit(PaneEvent::Ask { question, anyway });
        cx.notify();
    }

    /// Esc in the input: cancels a waiting question (it stays to edit), or takes a proposed command back to the
    /// question it answered. True when the key was Ask's.
    pub(super) fn ask_escape(&mut self, cx: &mut Context<Self>) -> bool {
        let keeps_stream = self.record.faults().ask_esc_keeps_stream();
        let loses_question = self.record.faults().ask_esc_loses_question();
        let Some(input) = self.input.as_mut() else {
            return false;
        };
        if input.ask && input.asking.waiting {
            input.asking.waiting = false;
            if !keeps_stream {
                cx.emit(PaneEvent::AskCancel);
            }
            cx.notify();
            return true;
        }
        let shown = input.model.text().to_owned();
        if !input.ask && input.asking.proposed.as_deref() == Some(shown.as_str()) {
            let question = input.asking.question.clone().unwrap_or_default();
            input.asking.proposed = None;
            input.asking.explain = None;
            input.ask = true;
            let _ = input.model.take_text();
            if !loses_question {
                input.model.insert_text(&question);
            }
            cx.notify();
            return true;
        }
        false
    }

    /// The window's outcome for the question that waited.
    pub fn ask_done(&mut self, outcome: Outcome, cx: &mut Context<Self>) {
        let faults = self.record.faults();
        let runs = faults.ask_runs_command();
        let clears = faults.ask_error_clears_question();
        let Some(input) = self.input.as_mut() else {
            return;
        };
        input.asking.waiting = false;
        let mut send = None;
        match outcome {
            Outcome::Cancelled => {}
            Outcome::Command { command, explain } => {
                let _ = input.model.take_text();
                input.model.insert_text(&command);
                input.ask = false;
                input.asking.proposed = Some(command.clone());
                input.asking.explain = explain;
                input.asking.notice = None;
                input.asking.dot = Dot::Green;
                if runs {
                    send = Some(format!("{command}\r"));
                }
            }
            Outcome::Notice {
                text,
                buttons,
                answered,
            } => {
                input.asking.notice = Some((text, buttons));
                input.asking.dot = if answered { Dot::Green } else { Dot::Red };
                if clears && !answered {
                    let _ = input.model.take_text();
                }
            }
            Outcome::Panel => {
                input.asking.dot = Dot::Green;
                cx.emit(PaneEvent::OpenHelp);
            }
        }
        if let Some(bytes) = send {
            self.send(bytes.as_bytes());
        }
        cx.notify();
    }

    /// The notice's agent button: the question becomes the task of that agent tool in Agent mode. Nothing starts
    /// until Enter there.
    pub fn ask_to_agent(&mut self, tool: usize, cx: &mut Context<Self>) {
        let Some(input) = self.input.as_mut() else {
            return;
        };
        input.asking.notice = None;
        input.ask = false;
        input.agent = true;
        input.agent_tool = tool;
        if let Some(question) = input.asking.question.clone() {
            let _ = input.model.take_text();
            input.model.insert_text(&question);
        }
        cx.notify();
    }

    /// The input's text changed or ran: the explanation of a proposed command goes once the command is no longer
    /// what Ask put there.
    pub(super) fn ask_text_changed(&mut self) {
        if let Some(input) = self.input.as_mut()
            && input.asking.proposed.as_deref() != Some(input.model.text())
        {
            input.asking.proposed = None;
            input.asking.explain = None;
        }
    }
}
