//! AI help: which model answers each feature, the user's models with an editor that opens in place, what is sent
//! with a question, how long to wait and how long an answer may be (docs/config.md, "AI help"; the mockup's
//! Settings > AI help). The models and the model choices are the user's own data: they have no default, so no Reset,
//! and Reset page to defaults leaves them alone. A model's key goes to the system keyring, never to the file.

use std::{cell::RefCell, collections::HashMap};

use boltty_state::{
    ai_config::{AiConfig, AiModel, Kind},
    config::{Range, default_of},
};
use serde_json::{Map, Value, json};

use crate::{
    settings::{ButtonAction, Changes, PageContext, Row, text, whole_number},
    tokens as t,
};

/// The record's group of the model editor's controls.
pub const EDITOR_GROUP: &str = "ai-model-editor";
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
    for (place, model) in ai.models.iter().enumerate() {
        let mut fields = Map::new();
        // `model`, not `name`: a landmark's fields go onto its record line, where `name` is the landmark's own.
        fields.insert("model".into(), json!(model.name));
        let mut row = Row::buttons(
            model.name.clone(),
            describe(model),
            vec![("Edit".into(), ButtonAction::EditModel(place))],
        )
        .record_group(model_group(&model.name))
        .landmark("ai-model-row", place as u32, fields)
        .user_data();
        if place == 0 {
            row = row.in_group("Your models");
        }
        rows.push(row);
        if context.ai.editing == Some(place) {
            rows.extend(editor(context, ai, place));
        }
    }
    let mut add = Row::buttons(
        "Add model",
        "A local server such as LM Studio or Ollama, or a cloud provider. Keys are kept in the system keyring, \
         never in the settings file.",
        vec![("Add model".into(), ButtonAction::AddModel)],
    )
    .record_group("ai-models")
    .user_data();
    if ai.models.is_empty() {
        add = add.in_group("Your models");
    }
    rows.push(add);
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

/// A model's line under its name: where it runs, its address and the model it asks for.
fn describe(model: &AiModel) -> String {
    let place = match model.kind {
        Kind::Local => model.server.as_deref().map_or("Local", server_name),
        Kind::Cloud => model.provider.as_deref().map_or("Cloud", provider_name),
    };
    format!("{place} \u{00b7} {} \u{00b7} {}", model.url, model.model)
}

fn server_name(server: &str) -> &'static str {
    match server {
        "lmstudio" => "LM Studio",
        "ollama" => "Ollama",
        _ => "Local server",
    }
}

fn provider_name(provider: &str) -> &'static str {
    match provider {
        "anthropic" => "Anthropic",
        "openrouter" => "OpenRouter",
        "openai" => "OpenAI",
        _ => "Cloud provider",
    }
}

