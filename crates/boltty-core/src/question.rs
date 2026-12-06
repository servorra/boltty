//! Questions a program in a pane asks through `boltty-cli hook ask`, for agents that have a permission hook but no
//! Agent Client Protocol. The window shows each open question as a bar on its pane; the asking request waits until
//! the person clicks an option, the question times out, Post-AI mode turns on, the pane closes or the server stops.
//! Only a click answers: nothing here ever picks an option by itself.
use super::*;

/// The longest question text, in characters, and the most options a question may offer.
const MAX_TEXT: usize = 500;
const MAX_OPTIONS: usize = 4;
const MAX_OPTION: usize = 24;
/// The longest a question may wait for its answer.
const MAX_TIMEOUT_MS: u64 = 600_000;

struct Question {
    id: u64,
    tab_id: String,
    text: String,
    options: Vec<String>,
    answer: Option<String>,
    /// For a question of a pane's own commands (`pane_commands`): what the window's card shows, as parts (`kind`,
    /// `program`, `pid`, `session`, `action`, `name`, ...), so the window builds the card itself.
    card: Option<Value>,
}

/// The open questions, numbered from 1, and the signal a waiting request wakes on.
#[derive(Default)]
pub(super) struct Questions {
    state: Mutex<(u64, Vec<Question>)>,
    answered: Condvar,
}

impl Questions {
    /// The open questions as the window reads them (`look_state`), oldest first.
    pub(super) fn open(&self) -> Value {
        let state = self.state.lock().unwrap();
        Value::Array(
            state
                .1
                .iter()
                .filter(|question| question.answer.is_none())
                .map(|question| {
                    let mut open = json!({"question_id": question.id, "tab_id": question.tab_id, "text": question.text,
                        "options": question.options});
                    if let Some(card) = &question.card {
                        open["card"] = card.clone();
                    }
                    open
                })
                .collect(),
        )
    }

    /// Wakes every waiting request, so it looks again at Post-AI mode and its pane.
    pub(super) fn wake(&self) {
        self.answered.notify_all();
    }
}

