//! AI help: which model answers each feature, what is sent with a question, how long to wait and how long an answer
//! may be (docs/config.md, "AI help"; the mockup's Settings > AI help). The models themselves, their keys and
//! sign-ins are on Accounts & models, which this page links to. The model choices are the user's own data: they have
//! no default, so no Reset, and Reset page to defaults leaves them alone.

use boltty_state::config::{Range, default_of};
use serde_json::json;

use crate::settings::{ButtonAction, PageContext, Row, pages::accounts::Action, whole_number};

/// What a model choice row shows when it follows the default model.
pub const SAME_AS_DEFAULT: &str = "Same as default";

/// The AI help page's rows, in the mockup's order.
pub fn rows(context: &PageContext<'_>) -> Vec<Row> {
    let ai = &context.config.ai;
    let mut rows = vec![
        model_choice(
            "ai_default",
            "Default model",
            "Used wherever no other model is chosen below.",
            ai.default.as_deref(),
            "None",
        )
        .in_group("Which model answers"),
        model_choice(
            "ai_ask_model",
            "Ask in the input",
            "Proposes a command into the input.",
            ai.ask_model.as_deref(),
            SAME_AS_DEFAULT,
        ),
        model_choice(
            "ai_panel_model",
            "Help panel",
            "Explains and answers beside the pane.",
            ai.panel_model.as_deref(),
            SAME_AS_DEFAULT,
        ),
    ];
    // The models themselves, their keys and sign-ins are on Accounts & models (Y236 A).
    let mut accounts = Row::buttons(
        "Add or change models",
        "Keys, sign-ins and the list of models are on Accounts & models.",
        vec![("Accounts & models".into(), ButtonAction::Account(Action::OpenAccounts))],
    )
    .record_group("row:ai_accounts")
    .user_data();
    // Named in the record by this key, though it writes no setting.
    accounts.key = "ai_accounts";
    rows.push(accounts);
    rows.push(
        Row::switch(
            "ai_send_shell_folder",
            "Shell and folder",
            "The shell's name, the current folder and its git branch.",
            ai.send_shell_folder,
        )
        .in_group("What the model is sent"),
    );
    let context_lines = ai.number("ai_context_lines").unwrap_or_default();
    rows.push(
        Row::stepper(
            "ai_context_lines",
            "Recent output",
            "The last lines of the pane, sent with each question. 0 sends none. Secrets are always hidden first.",
            context_lines as f32,
            (0.0, 2000.0),
        )
        .step(10.0)
        // The stepper's number is stored whole, as the config takes it.
        .writes(|value| vec![("ai_context_lines", Some(json!(value.as_f64().unwrap_or(0.0).round() as u64)))]),
    );
    for (key, label, description, group) in [
        (
            "ai_block_lines",
            "Attached block",
            "The most lines of a block sent with Ask about this, in lines.",
            None,
        ),
        (
            "ai_history_turns",
            "Earlier messages",
            "How many earlier turns of the pane's conversation are sent.",
            None,
        ),
        (
            "ai_history_kib",
            "Earlier messages size",
            "The most those turns may take, in KiB.",
            None,
        ),
        (
            "ai_connect_timeout_s",
            "Connect",
            "How long to wait for the model's server to take the connection, in seconds.",
            Some("Waiting"),
        ),
        (
            "ai_first_word_timeout_s",
            "First word",
            "How long to wait for the answer to begin, in seconds. A local model may load first.",
            None,
        ),
        (
            "ai_idle_timeout_s",
            "Between words",
            "How long the answer may pause before Boltty gives up, in seconds.",
            None,
        ),
        (
            "ai_answer_timeout_s",
            "Whole answer",
            "The longest an answer may take in all, in seconds.",
            None,
        ),
        (
            "ai_answer_kib",
            "Longest answer",
            "Boltty stops reading an answer at this size, in KiB.",
            Some("Answers"),
        ),
        (
            "ai_max_tokens",
            "Most tokens asked for",
            "Sent to the model as the most tokens it may write.",
            None,
        ),
    ] {
        let (least, most) = match default_of(key).map(|setting| setting.range) {
            Some(Range::Whole(least, most)) => (least, most),
            _ => (0, u64::MAX),
        };
        let value = ai.number(key).unwrap_or_default();
        let mut row = Row::field(
            key,
            label,
            format!("{description} From {least} to {most}."),
            value.to_string(),
            whole_number,
        )
        .within(least, most);
        if let Some(group) = group {
            row = row.in_group(group);
        }
        rows.push(row);
    }
    // The planted fault: none of the page's settings is written.
    if context.faults.ai_setting_not_written() {
        rows = rows
            .into_iter()
            .map(|row| row.writes(|_| Vec::new()))
            .collect();
    }
    rows
}

/// A model choice: a button showing the model chosen that opens the menu of models (`model-menu`).
fn model_choice(
    key: &'static str,
    label: &str,
    description: &str,
    chosen: Option<&str>,
    none: &str,
) -> Row {
    Row::menu(
        key,
        label.to_owned(),
        description.to_owned(),
        chosen.unwrap_or(none).to_owned(),
    )
    .user_data()
}