/// The model editor's rows, under the model at `place`: its fields, its key and Test connection. Each field writes
/// the whole models list with that one field changed; a new name follows into the model choices that named it.
fn editor(context: &PageContext<'_>, ai: &AiConfig, place: usize) -> Vec<Row> {
    let model = &ai.models[place];
    let field = |label: &str, description: &str, now: &str, set: fn(&mut AiModel, &str)| {
        let ai = ai.clone();
        Row::field(
            "ai_models",
            label.to_owned(),
            description.to_owned(),
            now.to_owned(),
            text,
        )
        .record_group(EDITOR_GROUP)
        .field_width(t::AI_MODEL_FIELD_WIDTH)
        .user_data()
        .writes(move |value| edited(&ai, place, value.as_str().unwrap_or_default(), set))
    };
    let mut rows = vec![
        field(
            "Name",
            "The name the model is chosen by.",
            &model.name,
            |model, name| {
                name.trim().clone_into(&mut model.name);
            },
        ),
        field(
            "Endpoint",
            "The server's address, http or https.",
            &model.url,
            |model, url| {
                url.trim().clone_into(&mut model.url);
            },
        ),
        field(
            "Model id",
            "The model the server is asked for.",
            &model.model,
            |model, id| {
                id.trim().clone_into(&mut model.model);
            },
        ),
    ];
    let stored = match context.ai.key_stored {
        Some(true) => "in keyring",
        _ => "None",
    };
    let mut state = Map::new();
    state.insert("text".into(), json!(stored));
    let key = if context.ai.key_field {
        Row::field(
            "",
            "Key",
            "Typed into the system keyring, never into the settings file. Enter keeps it.",
            "",
            text,
        )
        .secret()
        .record_group(EDITOR_GROUP)
        .field_width(t::AI_MODEL_FIELD_WIDTH)
    } else {
        Row::buttons(
            "Key",
            format!("{stored}. A cloud model's key lives in the system keyring."),
            vec![("Change".into(), ButtonAction::ChangeKey)],
        )
        .record_group(EDITOR_GROUP)
    };
    rows.push(key.landmark("ai-key-state", 0, state).user_data());
    let mut connection = Row::buttons(
        "Connection",
        context.ai.test.as_ref().map_or_else(
            || "Asks the server which models it has.".to_owned(),
            |(text, _)| text.clone(),
        ),
        vec![
            ("Test connection".into(), ButtonAction::TestConnection),
            ("Done".into(), ButtonAction::DoneEditing),
        ],
    )
    .record_group(EDITOR_GROUP)
    .user_data();
    if let Some((result, ids)) = &context.ai.test {
        let mut fields = Map::new();
        fields.insert("text".into(), json!(result));
        connection = connection.landmark("ai-test-result", 0, fields);
        if let Some(ids) = ids {
            let mut fields = Map::new();
            fields.insert("ids".into(), json!(ids));
            connection = connection.landmark("ai-model-ids", 0, fields);
        }
    }
    rows.push(connection);
    rows
}

/// The models list with one field of the model at `place` set to `value`, and the model choices that named it
/// renamed with it.
fn edited(ai: &AiConfig, place: usize, value: &str, set: fn(&mut AiModel, &str)) -> Changes {
    let mut models = ai.models.clone();
    let Some(model) = models.get_mut(place) else {
        return Vec::new();
    };
    let old = model.name.clone();
    set(model, value);
    let new = model.name.clone();
    let list: Vec<Value> = models.iter().map(AiModel::to_json).collect();
    let mut changes: Changes = vec![("ai_models", Some(Value::Array(list)))];
    if new != old {
        for (key, chosen) in [
            ("ai_default", &ai.default),
            ("ai_ask_model", &ai.ask_model),
            ("ai_panel_model", &ai.panel_model),
        ] {
            if chosen.as_deref() == Some(old.as_str()) {
                changes.push((key, Some(json!(new))));
            }
        }
    }
    changes
}

/// The record's group of a model's Edit button, `ai-model:<name>`; group names live as long as the window, so each
/// is made once.
fn model_group(name: &str) -> &'static str {
    thread_local! {
        static NAMES: RefCell<HashMap<String, &'static str>> = RefCell::default();
    }
    NAMES.with(|names| {
        *names
            .borrow_mut()
            .entry(name.to_owned())
            .or_insert_with(|| Box::leak(format!("ai-model:{name}").into_boxed_str()))
    })
}

/// A new model's entry: a local server's defaults, its name unused in the list.
pub fn new_model(ai: &AiConfig) -> AiModel {
    let name = (1..)
        .map(|n| {
            if n == 1 {
                "new-model".to_owned()
            } else {
                format!("new-model-{n}")
            }
        })
        .find(|name| !ai.models.iter().any(|model| &model.name == name))
        .unwrap_or_default();
    AiModel {
        name,
        kind: Kind::Local,
        server: Some("lmstudio".into()),
        provider: None,
        protocol: "openai".into(),
        url: "http://localhost:1234/v1".into(),
        model: "model".into(),
    }
}