/// An option's name: lower-case letters, digits, '-' and '_', 1 to 24 of them.
fn valid_option(option: &str) -> bool {
    !option.is_empty()
        && option.len() <= MAX_OPTION
        && option
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

impl Engine {
    /// Whether a question may be asked while Post-AI mode is on: never, unless the gates plant `postai-hook-bar` or
    /// `postai-cards` (whose question then becomes an agent card in Post-AI).
    pub fn questions_in_post_ai(&self) -> bool {
        crate::faults::planted("postai-hook-bar") || crate::faults::planted("postai-cards")
    }

    /// Version 4 `ask`: asks the person the question `text` on pane `tab_id`, offering `options`, and returns the
    /// option they clicked, or null when none was clicked within `timeout_ms` or the question could not stay open.
    /// Only a program running in that pane may ask there (the connection's process descends from the pane's).
    pub fn ask_question(&self, connection_id: u64, args: &Value) -> Result<Value, CoreError> {
        fields(args, &["tab_id", "text", "options", "timeout_ms"])?;
        let tab_id = string(args, "tab_id")?;
        let text = string(args, "text")?;
        if text.trim().is_empty()
            || text.chars().count() > MAX_TEXT
            || text.chars().any(char::is_control)
        {
            return Err(invalid(format!(
                "text must be 1-{MAX_TEXT} characters without control characters"
            )));
        }
        let options: Vec<String> = args
            .get("options")
            .and_then(Value::as_array)
            .ok_or_else(|| invalid("options must be an array of strings"))?
            .iter()
            .map(|option| option.as_str().map(str::to_owned))
            .collect::<Option<_>>()
            .ok_or_else(|| invalid("options must be an array of strings"))?;
        if options.is_empty()
            || options.len() > MAX_OPTIONS
            || !options.iter().all(|o| valid_option(o))
        {
            return Err(invalid(format!(
                "options must be 1-{MAX_OPTIONS} names of lower-case letters, digits, '-' and '_'"
            )));
        }
        let timeout = number(args, "timeout_ms", 1, MAX_TIMEOUT_MS)?;
        if self.post_ai() && !self.questions_in_post_ai() {
            return Err(error("permission_denied", crate::POST_AI_REASON));
        }
        if self.connection_tab(connection_id).as_deref() != Some(tab_id) {
            return Err(error(
                "permission_denied",
                "a question may only come from a program running in that pane",
            ));
        }
        let tab = self.tab(tab_id, true)?;
        // The text is drawn in the window: mask it as any screen text is.
        let text = self
            .0
            .1
            .policy
            .text(text, true)
            .unwrap_or_else(|_| "A program asks a question".into());
        let answer = self.pose_question(&tab, tab_id, &text, &options, timeout, None);
        Ok(json!({"answer": answer}))
    }

    /// Shows the question `text` on pane `tab_id` with `options` and waits for the click, at most `timeout` ms; None
    /// when none came, the pane closed or the server stops. A question of the pane's own commands (`pane_commands`)
    /// stays open with AI features off (`keep_ai_off`): it is the person's answer that counts.
    pub(super) fn pose_question(
        &self,
        tab: &Tab,
        tab_id: &str,
        text: &str,
        options: &[String],
        timeout: u64,
        card: Option<Value>,
    ) -> Option<String> {
        // A question of the pane's own commands stays open with AI features off: it is the person's answer that counts.
        let keep_ai_off = card.is_some();
        let (text, options) = (text.to_owned(), options.to_vec());
        let questions = &self.0.1.questions;
        let id = {
            let mut state = questions.state.lock().unwrap();
            state.0 += 1;
            let id = state.0;
            state.1.push(Question {
                id,
                tab_id: tab_id.to_owned(),
                text: text.clone(),
                options: options.clone(),
                answer: None,
                card,
            });
            id
        };
        // The window's cards and notifications hear of it as an agent event (agent_events).
        let agent = tab.agent_tool.lock().unwrap().clone();
        if !crate::faults::planted("hook-question-no-event") {
            self.0.1.agent_event("needs_you", tab_id, agent.as_deref(), &text,
                json!({"question_id": id, "options": options}));
        }
        self.0.1.window_signal.notify();
        let deadline = Instant::now() + Duration::from_millis(timeout);
        let mut state = questions.state.lock().unwrap();
        let answer = loop {
            let place = state.1.iter().position(|question| question.id == id);
            if let Some(answer) = place.and_then(|i| state.1[i].answer.clone()) {
                break Some(answer);
            }
            let withdrawn = (self.post_ai() && !self.questions_in_post_ai() && !keep_ai_off)
                || tab.closed.load(Ordering::Acquire)
                || self.0.1.stop.load(Ordering::Acquire);
            let now = Instant::now();
            if place.is_none() || withdrawn || now >= deadline {
                break None;
            }
            let wait = deadline
                .saturating_duration_since(now)
                .min(Duration::from_millis(100));
            state = questions.answered.wait_timeout(state, wait).unwrap().0;
        };
        state.1.retain(|question| question.id != id);
        drop(state);
        if !crate::faults::planted("no-resolved-event") {
            self.0.1.agent_event("resolved", tab_id, agent.as_deref(), "", json!({"question_id": id}));
        }
        self.0.1.window_signal.notify();
        answer
    }

    /// Owner `question_answer`: the person clicked `option` on question `question_id`.
    pub(super) fn answer_question(&self, args: &Value) -> Result<Value, CoreError> {
        fields(args, &["question_id", "option"])?;
        let id = number(args, "question_id", 1, u64::MAX)?;
        let option = string(args, "option")?;
        let questions = &self.0.1.questions;
        let mut state = questions.state.lock().unwrap();
        let question = state
            .1
            .iter_mut()
            .find(|question| question.id == id && question.answer.is_none())
            .ok_or_else(|| error("not_found", "no open question with that id"))?;
        if !question.options.iter().any(|known| known == option) {
            return Err(invalid("option is not one the question offers"));
        }
        question.answer = Some(option.to_owned());
        drop(state);
        questions.answered.notify_all();
        Ok(json!({}))
    }
}
